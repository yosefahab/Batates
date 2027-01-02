//! Requests that come from outside: signals, `batates --quit` and `batates --play`.
//!
//! The commands talk to a local socket, which also keeps a second instance from
//! starting. It works where the tray cannot: a tray needs a StatusNotifierItem
//! host, which not every Linux session runs.
//!
//! A request is one line. Only `play` gets an answer, which is one line as well.

use interprocess::local_socket::{
    GenericNamespaced, ListenerOptions, Name, Stream, ToNsName, prelude::*,
};
use log::warn;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

const QUIT_COMMAND: &str = "quit";
const PLAY_COMMAND: &str = "play ";

const PLAYED: &str = "played";
const UNKNOWN: &str = "unknown";

/// The longest request that is read.
const MAX_REQUEST: u64 = 1024;

/// How long `--play` waits for an answer. Named pipes have no timeouts, so on
/// Windows it waits until the app answers or quits.
#[cfg(unix)]
const ANSWER_TIME: std::time::Duration = std::time::Duration::from_secs(2);

/// Set once something outside the app asked it to quit.
#[derive(Debug, Clone, Default)]
struct QuitFlag(Arc<AtomicBool>);

impl QuitFlag {
    fn raise(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// A request to play an animation. Whoever sent it waits for the answer.
#[derive(Debug)]
pub struct Play {
    pub animation: String,
    answer: Sender<bool>,
}

impl Play {
    /// Says whether a pet has the animation.
    pub fn answer(self, known: bool) {
        // The other side is only gone when the app quits.
        let _ = self.answer.send(known);
    }
}

/// What a running instance said to `--play`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Played,
    /// No pet on screen has the animation.
    Unknown,
    NotRunning,
}

/// The requests to this instance.
#[derive(Debug)]
pub struct Control {
    quit: QuitFlag,
    plays: Receiver<Play>,
}

impl Control {
    /// Starts listening for signals and for other instances.
    ///
    /// Neither is worth refusing to start for, so a failure is only a warning.
    pub fn listen() -> Self {
        let quit = QuitFlag::default();
        let on_signal = quit.clone();
        if let Err(error) = ctrlc::set_handler(move || on_signal.raise()) {
            warn!("could not install a signal handler: {error}");
        }
        let (sender, plays) = mpsc::channel();
        if let Err(error) = listen_on_socket(quit.clone(), sender) {
            warn!(
                "could not listen on the control socket: {error}; --quit and --play will not work"
            );
        }
        Self { quit, plays }
    }

    /// Whether something asked the app to quit.
    pub fn must_quit(&self) -> bool {
        self.quit.0.load(Ordering::Relaxed)
    }

    /// The animations to play that were asked for since the last call.
    pub fn plays(&self) -> impl Iterator<Item = Play> {
        self.plays.try_iter()
    }
}

/// Namespaced rather than a path, so it also works as a Windows named pipe.
///
/// All users of a computer share these names, so on macOS and Linux the name holds
/// the user's id. On Windows only one user at a time can run Batates.
fn socket_name() -> std::io::Result<Name<'static>> {
    #[cfg(unix)]
    let name = format!("batates-{}.sock", rustix::process::getuid());
    #[cfg(windows)]
    let name = "batates.sock";
    name.to_ns_name::<GenericNamespaced>()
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

/// Asks a running instance to play an animation, and waits for its answer.
pub fn request_play(animation: &str) -> std::io::Result<Answer> {
    let Ok(mut stream) = Stream::connect(socket_name()?) else {
        return Ok(Answer::NotRunning);
    };
    #[cfg(unix)]
    stream.set_recv_timeout(Some(ANSWER_TIME))?;
    stream.write_all(format!("{PLAY_COMMAND}{animation}\n").as_bytes())?;
    match read_line(&mut stream)?.as_str() {
        PLAYED => Ok(Answer::Played),
        UNKNOWN => Ok(Answer::Unknown),
        _ => Err(std::io::Error::other("it gave no answer")),
    }
}

/// Whether another instance is already running.
pub fn instance_running() -> bool {
    socket_name().and_then(Stream::connect).is_ok()
}

fn read_line(stream: &mut Stream) -> std::io::Result<String> {
    let mut line = String::new();
    BufReader::new(stream.take(MAX_REQUEST)).read_line(&mut line)?;
    Ok(line.trim_end_matches('\n').to_string())
}

/// Serves the control socket on its own thread, because accepting blocks.
///
/// Overwriting reclaims the socket of an instance that was killed. It cannot
/// displace a live one: `main` refuses to start when one answers.
fn listen_on_socket(quit: QuitFlag, plays: Sender<Play>) -> std::io::Result<()> {
    let listener = ListenerOptions::new()
        .name(socket_name()?)
        .try_overwrite(true)
        .create_sync()?;
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            if let Err(error) = serve(&mut stream, &quit, &plays) {
                warn!("a request on the control socket failed: {error}");
            }
        }
    });
    Ok(())
}

fn serve(stream: &mut Stream, quit: &QuitFlag, plays: &Sender<Play>) -> std::io::Result<()> {
    let request = read_line(stream)?;
    if request == QUIT_COMMAND {
        quit.raise();
    } else if let Some(animation) = request.strip_prefix(PLAY_COMMAND) {
        let (answer, answered) = mpsc::channel();
        let play = Play {
            animation: animation.to_string(),
            answer,
        };
        // Without an answer the app is quitting, and the connection just ends.
        if plays.send(play).is_ok()
            && let Ok(known) = answered.recv()
        {
            let answer = if known { PLAYED } else { UNKNOWN };
            stream.write_all(format!("{answer}\n").as_bytes())?;
        }
    }
    Ok(())
}
