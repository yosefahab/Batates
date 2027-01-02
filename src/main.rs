#![windows_subsystem = "windows"]

mod app;
mod config;
mod core;
mod kind;
mod platform;
mod shell;

use clap::Parser;
use std::process::ExitCode;

use app::{App, Paths};
use shell::quit;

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
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    env_logger::init_from_env(env_logger::Env::default().default_filter_or("warn"));

    if cli.quit {
        return match quit::request_quit() {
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

    #[cfg(target_os = "linux")]
    if let Err(problem) = platform::linux::session::check() {
        eprintln!("{problem}");
        return ExitCode::from(EXIT_UNSUPPORTED_SESSION);
    }

    // One overlay is enough, and several would fight over the same screen.
    if quit::instance_running() {
        eprintln!("batates: already running. Use `batates --quit` to stop it.");
        return ExitCode::FAILURE;
    }

    let paths = Paths {
        config: config::config_path(),
        pets: config::paths::pets_dir(),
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
