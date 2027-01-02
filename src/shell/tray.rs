//! The tray icon and its menu.

use log::warn;
use std::collections::BTreeMap;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::config::MAX_PETS;
use crate::core::kind::PetName;
use crate::kind::{LoadError, decode_png};
use crate::shell::gallery::{Download, Gallery, Shelf};

/// Something the user picked in the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Add(PetName),
    Remove(PetName),
    ClickToSummon(bool),
    Wander(bool),
    StartAtLogin(bool),
    /// Get the list of shared pets.
    OpenGallery,
    /// Get a shared pet.
    Download(PetName),
    NewPet,
    OpenPetsFolder,
    Quit,
}

impl Command {
    /// The id of the menu item that stands for this command.
    fn id(&self) -> String {
        match self {
            Self::Add(name) => format!("add/{name}"),
            Self::Remove(name) => format!("remove/{name}"),
            Self::ClickToSummon(on) => format!("click/{on}"),
            Self::Wander(on) => format!("wander/{on}"),
            Self::StartAtLogin(on) => format!("login/{on}"),
            Self::OpenGallery => "gallery".to_string(),
            Self::Download(name) => format!("download/{name}"),
            Self::NewPet => "new".to_string(),
            Self::OpenPetsFolder => "folder".to_string(),
            Self::Quit => "quit".to_string(),
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        match id.split_once('/') {
            Some(("add", name)) => PetName::new(name).map(Self::Add),
            Some(("remove", name)) => PetName::new(name).map(Self::Remove),
            Some(("click", on)) => on.parse().ok().map(Self::ClickToSummon),
            Some(("wander", on)) => on.parse().ok().map(Self::Wander),
            Some(("login", on)) => on.parse().ok().map(Self::StartAtLogin),
            Some(("download", name)) => PetName::new(name).map(Self::Download),
            _ => [
                Self::OpenGallery,
                Self::NewPet,
                Self::OpenPetsFolder,
                Self::Quit,
            ]
            .into_iter()
            .find(|command| command.id() == id),
        }
    }
}

/// The switches in the menu. `None` leaves one out, because it does nothing here.
#[derive(Debug, Clone, Copy)]
pub struct Switches {
    pub click_to_summon: Option<bool>,
    pub wander: bool,
    pub start_at_login: Option<bool>,
}

/// The tray icon. It disappears when this is dropped.
pub struct Tray(TrayIcon);

impl Tray {
    /// Shows the icon, without a menu yet.
    ///
    /// A missing tray is only a warning. On Linux it depends on the user
    /// running a StatusNotifierItem host at all.
    pub fn new() -> Option<Self> {
        #[cfg(target_os = "linux")]
        if let Err(error) = gtk::init() {
            warn!("could not initialize gtk, so there is no tray icon: {error}");
            return None;
        }

        TrayIconBuilder::new()
            .with_tooltip("Batates")
            .with_icon(icon())
            .build()
            .inspect_err(|error| warn!("could not create the tray icon: {error}"))
            .ok()
            .map(Self)
    }

    /// Replaces the menu with one for these pets.
    pub fn show<'a>(
        &self,
        available: &[(PetName, Result<Vec<String>, LoadError>)],
        on_screen: impl Iterator<Item = &'a PetName>,
        gallery: &Gallery,
        switches: Switches,
    ) {
        match menu(available, on_screen, gallery, switches) {
            Ok(menu) => self.0.set_menu(Some(Box::new(menu))),
            Err(error) => warn!("could not build the tray menu: {error}"),
        }
    }

    /// Whether the user has the menu open now. [`Tray::show`] would close it.
    ///
    /// On macOS the main run loop is in this mode while it follows a menu. On Linux
    /// the desktop draws the menu, and the app cannot see whether it is open.
    pub fn is_open(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            use objc2_app_kit::NSEventTrackingRunLoopMode;
            let mode = objc2_foundation::NSRunLoop::currentRunLoop().currentMode();
            // SAFETY: AppKit sets this constant before the app starts.
            mode.is_some_and(|mode| &*mode == unsafe { NSEventTrackingRunLoopMode })
        }
        #[cfg(not(target_os = "macos"))]
        false
    }

    /// The commands picked since the last call.
    pub fn commands(&self) -> impl Iterator<Item = Command> {
        // tray-icon leaves gtk's event loop to the app. Without this the menu
        // neither draws nor reports clicks.
        #[cfg(target_os = "linux")]
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }

        MenuEvent::receiver()
            .try_iter()
            .filter_map(|event| Command::from_id(&event.id().0))
    }
}

fn menu<'a>(
    available: &[(PetName, Result<Vec<String>, LoadError>)],
    on_screen: impl Iterator<Item = &'a PetName>,
    gallery: &Gallery,
    switches: Switches,
) -> Result<Menu, tray_icon::menu::Error> {
    let mut counts = BTreeMap::<&PetName, usize>::new();
    for name in on_screen {
        *counts.entry(name).or_default() += 1;
    }
    let total: usize = counts.values().sum();

    let add = Submenu::new("Add pet", true);
    for (name, result) in available {
        add.append(&match result {
            Ok(unused) => {
                let text = match unused.as_slice() {
                    [] => name.to_string(),
                    [file] => format!("{name} ({file} is not used)"),
                    files => format!("{name} ({} are not used)", files.join(", ")),
                };
                let id = Command::Add(name.clone()).id();
                MenuItem::with_id(id, label(&text), total < MAX_PETS, None)
            }
            Err(error) => note(&format!("{name}: {error}")),
        })?;
    }

    add.append_items(&[
        &PredefinedMenuItem::separator(),
        &more_pets(available, gallery)?,
        &item("Create your own pet", &Command::NewPet),
        &item("Open pets folder", &Command::OpenPetsFolder),
    ])?;

    // The last pet stays, because a config must name at least one.
    let remove = Submenu::new("Remove pet", total > 1);
    for (name, count) in counts {
        let text = match count {
            1 => name.to_string(),
            n => format!("{name} ({n})"),
        };
        remove.append(&item(&text, &Command::Remove(name.clone())))?;
    }

    let menu = Menu::with_items(&[&add, &remove, &PredefinedMenuItem::separator()])?;
    let click = switches.click_to_summon;
    let wander = Some(switches.wander);
    for (text, on, command) in [
        (
            "Walk around",
            wander,
            Command::Wander as fn(bool) -> Command,
        ),
        ("Follow my clicks", click, Command::ClickToSummon),
        (
            "Start at login",
            switches.start_at_login,
            Command::StartAtLogin,
        ),
    ] {
        if let Some(on) = on {
            let id = command(!on).id();
            menu.append(&CheckMenuItem::with_id(id, text, true, on, None))?;
        }
    }
    menu.append_items(&[
        &PredefinedMenuItem::separator(),
        &item("Quit Batates", &Command::Quit),
    ])?;
    Ok(menu)
}

/// The shared pets that the user does not have yet. The list loads when the user
/// asks for it, because that is what takes the app online.
fn more_pets(
    available: &[(PetName, Result<Vec<String>, LoadError>)],
    gallery: &Gallery,
) -> Result<Submenu, tray_icon::menu::Error> {
    let more = Submenu::new("Get more pets", true);
    let shelf = gallery.shelf();
    if let Shelf::Failed(error) = shelf {
        more.append(&note(&format!("Could not load the list: {error}")))?;
    }
    for (name, author, download) in gallery.pets() {
        if available.iter().any(|(have, _)| have == name) {
            continue;
        }
        let title = match download {
            Some(Download::Failed(error)) => format!("{name}, by {author}: {error}"),
            _ => format!("{name}, by {author}"),
        };
        let id = Command::Download(name.clone()).id();
        let idle = !matches!(download, Some(Download::Running));
        more.append(&MenuItem::with_id(id, label(&title), idle, None))?;
    }
    if !more.items().is_empty() {
        more.append(&PredefinedMenuItem::separator())?;
    }
    let idle = !matches!(shelf, Shelf::Loading);
    let id = Command::OpenGallery.id();
    more.append(&MenuItem::with_id(id, "Refresh list", idle, None))?;
    Ok(more)
}

/// Text that cannot be picked.
fn note(text: &str) -> MenuItem {
    MenuItem::new(label(text), false, None)
}

fn item(text: &str, command: &Command) -> MenuItem {
    MenuItem::with_id(command.id(), label(text), true, None)
}

/// Menus read `&` as the mark of a shortcut key, and `&&` as a plain `&`.
fn label(text: &str) -> String {
    text.replace('&', "&&")
}

fn icon() -> Icon {
    let image = decode_png(include_bytes!("../../assets/icon.png"), |_, _| true)
        .expect("the bundled icon is a valid PNG");
    Icon::from_rgba(image.rgba, image.width, image.height)
        .expect("the decoded icon has all its pixels")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_survives_its_menu_id() {
        let name = PetName::new("My Cat 2").expect("the name is valid");
        for command in [
            Command::Add(name.clone()),
            Command::Remove(name.clone()),
            Command::Download(name),
            Command::OpenGallery,
            Command::ClickToSummon(true),
            Command::Wander(false),
            Command::StartAtLogin(true),
            Command::NewPet,
            Command::OpenPetsFolder,
            Command::Quit,
        ] {
            assert_eq!(Command::from_id(&command.id()), Some(command));
        }
        assert_eq!(Command::from_id("something else"), None);
    }

    #[test]
    fn the_icon_decodes() {
        icon();
    }
}
