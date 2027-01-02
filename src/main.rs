#![windows_subsystem = "windows"]

mod app;
mod config;
mod core;
mod kind;
mod platform;
mod shell;

use clap::Parser;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use app::{App, Paths};
use core::kind::PetName;
use shell::control::{self, Answer};
use shell::gallery::GALLERY;

/// Exit code for a config the user must fix.
const EXIT_BAD_CONFIG: u8 = 2;

/// Exit code for a session that cannot host the overlay at all.
#[cfg(target_os = "linux")]
const EXIT_UNSUPPORTED_SESSION: u8 = 3;

/// A desktop pet.
#[derive(Parser, Debug)]
#[command(version, about)]
struct Cli {
    /// Ask a running instance to exit, then quit.
    #[arg(long)]
    quit: bool,

    /// Ask the pets of a running instance to play one of their animations.
    #[arg(long, value_name = "ANIMATION")]
    play: Option<String>,

    /// Check these pet folders, and say what is wrong with them.
    #[arg(long, value_name = "FOLDER", num_args = 1..)]
    check: Vec<PathBuf>,
}

/// Prints what is in a pet folder, or what its author must fix.
fn check(dir: &Path) -> Result<(), String> {
    let folder = dir.file_name().and_then(|name| name.to_str());
    let name = folder
        .and_then(PetName::new)
        .ok_or_else(|| format!("{}: this is not the name of a pet", dir.display()))?;
    let pet = kind::check_folder(&name, dir).map_err(|error| format!("{name}: {error}"))?;
    if !pet.unused.is_empty() {
        return Err(format!("{name}: not used: {}", pet.unused.join(", ")));
    }
    let by = pet
        .author
        .map_or(String::new(), |author| format!(", by {author}"));
    println!("{name}{by}: {} images, no problems", pet.used.len());
    Ok(())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    env_logger::init_from_env(env_logger::Env::default().default_filter_or("warn"));

    if cli.quit {
        return match control::request_quit() {
            Ok(true) => {
                println!("batates: asked the running instance to quit");
                ExitCode::SUCCESS
            }
            Ok(false) => {
                println!("batates: no instance is running");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("batates: could not reach a running instance: {error}");
                ExitCode::FAILURE
            }
        };
    }

    if let Some(animation) = &cli.play {
        let problem = match control::request_play(animation) {
            Ok(Answer::Played) => return ExitCode::SUCCESS,
            Ok(Answer::Unknown) => format!("no pet on screen has the animation `{animation}`"),
            Ok(Answer::NotRunning) => "no instance is running".to_string(),
            Err(error) => format!("could not reach a running instance: {error}"),
        };
        eprintln!("batates: {problem}");
        return ExitCode::FAILURE;
    }

    if !cli.check.is_empty() {
        let mut result = ExitCode::SUCCESS;
        for dir in &cli.check {
            if let Err(problem) = check(dir) {
                eprintln!("{problem}");
                result = ExitCode::FAILURE;
            }
        }
        return result;
    }

    #[cfg(target_os = "linux")]
    if let Err(problem) = platform::linux::session::check() {
        eprintln!("{problem}");
        return ExitCode::from(EXIT_UNSUPPORTED_SESSION);
    }

    // One overlay is enough, and several would fight over the same screen.
    if control::instance_running() {
        eprintln!("batates: already running. Use `batates --quit` to stop it.");
        return ExitCode::FAILURE;
    }

    let paths = Paths {
        config: config::config_path(),
        pets: config::paths::pets_dir(),
        gallery: std::env::var("BATATES_GALLERY").unwrap_or_else(|_| GALLERY.to_string()),
    };
    let config = match config::load_config(&paths.config) {
        Ok(config) => config.unwrap_or_default(),
        Err(error) => {
            eprintln!("batates: {error}");
            eprintln!("\nFix the file or delete it to fall back to defaults.");
            return ExitCode::from(EXIT_BAD_CONFIG);
        }
    };

    match platform::run(|surface| App::new(&config, paths, surface)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("batates: {error}");
            ExitCode::FAILURE
        }
    }
}
