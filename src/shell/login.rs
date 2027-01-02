//! Starting the app when the user logs in.

pub use platform::{enabled, set, watch};

/// Apple's login items, which the user also sees in System Settings.
///
/// They need macOS 13, and an app bundle to start. A program that was started
/// from a terminal has none.
#[cfg(target_os = "macos")]
mod platform {
    use objc2::rc::Retained;
    use objc2::runtime::AnyClass;
    use objc2_foundation::{NSBundle, NSError};
    use objc2_service_management::{SMAppService, SMAppServiceStatus};

    use crate::shell::watch::FolderWatch;

    fn service() -> Option<Retained<SMAppService>> {
        AnyClass::get(c"SMAppService")?;
        NSBundle::mainBundle().bundleIdentifier()?;
        // SAFETY: the class exists on this version of macOS.
        Some(unsafe { SMAppService::mainAppService() })
    }

    /// Whether the app starts at login, or `None` if that cannot be changed here.
    pub fn enabled() -> Option<bool> {
        // SAFETY: a plain query.
        service().map(|service| unsafe { service.status() } == SMAppServiceStatus::Enabled)
    }

    /// Always `None`: macOS does not report changes. The tray menu asks when it opens.
    pub fn watch() -> Option<FolderWatch> {
        None
    }

    /// Turns starting at login on or off.
    ///
    /// Only the user can undo their own "off" in System Settings, so that page
    /// opens when macOS asks for it.
    pub fn set(on: bool) -> Result<(), Retained<NSError>> {
        let Some(service) = service() else {
            return Ok(());
        };
        // SAFETY: plain calls without arguments that could be invalid.
        unsafe {
            let result = if on {
                service.registerAndReturnError()
            } else {
                service.unregisterAndReturnError()
            };
            match service.status() {
                SMAppServiceStatus::RequiresApproval if on => {
                    SMAppService::openSystemSettingsLoginItems();
                    Ok(())
                }
                // Asking for what is already so counts as an error for macOS.
                status if (status == SMAppServiceStatus::Enabled) == on => Ok(()),
                _ => result,
            }
        }
    }
}

/// A file in the XDG autostart folder.
///
/// Desktops such as KDE start what is in there. Plain compositors such as Sway
/// and Hyprland do not read it, so their users add a line to their own config.
#[cfg(target_os = "linux")]
mod platform {
    use directories::BaseDirs;
    use std::io;
    use std::path::PathBuf;

    use crate::shell::watch::FolderWatch;

    fn file() -> Option<PathBuf> {
        BaseDirs::new().map(|dirs| dirs.config_dir().join("autostart/batates.desktop"))
    }

    /// Whether the app starts at login, or `None` if that cannot be changed here.
    pub fn enabled() -> Option<bool> {
        let text = std::fs::read_to_string(file()?).unwrap_or_default();
        Some(!text.is_empty() && !text.lines().any(|line| line.trim() == "Hidden=true"))
    }

    /// Reports when the user changes this outside the app.
    pub fn watch() -> Option<FolderWatch> {
        FolderWatch::new(&file()?)
    }

    /// Turns starting at login on or off.
    pub fn set(on: bool) -> io::Result<()> {
        let Some(file) = file() else {
            return Ok(());
        };
        if !on {
            return match std::fs::remove_file(file) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
        }
        let program = std::env::current_exe()?;
        let program = program.to_str().ok_or(io::ErrorKind::InvalidData)?;
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(file, entry(program))
    }

    /// The desktop entry that starts `program`.
    fn entry(program: &str) -> String {
        // The entry format unescapes the value first, and the command line after
        // that, so a backslash is escaped twice.
        let mut quoted = String::new();
        for c in program.chars() {
            match c {
                '\\' => quoted.push_str(r"\\\\"),
                '"' | '`' | '$' => quoted.extend([r"\\", c.encode_utf8(&mut [0; 4])]),
                '%' => quoted.push_str("%%"),
                _ => quoted.push(c),
            }
        }
        format!("[Desktop Entry]\nType=Application\nName=Batates\nExec=\"{quoted}\"\n")
    }

    #[cfg(test)]
    mod tests {
        use super::entry;

        #[test]
        fn special_characters_in_the_path_are_escaped() {
            for (path, exec) in [
                ("/usr/bin/batates", r#"Exec="/usr/bin/batates""#),
                ("/my apps/100%/b", r#"Exec="/my apps/100%%/b""#),
                (r"/a$b\c", r#"Exec="/a\\$b\\\\c""#),
            ] {
                assert_eq!(entry(path).lines().last(), Some(exec));
            }
        }
    }
}

/// Windows has no such switch here.
#[cfg(target_os = "windows")]
mod platform {
    use std::convert::Infallible;

    use crate::shell::watch::FolderWatch;

    /// Always `None`: it cannot be changed here.
    pub fn enabled() -> Option<bool> {
        None
    }

    /// Always `None`: nothing can change.
    pub fn watch() -> Option<FolderWatch> {
        None
    }

    /// Does nothing.
    pub fn set(_on: bool) -> Result<(), Infallible> {
        Ok(())
    }
}
