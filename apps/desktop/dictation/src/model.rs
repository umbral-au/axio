//! The speech model: one file that the app fetches once, after the user asks
//! for it. Its bytes are checked while they arrive and again before each use.
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug)]
pub struct Model {
    pub file: &'static str,
    /// Where the file is published. This crate never opens it.
    pub address: &'static str,
    pub bytes: u64,
    /// SHA-256 of the whole file.
    pub digest: &'static str,
    /// The licence asks for this wherever the model is offered.
    pub credit: &'static str,
}

/// English with capitals and punctuation.
pub const ENGLISH: Model = Model {
    file: "parakeet-tdt-0.6b-v2-Q4_K_M.gguf",
    address: "https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v2-gguf/resolve/58239cf6d0ecb0af921e7936c1e5e0a8dba91dbb/parakeet-tdt-0.6b-v2-Q4_K_M.gguf",
    bytes: 475_491_840,
    digest: "4853f9653f641d376e6f7de65d73c7a34a73677704a606727bf51acc83f999f3",
    credit: "NVIDIA Parakeet TDT 0.6B v2, CC BY 4.0, converted to GGUF",
};

#[derive(Debug)]
pub enum Problem {
    /// The user no longer wants it.
    Stopped,
    /// The bytes ended early.
    Incomplete,
    /// These are not the bytes of the model.
    Different,
    Disk(io::Error),
}

impl Model {
    pub fn path(&self, folder: &Path) -> PathBuf {
        folder.join(self.file)
    }

    /// Whether a file of the right size is there. Quick enough to ask often.
    pub fn installed(&self, folder: &Path) -> bool {
        fs::symlink_metadata(self.path(folder)).is_ok_and(|m| m.is_file() && m.len() == self.bytes)
    }

    fn part(&self, folder: &Path) -> PathBuf {
        folder.join(format!("{}.part", self.file))
    }

    /// Whether an app ended in the middle of [`install`](Self::install).
    pub fn unfinished(&self, folder: &Path) -> bool {
        fs::symlink_metadata(self.part(folder)).is_ok()
    }

    /// Removes what that app left. Nobody else may be installing.
    pub fn tidy(&self, folder: &Path) -> io::Result<()> {
        gone(&self.part(folder))
    }

    /// Reads the whole file.
    pub fn check(&self, path: &Path) -> io::Result<bool> {
        let mut file = File::open(path)?;
        if file.metadata()?.len() != self.bytes {
            return Ok(false);
        }
        let mut hash = Sha256::new();
        let mut piece = vec![0; 1 << 20];
        loop {
            match file.read(&mut piece)? {
                0 => return Ok(self.matches(hash)),
                n => hash.update(&piece[..n]),
            }
        }
    }

    fn matches(&self, hash: Sha256) -> bool {
        let digest: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        digest == self.digest
    }

    /// Writes the model into `folder` once every byte has arrived and matches.
    /// `more` hears how many have, and ends the work by returning false.
    pub fn install(
        &self,
        mut from: impl Read,
        folder: &Path,
        mut more: impl FnMut(u64) -> bool,
    ) -> Result<(), Problem> {
        self.tidy(folder).map_err(Problem::Disk)?;
        let part = Part(self.part(folder));
        let mut file = File::create_new(&part.0).map_err(Problem::Disk)?;
        let mut hash = Sha256::new();
        let mut piece = vec![0; 1 << 20];
        let mut seen = 0;
        loop {
            if !more(seen) {
                return Err(Problem::Stopped);
            }
            let n = match from.read(&mut piece) {
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(Problem::Incomplete),
            };
            if n == 0 {
                break;
            }
            seen += n as u64;
            if seen > self.bytes {
                return Err(Problem::Different);
            }
            hash.update(&piece[..n]);
            file.write_all(&piece[..n]).map_err(Problem::Disk)?;
        }
        if seen < self.bytes {
            return Err(Problem::Incomplete);
        }
        if !self.matches(hash) {
            return Err(Problem::Different);
        }
        file.sync_all().map_err(Problem::Disk)?;
        drop(file);
        fs::rename(&part.0, self.path(folder)).map_err(Problem::Disk)
    }

    pub fn remove(&self, folder: &Path) -> io::Result<()> {
        gone(&self.path(folder))
    }
}

fn gone(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

// Nothing unfinished stays on the disk, however the work ends.
struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
