//! Deciding whether this session can host a desktop pet at all.
//!
//! An overlay needs to sit above other windows, cover the output, and pass
//! clicks through except over the pet. Core Wayland (xdg-shell) permits none of
//! that: a client cannot raise itself, cannot place itself, and cannot see the
//! pointer outside its own surface. The only protocol that allows it is
//! `zwlr_layer_shell_v1`.
//!
//! The check is for the protocol itself, not the desktop's name. Names lie:
//! `XDG_CURRENT_DESKTOP` is user-overridable and reads `GNOME:ubuntu` on some
//! systems, and a blocklist would need updating for every new compositor.
//! Asking the registry what it advertises is the truth, and it costs one
//! roundtrip we need anyway.

use thiserror::Error;
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, QueueHandle};

/// The protocol that makes an overlay possible.
const LAYER_SHELL: &str = "zwlr_layer_shell_v1";

/// Why this session cannot host the overlay, in words for the user.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SessionError {
    /// A Wayland session whose compositor lacks layer shell.
    #[error(
        "batates: your compositor does not support wlr-layer-shell.\n\
         \n\
         \x20 Detected desktop: {compositor}\n\
         \x20 Required protocol: {LAYER_SHELL} (not advertised)\n\
         \n\
         batates draws itself as an always-on-top, click-through overlay. On\n\
         Wayland the only protocol that permits this is {LAYER_SHELL}.\n\
         GNOME/Mutter has declined to implement it, so batates cannot run\n\
         there, and there is no workaround short of GNOME adopting it.\n\
         \n\
         Known-working compositors: Sway, Hyprland, river, niri,\n\
         KDE Plasma 6 (KWin), COSMIC."
    )]
    NoLayerShell { compositor: String },
    /// Not a Wayland session at all.
    #[error(
        "batates: this is {}, and WAYLAND_DISPLAY is unset.\n\
         \n\
         batates supports Wayland only on Linux. Log in to a Wayland\n\
         session on a supported compositor and try again.",
        session_name(.display.as_deref())
    )]
    NotWayland { display: Option<String> },
    /// No display server reachable.
    #[error(
        "batates: could not reach the Wayland compositor: {reason}\n\
         \n\
         WAYLAND_DISPLAY is set but the socket could not be opened."
    )]
    NoDisplay { reason: String },
}

fn session_name(display: Option<&str>) -> String {
    match display {
        Some(display) => format!("an X11 session (DISPLAY={display})"),
        None => "no Wayland session".to_string(),
    }
}

/// Collects the interfaces the compositor advertises.
#[derive(Default)]
struct Globals {
    interfaces: Vec<String>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for Globals {
    fn event(
        state: &mut Self,
        _: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global { interface, .. } = event {
            state.interfaces.push(interface);
        }
    }
}

/// Asks the compositor whether it can host the overlay.
pub fn check() -> Result<(), SessionError> {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        let display = std::env::var("DISPLAY").ok();
        return Err(SessionError::NotWayland { display });
    }

    let connection = Connection::connect_to_env().map_err(unreachable_display)?;
    let mut queue = connection.new_event_queue();
    connection.display().get_registry(&queue.handle(), ());
    let mut globals = Globals::default();
    queue.roundtrip(&mut globals).map_err(unreachable_display)?;

    if globals.interfaces.iter().any(|name| name == LAYER_SHELL) {
        Ok(())
    } else {
        Err(SessionError::NoLayerShell {
            compositor: compositor_name(),
        })
    }
}

fn unreachable_display(error: impl std::error::Error) -> SessionError {
    SessionError::NoDisplay {
        reason: error.to_string(),
    }
}

/// A human-readable name for the desktop, used only in error messages.
///
/// Never used for the decision itself, because it can be set to anything.
fn compositor_name() -> String {
    for key in [
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_DESKTOP",
        "DESKTOP_SESSION",
    ] {
        if let Ok(value) = std::env::var(key)
            && !value.is_empty()
        {
            return value;
        }
    }
    "unknown".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The message must name the missing protocol and point at compositors that
    /// work; a bare "unsupported" leaves the user with nowhere to go.
    #[test]
    fn missing_layer_shell_names_the_protocol_and_alternatives() {
        let message = SessionError::NoLayerShell {
            compositor: "GNOME".to_string(),
        }
        .to_string();
        assert!(message.contains(LAYER_SHELL));
        assert!(message.contains("GNOME"));
        assert!(message.contains("Sway"));
        assert!(message.contains("Hyprland"));
    }

    #[test]
    fn an_x11_session_is_reported_distinctly() {
        let message = SessionError::NotWayland {
            display: Some(":0".to_string()),
        }
        .to_string();
        assert!(message.contains("DISPLAY=:0"));
        assert!(
            !message.contains(LAYER_SHELL),
            "an X11 session is not a layer-shell problem"
        );
    }

    #[test]
    fn an_unreachable_compositor_reports_the_cause() {
        let message = SessionError::NoDisplay {
            reason: "No such file or directory".to_string(),
        }
        .to_string();
        assert!(message.contains("No such file or directory"));
    }
}
