//! The speech model on this device: fetched after the user asks for it, kept
//! in Axio's data folder and removed on request.
use crate::{drafts::speech, work};
use dictation::model::{Model, Problem};
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[cfg(not(feature = "navigation-trial"))]
pub const MODEL: &Model = &dictation::model::ENGLISH;
// A trial goes through the same steps with four bytes and no network.
#[cfg(feature = "navigation-trial")]
pub const MODEL: &Model = &Model {
    file: "trial.gguf",
    address: "",
    bytes: 4,
    digest: "8a28929ac7f9a17e97a421ac2cd63ac73568ebe87bc0cee641a193d91c761577",
    credit: "Made up for a trial",
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    /// Not there, and why the last attempt failed.
    Missing(Option<&'static str>),
    /// How many bytes have arrived.
    Arriving(u64),
    Ready,
}

/// The model file, and the download that brings it.
pub struct Store {
    model: &'static Model,
    data: Option<PathBuf>,
    download: Option<Download>,
    problem: Option<&'static str>,
    // The file is there, but it is not the model.
    damaged: bool,
}

impl Store {
    pub fn new(model: &'static Model, data: Option<PathBuf>) -> Self {
        // An app that ended during a download can leave its part behind.
        if let Some(data) = &data
            && model.unfinished(&speech::path(data))
            && let Ok(folder) = speech::Folder::claim(data)
        {
            let _ = model.tidy(folder.path());
        }
        Self {
            model,
            data,
            download: None,
            problem: None,
            damaged: false,
        }
    }

    pub fn status(&self) -> Status {
        if let Some(download) = &self.download {
            return Status::Arriving(download.seen.load(Ordering::Relaxed));
        }
        let there = |data: &PathBuf| self.model.installed(&speech::path(data));
        if !self.damaged && self.data.as_ref().is_some_and(there) {
            Status::Ready
        } else {
            Status::Missing(self.problem)
        }
    }

    /// The engine could not use the file, although its size is right.
    pub fn refused(&mut self) {
        if self.status() == Status::Ready {
            self.damaged = true;
            self.problem = Some("The speech model is damaged. Download it again.");
        }
    }

    /// Reached only from a button that says what will be downloaded.
    pub fn fetch(&mut self) {
        if matches!(self.status(), Status::Missing(_)) {
            let begun = self.begin(source);
            self.problem = begun.err();
        }
    }

    fn begin(&mut self, source: impl FnOnce() -> io::Result<Source>) -> Result<(), &'static str> {
        const FOLDER: &str = "Could not use the folder of the speech model. Another Axio window may be working on it.";
        let data = self.data.as_deref().ok_or(FOLDER)?;
        let folder = speech::Folder::claim(data).map_err(|_| FOLDER)?;
        let source = source().map_err(|_| "Could not start the download.")?;
        self.download = Some(
            Download::start(self.model, folder, source)
                .map_err(|_| "Could not start the download.")?,
        );
        Ok(())
    }

    /// True once a download has ended, whether or not it brought the model.
    pub fn arrived(&mut self) -> bool {
        let Some(result) = self.download.as_mut().and_then(Download::result) else {
            return false;
        };
        self.download = None;
        self.damaged &= result.is_err();
        self.problem = result.err().and_then(|problem| message(&problem));
        true
    }

    /// Ends a download, and with it everything that has arrived.
    pub fn stop(&mut self) {
        self.download = None;
    }

    /// After [`remove`] has removed the file.
    pub fn removed(&mut self) {
        (self.damaged, self.problem) = (false, None);
    }
}

/// Takes a moment while the engine lets go of the file.
pub fn remove(model: &Model, data: &Path) -> io::Result<()> {
    let folder = speech::Folder::claim(data)?;
    let mut tries = 0;
    loop {
        match model.remove(folder.path()) {
            Err(_) if tries < 40 => tries += 1,
            result => return result,
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn message(problem: &Problem) -> Option<&'static str> {
    Some(match problem {
        Problem::Stopped => return None,
        Problem::Incomplete => "The download broke off. Check your connection and try again.",
        Problem::Different => "What arrived was not the speech model, so it was not kept.",
        Problem::Disk(_) => "Could not save the speech model. Check the free space on your disk.",
    })
}

struct Source {
    bytes: Box<dyn Read + Send>,
    helper: Option<Child>,
}

// The bundled command line tool knows the address. Desktop itself opens no
// connection.
#[cfg(not(feature = "navigation-trial"))]
fn source() -> io::Result<Source> {
    helper(Command::new(work::executable()?).arg("--desktop-speech-model"))
}

#[cfg(feature = "navigation-trial")]
fn source() -> io::Result<Source> {
    let _ = (helper, work::executable);
    Ok(Source {
        bytes: Box::new(&b"tide"[..]),
        helper: None,
    })
}

fn helper(cmd: &mut Command) -> io::Result<Source> {
    #[cfg(windows)]
    work::default_interrupt(cmd);
    let mut helper = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let bytes: Box<dyn Read + Send> = match helper.stdout.take() {
        Some(out) => Box::new(out),
        None => Box::new(io::empty()),
    };
    Ok(Source {
        bytes,
        helper: Some(helper),
    })
}

struct Download {
    seen: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    helper: Option<Child>,
    work: Option<JoinHandle<Result<(), Problem>>>,
}

impl Download {
    fn start(model: &'static Model, folder: speech::Folder, source: Source) -> io::Result<Self> {
        let mut download = Self {
            seen: Arc::default(),
            stop: Arc::default(),
            helper: source.helper,
            work: None,
        };
        let (seen, stop) = (download.seen.clone(), download.stop.clone());
        let work = move || {
            model.install(source.bytes, folder.path(), |bytes| {
                seen.store(bytes, Ordering::Relaxed);
                !stop.load(Ordering::Acquire)
            })
        };
        let named = thread::Builder::new().name("speech-model".into());
        download.work = Some(named.spawn(work)?);
        Ok(download)
    }

    fn result(&mut self) -> Option<Result<(), Problem>> {
        let work = self.work.take_if(|work| work.is_finished())?;
        Some(work.join().unwrap_or(Err(Problem::Incomplete)))
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Ends a read that waits for the network.
        if let Some(helper) = &mut self.helper {
            let _ = helper.kill();
            let _ = helper.wait();
        }
        // The part that arrived is gone from the disk once this returns.
        if let Some(work) = self.work.take() {
            let _ = work.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::fixture;
    use std::{sync::mpsc, time::Instant};

    const SMALL: &Model = &Model {
        file: "tide.gguf",
        address: "",
        bytes: 4,
        digest: "8a28929ac7f9a17e97a421ac2cd63ac73568ebe87bc0cee641a193d91c761577",
        credit: "",
    };

    fn of(bytes: &'static [u8]) -> io::Result<Source> {
        Ok(Source {
            bytes: Box::new(bytes),
            helper: None,
        })
    }

    fn wait(store: &mut Store) {
        let end = Instant::now() + Duration::from_secs(20);
        while !store.arrived() {
            assert!(Instant::now() < end, "still downloading");
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn files(data: &Path) -> Vec<String> {
        let folder = std::fs::read_dir(speech::path(data)).unwrap();
        let names = folder.map(|e| e.unwrap().file_name().into_string().unwrap());
        names.filter(|name| name != ".lease").collect()
    }

    #[test]
    fn a_model_is_ready_once_all_of_it_has_arrived_and_until_it_is_removed() {
        let data = fixture();
        let mut store = Store::new(SMALL, Some(data.to_path_buf()));
        assert_eq!(store.status(), Status::Missing(None));
        assert!(!speech::path(&data).exists(), "looking created a folder");
        store.begin(|| of(b"tide")).unwrap();
        assert!(matches!(store.status(), Status::Arriving(_)));
        wait(&mut store);
        assert_eq!(store.status(), Status::Ready);
        assert!(!store.arrived());
        // Another window sees it as well.
        assert_eq!(
            Store::new(SMALL, Some(data.to_path_buf())).status(),
            Status::Ready
        );
        remove(SMALL, &data).unwrap();
        store.removed();
        assert_eq!(store.status(), Status::Missing(None));
        assert!(files(&data).is_empty());
    }

    #[test]
    fn a_download_that_goes_wrong_says_why_and_can_be_tried_again() {
        let data = fixture();
        let mut store = Store::new(SMALL, Some(data.to_path_buf()));
        for (bytes, reason) in [
            (&b"tid"[..], "broke off"),
            (b"reef", "not the speech model"),
            (b"tides", "not the speech model"),
        ] {
            store.begin(|| of(bytes)).unwrap();
            wait(&mut store);
            let Status::Missing(Some(why)) = store.status() else {
                panic!("{:?}", store.status());
            };
            assert!(why.contains(reason), "{why}");
            assert!(files(&data).is_empty());
        }
        let refused = store.begin(|| Err(io::Error::other("no helper")));
        assert!(refused.is_err() && store.download.is_none());
        store.begin(|| of(b"tide")).unwrap();
        wait(&mut store);
        assert_eq!(store.status(), Status::Ready);
    }

    #[test]
    fn a_damaged_model_is_replaced() {
        let data = fixture();
        let mut store = Store::new(SMALL, Some(data.to_path_buf()));
        // Without a file there is nothing to call damaged.
        store.refused();
        assert_eq!(store.status(), Status::Missing(None));
        store.begin(|| of(b"tide")).unwrap();
        wait(&mut store);
        std::fs::write(SMALL.path(&speech::path(&data)), "reef").unwrap();
        assert_eq!(store.status(), Status::Ready);
        store.refused();
        assert!(matches!(store.status(), Status::Missing(Some(_))));
        store.begin(|| of(b"tide")).unwrap();
        wait(&mut store);
        assert_eq!(store.status(), Status::Ready);
        assert!(SMALL.check(&SMALL.path(&speech::path(&data))).unwrap());
    }

    // Bytes that arrive when the test sends them, and an end when it is gone.
    struct Slow(mpsc::Receiver<u8>);

    impl Read for Slow {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            match self.0.recv() {
                Ok(byte) => {
                    buffer[0] = byte;
                    Ok(1)
                }
                Err(_) => Ok(0),
            }
        }
    }

    #[test]
    fn one_window_downloads_at_a_time_and_stopping_leaves_nothing() {
        let data = fixture();
        let mut store = Store::new(SMALL, Some(data.to_path_buf()));
        let (bytes, slow) = mpsc::channel();
        let slow = Source {
            bytes: Box::new(Slow(slow)),
            helper: None,
        };
        store.begin(|| Ok(slow)).unwrap();
        bytes.send(b't').unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        while store.status() != Status::Arriving(1) {
            assert!(Instant::now() < end);
            thread::sleep(Duration::from_millis(1));
        }
        let mut other = Store::new(SMALL, Some(data.to_path_buf()));
        assert!(
            SMALL.unfinished(&speech::path(&data)),
            "a second window tidied"
        );
        assert!(other.begin(|| of(b"tide")).is_err());
        assert!(remove(SMALL, &data).is_err());
        drop(bytes);
        store.stop();
        assert_eq!(store.status(), Status::Missing(None));
        assert!(files(&data).is_empty());
        other.begin(|| of(b"tide")).unwrap();
        wait(&mut other);
    }

    #[test]
    fn what_a_lost_app_left_behind_is_tidied_away() {
        let data = fixture();
        drop(speech::Folder::claim(&data).unwrap());
        std::fs::write(speech::path(&data).join("tide.gguf.part"), "ti").unwrap();
        let store = Store::new(SMALL, Some(data.to_path_buf()));
        assert_eq!(store.status(), Status::Missing(None));
        assert!(files(&data).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn stopping_ends_a_helper_that_waits_for_the_network() {
        let data = fixture();
        let mut store = Store::new(SMALL, Some(data.to_path_buf()));
        let waits = || helper(Command::new("/bin/sh").args(["-c", "printf t; exec sleep 60"]));
        store.begin(waits).unwrap();
        let pid = store
            .download
            .as_ref()
            .unwrap()
            .helper
            .as_ref()
            .unwrap()
            .id();
        let began = Instant::now();
        store.stop();
        assert!(began.elapsed() < Duration::from_secs(20));
        // SAFETY: signal 0 only asks whether the process exists.
        assert_eq!(unsafe { libc::kill(pid as i32, 0) }, -1);
        assert!(files(&data).is_empty());
    }

    #[test]
    fn the_bundled_tool_fetches_the_model_that_desktop_expects() {
        let tool = include_str!("../../../cli/src/speech_model.rs");
        let address = dictation::model::ENGLISH.address;
        assert_eq!(
            address,
            "https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v2-gguf/resolve/58239cf6d0ecb0af921e7936c1e5e0a8dba91dbb/parakeet-tdt-0.6b-v2-Q4_K_M.gguf"
        );
        assert_eq!(address, axio_protocol::speech::ADDRESS);
        assert!(tool.contains("use axio_protocol::speech::ADDRESS;"));
        assert!(tool.contains("copy(&runtime, ADDRESS,"));
        #[cfg(not(feature = "navigation-trial"))]
        assert_eq!(MODEL.address, address);
        let shared = include_str!("../../../../crates/axio-protocol/src/speech.rs");
        assert!(shared.contains(&format!("\"{address}\"")));
        let main = include_str!("../../../cli/src/main.rs");
        assert!(main.contains("\"--desktop-speech-model\""));
    }
}
