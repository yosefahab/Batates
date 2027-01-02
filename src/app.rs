//! The running app: the pets, the tray and the clock, without any window.
//!
//! A backend in [`crate::platform`] owns the window. It creates an [`App`] once
//! it knows its [`Surface`], forwards the pointer to it, calls [`App::tick`]
//! every [`TICK`], and draws [`App::sprites`].

use glam::Vec2;
use log::{error, warn};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::config::{self, Config, MAX_PETS, Setting};
use crate::core::kind::{PetKind, PetName, Sprite};
use crate::core::rng::PetRng;
use crate::core::screen::{PetScale, Screen, Surface};
use crate::core::world::World;
use crate::kind;
use crate::shell::control::Control;
use crate::shell::folder;
use crate::shell::gallery::Gallery;
use crate::shell::login;
use crate::shell::tray::{Command, Switches, Tray};
use crate::shell::watch::FolderWatch;

/// The time between two updates.
pub const TICK: Duration = Duration::from_millis(33);

/// The longest time one update may cover. After a longer pause, such as a
/// sleeping computer, the pets continue where they were.
const MAX_STEP: Duration = Duration::from_millis(250);

/// Where the app finds its files.
#[derive(Debug, Clone)]
pub struct Paths {
    pub config: PathBuf,
    pub pets: PathBuf,
    /// The address of the shared pets.
    pub gallery: String,
}

/// Everything about the running app that does not depend on the platform.
pub struct App {
    world: World,
    /// The pets in the config that could not be loaded.
    broken: Vec<PetName>,
    scale: PetScale,
    click_to_summon: bool,
    wander: bool,
    paths: Paths,
    gallery: Gallery,
    pets_folder: Option<FolderWatch>,
    login: Option<FolderWatch>,
    tray: Option<Tray>,
    /// Whether the tray menu shows something old.
    menu_outdated: bool,
    control: Control,
    started: Instant,
    last_tick: Instant,
}

impl App {
    /// Creates the pets and the tray icon. Must run on the main thread, after
    /// the system's user interface was initialized.
    pub fn new(config: &Config, paths: Paths, surface: Surface) -> Self {
        let screen = Screen::new(surface, config.scale);
        let rng = PetRng::from_seed(config.seed);
        let world = World::new(screen, rng, config.double_click, config.wander);
        let now = Instant::now();
        let mut app = Self {
            world,
            broken: Vec::new(),
            scale: config.scale,
            click_to_summon: config.click_to_summon,
            wander: config.wander,
            gallery: Gallery::new(paths.gallery.clone(), paths.pets.clone()),
            pets_folder: FolderWatch::new(&paths.pets),
            login: login::watch(),
            paths,
            tray: Tray::new(),
            menu_outdated: true,
            control: Control::listen(),
            started: now,
            last_tick: now,
        };
        for name in &config.pets {
            if !app.add(name) {
                app.broken.push(name.clone());
            }
        }
        if app.world.names().next().is_none() {
            warn!("no pet could be loaded; using the built-in Tato");
            app.world.add(Arc::new(kind::tato()));
        }
        app
    }

    /// Adapts to a new screen size, floor or scale.
    pub fn set_surface(&mut self, surface: Surface) {
        self.world.set_screen(Screen::new(surface, self.scale));
    }

    /// The main button or a finger went down on the overlay.
    pub fn press(&mut self, at: Vec2) {
        self.world.press(at);
    }

    /// The pointer moved while it was down.
    pub fn drag(&mut self, to: Vec2) {
        self.world.drag(to, self.started.elapsed());
    }

    /// The pointer went up, or the system took it away.
    pub fn release(&mut self) {
        self.world.release(self.started.elapsed());
    }

    /// The user clicked something other than a pet at this x.
    #[cfg_attr(
        target_os = "linux",
        expect(dead_code, reason = "Wayland hides these clicks")
    )]
    pub fn click_elsewhere(&mut self, x: f32) {
        if self.click_to_summon {
            self.world.summon(x, self.started.elapsed());
        }
    }

    /// Moves everything on to the present. Breaks when the app must quit.
    pub fn tick(&mut self) -> ControlFlow<()> {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).min(MAX_STEP);
        self.last_tick = now;
        self.world.tick(dt);

        self.receive_pets();
        for watch in [&self.pets_folder, &self.login].into_iter().flatten() {
            self.menu_outdated |= watch.changed();
        }
        let commands: Vec<_> = self.tray.iter().flat_map(Tray::commands).collect();
        for command in commands {
            self.run(command)?;
        }
        self.refresh_menu();
        for play in self.control.plays() {
            let known = self.world.play(&play.animation);
            play.answer(known);
        }
        if self.control.must_quit() {
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    }

    /// What to draw now, from back to front.
    pub fn sprites(&self) -> Vec<Sprite> {
        self.world.sprites()
    }

    fn run(&mut self, command: Command) -> ControlFlow<()> {
        match command {
            Command::Add(name) => {
                self.add(&name);
                self.save_pets();
            }
            Command::Remove(name) => {
                self.world.remove(&name);
                self.save_pets();
            }
            Command::ClickToSummon(on) => {
                self.click_to_summon = on;
                self.save(&Setting::ClickToSummon(on));
            }
            Command::Wander(on) => {
                self.wander = on;
                self.world.set_wander(on);
                self.save(&Setting::Wander(on));
            }
            Command::ToggleStartAtLogin => {
                let on = login::enabled() == Some(false);
                if let Err(error) = login::set(on) {
                    error!("could not change whether Batates starts at login: {error}");
                }
            }
            Command::OpenGallery => self.gallery.open(),
            Command::Download(name) => self.gallery.download(name),
            Command::NewPet => match kind::create_starter(&self.paths.pets) {
                Ok(dir) => folder::show(dir),
                Err(error) => error!("could not make a new pet: {error}"),
            },
            Command::OpenPetsFolder => match std::fs::create_dir_all(&self.paths.pets) {
                Ok(()) => folder::show(self.paths.pets.clone()),
                Err(error) => error!("could not create the pets folder: {error}"),
            },
            Command::Quit => return ControlFlow::Break(()),
        }
        self.menu_outdated = true;
        ControlFlow::Continue(())
    }

    /// Puts the pets that were downloaded on screen, as far as there is room.
    fn receive_pets(&mut self) {
        let (changed, arrived) = self.gallery.update();
        for name in &arrived {
            if self.world.names().count() < MAX_PETS {
                self.add(name);
                self.save_pets();
            }
        }
        self.menu_outdated |= changed;
    }

    /// Adds a pet, or warns and skips it if it is broken. Returns whether it was
    /// added.
    fn add(&mut self, name: &PetName) -> bool {
        match self.kind(name) {
            Ok(kind) => {
                self.world.add(kind);
                self.broken.retain(|broken| broken != name);
                true
            }
            Err(error) => {
                warn!("skipped the pet `{name}`: {error}");
                false
            }
        }
    }

    /// Pets of one kind share their pictures.
    fn kind(&self, name: &PetName) -> Result<Arc<PetKind>, kind::LoadError> {
        match self.world.kind(name) {
            Some(kind) => Ok(kind.clone()),
            None => kind::load(name, &self.paths.pets).map(Arc::new),
        }
    }

    fn save_pets(&self) {
        self.save(&config::pets_to_save(self.world.names(), &self.broken));
    }

    fn save(&self, setting: &Setting) {
        if let Err(error) = config::save(&self.paths.config, setting) {
            error!("could not save a setting to the config: {error}");
        }
    }

    /// Updates an outdated tray menu, but not under the user's pointer.
    fn refresh_menu(&mut self) {
        if let Some(tray) = &self.tray
            && self.menu_outdated
            && !tray.is_open()
        {
            self.menu_outdated = false;
            let switches = Switches {
                // Wayland hides these clicks.
                click_to_summon: (!cfg!(target_os = "linux")).then_some(self.click_to_summon),
                wander: self.wander,
                start_at_login: login::enabled(),
            };
            let available = kind::available(&self.paths.pets);
            tray.show(&available, self.world.names(), &self.gallery, switches);
        }
    }
}
