//! The pets that people share, and downloading them.
//!
//! They live in a repository on GitHub. Its `index` branch holds `index.toml`, which
//! names every pet and the commit that they are in. All files of a pet come from that
//! commit, so a change in the repository cannot mix two versions of one pet.
//!
//! Nothing here goes online until the user asks for it in the tray menu.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use thiserror::Error;
use ureq::Agent;
use ureq::tls::TlsConfig;
#[cfg(not(target_os = "linux"))]
use ureq::tls::{RootCerts, TlsProvider};

use crate::core::kind::PetName;
use crate::kind::manifest::is_file_name;
use crate::kind::{self, LoadError};

/// Where the repository's files are.
pub const GALLERY: &str = "https://raw.githubusercontent.com/yosefahab/batates-pets";

/// The most bytes that one file can have. The biggest strip is smaller, even
/// without compression.
const MAX_FILE: u64 = 4 * 1024 * 1024;

/// How long one file can take.
const TIMEOUT: Duration = Duration::from_secs(20);

/// Why there is no list of shared pets.
#[derive(Debug, Error)]
pub enum IndexError {
    #[error("{0}")]
    Fetch(#[from] io::Error),
    #[error("the list is not valid: {0}")]
    Parse(#[from] Box<toml::de::Error>),
    #[error("the list is not valid: `{0}` is not a commit")]
    Commit(String),
    #[error("the list is not valid: a pet cannot be named `{0}`")]
    Name(String),
}

/// Identifies one version of the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Commit(String);

/// What `index.toml` says.
#[derive(Debug, PartialEq, Eq)]
pub struct Index {
    commit: Commit,
    authors: BTreeMap<PetName, String>,
}

#[derive(Debug, Deserialize)]
struct RawIndex {
    commit: String,
    #[serde(default)]
    pets: Vec<RawEntry>,
}

#[derive(Debug, Deserialize)]
struct RawEntry {
    name: String,
    author: String,
}

impl Index {
    fn parse(text: &str) -> Result<Self, IndexError> {
        let raw: RawIndex = toml::from_str(text).map_err(Box::new)?;
        let is_commit = raw.commit.len() == 40 && raw.commit.chars().all(|c| c.is_ascii_hexdigit());
        if !is_commit {
            return Err(IndexError::Commit(raw.commit));
        }
        let authors = raw.pets.into_iter().map(|entry| {
            PetName::new(&entry.name)
                .filter(|_| is_file_name(&entry.name))
                .map(|name| (name, entry.author))
                .ok_or(IndexError::Name(entry.name))
        });
        Ok(Self {
            commit: Commit(raw.commit),
            authors: authors.collect::<Result<_, _>>()?,
        })
    }
}

/// What the user can do about the list of shared pets.
#[derive(Debug)]
pub enum Shelf {
    /// Nobody asked for it yet.
    Closed,
    Loading,
    Failed(IndexError),
    Open(Index),
}

/// How getting one pet goes. A pet that arrived has none.
#[derive(Debug)]
pub enum Download {
    Running,
    Failed(LoadError),
}

/// What a download thread reports.
enum News {
    Index(Result<Index, IndexError>),
    Pet(PetName, Result<(), LoadError>),
}

/// The shared pets, as far as this app knows them.
pub struct Gallery {
    url: String,
    pets_dir: PathBuf,
    agent: Agent,
    shelf: Shelf,
    downloads: BTreeMap<PetName, Download>,
    sender: Sender<News>,
    receiver: Receiver<News>,
}

impl Gallery {
    /// `url` is [`GALLERY`], or a copy of it. Pets are saved in `pets_dir`.
    pub fn new(url: String, pets_dir: PathBuf) -> Self {
        let (sender, receiver) = channel();
        let config = Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .tls_config(tls());
        Self {
            url,
            pets_dir,
            agent: config.build().into(),
            shelf: Shelf::Closed,
            downloads: BTreeMap::new(),
            sender,
            receiver,
        }
    }

    pub fn shelf(&self) -> &Shelf {
        &self.shelf
    }

    /// Every shared pet with its author, and its download if there is one.
    pub fn pets(&self) -> impl Iterator<Item = (&PetName, &str, Option<&Download>)> {
        let authors = match &self.shelf {
            Shelf::Open(index) => Some(&index.authors),
            _ => None,
        };
        authors
            .into_iter()
            .flatten()
            .map(|(name, author)| (name, author.as_str(), self.downloads.get(name)))
    }

    /// Gets the list in the background.
    pub fn open(&mut self) {
        self.shelf = Shelf::Loading;
        let (agent, sender) = (self.agent.clone(), self.sender.clone());
        let url = format!("{}/index/index.toml", self.url);
        std::thread::spawn(move || {
            let index = fetch(&agent, &url)
                .and_then(|bytes| String::from_utf8(bytes).map_err(io::Error::other))
                .map_err(IndexError::from)
                .and_then(|text| Index::parse(&text));
            // The app is quitting if nobody listens.
            let _ = sender.send(News::Index(index));
        });
    }

    /// Gets one pet in the background.
    pub fn download(&mut self, name: PetName) {
        let Shelf::Open(index) = &self.shelf else {
            return;
        };
        let (agent, sender) = (self.agent.clone(), self.sender.clone());
        let url = format!("{}/{}/pets/{name}", self.url, index.commit.0);
        let pets_dir = self.pets_dir.clone();
        self.downloads.insert(name.clone(), Download::Running);
        std::thread::spawn(move || {
            let result = kind::install(&name, &pets_dir, |file| {
                fetch(&agent, &format!("{url}/{file}"))
            });
            // The app is quitting if nobody listens.
            let _ = sender.send(News::Pet(name, result));
        });
    }

    /// Notes what happened since the last call. Returns whether anything did, and
    /// the pets that arrived.
    pub fn update(&mut self) -> (bool, Vec<PetName>) {
        let news: Vec<_> = self.receiver.try_iter().collect();
        let changed = !news.is_empty();
        let mut arrived = Vec::new();
        for news in news {
            match news {
                News::Index(Ok(index)) => self.shelf = Shelf::Open(index),
                News::Index(Err(error)) => self.shelf = Shelf::Failed(error),
                News::Pet(name, Ok(())) => {
                    self.downloads.remove(&name);
                    arrived.push(name);
                }
                News::Pet(name, Err(error)) => {
                    self.downloads.insert(name, Download::Failed(error));
                }
            }
        }
        (changed, arrived)
    }
}

/// The system's own TLS and certificates.
#[cfg(not(target_os = "linux"))]
fn tls() -> TlsConfig {
    TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build()
}

/// Built-in TLS with Mozilla's certificates.
#[cfg(target_os = "linux")]
fn tls() -> TlsConfig {
    TlsConfig::default()
}

fn fetch(agent: &Agent, url: &str) -> io::Result<Vec<u8>> {
    let mut response = agent.get(url).call().map_err(ureq::Error::into_io)?;
    let body = response.body_mut().with_config().limit(MAX_FILE);
    body.read_to_vec().map_err(ureq::Error::into_io)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::path::Path;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    /// Serves these files by path on this computer, and returns the address.
    fn serve(files: BTreeMap<String, Vec<u8>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port is free");
        let address = listener.local_addr().expect("the listener has an address");
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.expect("the connection works");
                let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
                let request = lines.next().unwrap_or_default();
                lines.take_while(|line| !line.is_empty()).for_each(drop);
                let path = request.split(' ').nth(1).unwrap_or_default();
                let (status, body) = match files.get(path) {
                    Some(body) => ("200 OK", body.as_slice()),
                    None => ("404 Not Found", &[][..]),
                };
                let length = body.len();
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
                );
                let response = [head.as_bytes(), body].concat();
                stream.write_all(&response).expect("the client listens");
            }
        });
        format!("http://{address}")
    }

    /// Waits for the next news, and returns the pets that arrived.
    fn wait(gallery: &mut Gallery) -> Vec<PetName> {
        for _ in 0..500 {
            if let (true, arrived) = gallery.update() {
                return arrived;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("nothing happened");
    }

    #[test]
    fn a_shared_pet_can_be_downloaded() {
        let starter = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/starter");
        let pet = |name: &str| format!("/{COMMIT}/pets/{name}");
        let mut files: BTreeMap<_, _> = ["pet.toml", "idle.png", "walk.png", "drag.png"]
            .into_iter()
            .map(|file| {
                let bytes = std::fs::read(starter.join(file)).expect("the starter is complete");
                (format!("{}/{file}", pet("bob")), bytes)
            })
            .collect();
        files.insert(format!("{}/LICENSE", pet("bob")), b"CC0".into());
        let index = format!(
            "commit = \"{COMMIT}\"\n\
             pets = [{{ name = \"bob\", author = \"Ray\" }}, {{ name = \"gone\", author = \"Ray\" }}]"
        );
        files.insert("/index/index.toml".to_string(), index.into());

        let dir = std::env::temp_dir().join(format!("batates-{}-gallery", std::process::id()));
        let mut gallery = Gallery::new(serve(files), dir.clone());
        assert_eq!(gallery.pets().count(), 0);
        gallery.open();
        assert!(wait(&mut gallery).is_empty());
        let names: Vec<_> = gallery.pets().map(|(name, ..)| name.clone()).collect();
        let [bob, gone] = names.as_slice() else {
            panic!("the list has two pets, got {names:?}");
        };

        gallery.download(bob.clone());
        assert_eq!(wait(&mut gallery), std::slice::from_ref(bob));
        kind::load(bob, &dir).expect("the downloaded pet loads");

        gallery.download(gone.clone());
        assert!(wait(&mut gallery).is_empty());
        let problem = gallery.pets().last().and_then(|(.., download)| download);
        assert!(matches!(problem, Some(Download::Failed(_))), "{problem:?}");
        std::fs::remove_dir_all(&dir).expect("the test created this folder");
    }

    #[test]
    fn a_list_that_cannot_be_loaded_says_why() {
        let mut gallery = Gallery::new(serve(BTreeMap::new()), PathBuf::new());
        gallery.open();
        wait(&mut gallery);
        let shelf = gallery.shelf();
        assert!(
            matches!(shelf, Shelf::Failed(IndexError::Fetch(_))),
            "{shelf:?}"
        );
    }

    fn index(name: &str) -> Result<Index, IndexError> {
        Index::parse(&format!(
            "commit = \"{COMMIT}\"\n[[pets]]\nname = \"{name}\"\nauthor = \"Ray\"\n"
        ))
    }

    #[test]
    fn the_index_names_each_pet_and_its_author() {
        let index = index("felix").expect("the index is valid");
        assert_eq!(index.commit, Commit(COMMIT.to_string()));
        let felix = PetName::new("felix").expect("the name is valid");
        assert_eq!(index.authors, BTreeMap::from([(felix, "Ray".to_string())]));
    }

    #[test]
    fn an_index_cannot_reach_other_files() {
        for bad in ["", "..", "../felix", "felix/..", "felix?x", "Felix"] {
            assert!(matches!(index(bad), Err(IndexError::Name(_))), "{bad:?}");
        }
        for bad in ["", "main", "../0123456789abcdef0123456789abcdef01234"] {
            let result = Index::parse(&format!("commit = \"{bad}\""));
            assert!(matches!(result, Err(IndexError::Commit(_))), "{bad:?}");
        }
    }
}
