//! The tray icon and its menu.

use log::warn;
use std::collections::BTreeMap;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::config::MAX_PETS;
use crate::core::kind::PetName;
use crate::kind::{LoadError, decode_png};

/// Something the user picked in the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Add(PetName),
    Remove(PetName),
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
            Self::NewPet => "new".to_string(),
            Self::OpenPetsFolder => "folder".to_string(),
            Self::Quit => "quit".to_string(),
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        match id.split_once('/') {
            Some(("add", name)) => PetName::new(name).map(Self::Add),
            Some(("remove", name)) => PetName::new(name).map(Self::Remove),
            _ => [Self::NewPet, Self::OpenPetsFolder, Self::Quit]
                .into_iter()
                .find(|command| command.id() == id),
        }
    }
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
        available: &[(PetName, Result<(), LoadError>)],
        on_screen: impl Iterator<Item = &'a PetName>,
    ) {
        match menu(available, on_screen) {
            Ok(menu) => self.0.set_menu(Some(Box::new(menu))),
            Err(error) => warn!("could not build the tray menu: {error}"),
        }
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
    available: &[(PetName, Result<(), LoadError>)],
    on_screen: impl Iterator<Item = &'a PetName>,
) -> Result<Menu, tray_icon::menu::Error> {
    let mut counts = BTreeMap::<&PetName, usize>::new();
    for name in on_screen {
        *counts.entry(name).or_default() += 1;
    }
    let total: usize = counts.values().sum();

    let add = Submenu::new("Add pet", total < MAX_PETS);
    for (name, result) in available {
        add.append(&match result {
            Ok(()) => item(name.as_str(), &Command::Add(name.clone())),
            Err(error) => MenuItem::new(label(&format!("{name}: {error}")), false, None),
        })?;
    }

    // The last pet stays, because a config must name at least one.
    let remove = Submenu::new("Remove pet", total > 1);
    for (name, count) in counts {
        let text = match count {
            1 => name.to_string(),
            n => format!("{name} ({n})"),
        };
        remove.append(&item(&text, &Command::Remove(name.clone())))?;
    }

    Menu::with_items(&[
        &add,
        &remove,
        &PredefinedMenuItem::separator(),
        &item("Make a new pet", &Command::NewPet),
        &item("Open pets folder", &Command::OpenPetsFolder),
        &PredefinedMenuItem::separator(),
        &item("Quit Batates", &Command::Quit),
    ])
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
            Command::Remove(name),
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
