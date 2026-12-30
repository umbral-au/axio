//! Tells one file or folder from another one with the same name.
use std::fs::File;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::Path;

// Tells a repository from another one put in its place.
pub fn identity(folder: &Path) -> Option<(u64, u64)> {
    number(&crate::disk::read(folder).ok()?)
}

pub fn number(file: &File) -> Option<(u64, u64)> {
    #[cfg(unix)]
    let found = file.metadata().map(|m| (m.dev(), m.ino()));
    #[cfg(windows)]
    let found = crate::disk::info(file).map(|(volume, index, _)| (volume, index));
    found.ok()
}
