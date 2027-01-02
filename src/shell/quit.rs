//! Requests to quit that come from outside: signals and `batates --quit`.
//!
//! `--quit` talks to a local socket, which also keeps a second instance from
//! starting. It works where the tray cannot: a tray needs a StatusNotifierItem
//! host, which not every Linux session runs.

use interprocess::local_socket::{
    GenericNamespaced, ListenerOptions, Name, Stream, ToNsName, prelude::*,
};
use log::warn;
use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const QUIT_COMMAND: &str = "quit";

/// Set once something outside the app asked it to quit.
#[derive(Debug, Clone, Default)]
pub struct QuitFlag(Arc<AtomicBool>);

impl QuitFlag {
    pub fn raised(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    fn raise(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Namespaced rather than a path, so it also works as a Windows named pipe.
fn socket_name() -> std::io::Result<Name<'static>> {
    "batates.sock".to_ns_name::<GenericNamespaced>()
}

/// Asks a running instance to quit. Returns whether there was one.
pub fn request_quit() -> std::io::Result<bool> {
    match Stream::connect(socket_name()?) {
        Ok(mut stream) => {
            stream.write_all(QUIT_COMMAND.as_bytes())?;
            Ok(true)
        }
        Err(_) => Ok(false),
    }
}

/// Whether another instance is already running.
pub fn instance_running() -> bool {
    socket_name().and_then(Stream::connect).is_ok()
}

/// Starts listening for signals and for `--quit`.
///
/// Neither is worth refusing to start for, so a failure is only a warning.
pub fn listen() -> QuitFlag {
    let flag = QuitFlag::default();
    let on_signal = flag.clone();
    if let Err(error) = ctrlc::set_handler(move || on_signal.raise()) {
        warn!("could not install a signal handler: {error}");
    }
    if let Err(error) = listen_on_socket(flag.clone()) {
        warn!("could not listen on the control socket: {error}; --quit will not work");
    }
    flag
}

/// Serves the control socket on its own thread, because accepting blocks.
///
/// Overwriting reclaims the socket of an instance that was killed. It cannot
/// displace a live one: `main` refuses to start when one answers.
fn listen_on_socket(flag: QuitFlag) -> std::io::Result<()> {
    let listener = ListenerOptions::new()
        .name(socket_name()?)
        .try_overwrite(true)
        .create_sync()?;
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = String::new();
            if stream.read_to_string(&mut request).is_ok() && request == QUIT_COMMAND {
                flag.raise();
            }
        }
    });
    Ok(())
}
