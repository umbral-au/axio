//! What several tests need of a saved file.
use super::*;

pub(crate) fn stored(path: &Path) -> String {
    let raw = fs::read(path).unwrap();
    #[cfg(windows)]
    let raw = windows::protect(raw, false).unwrap();
    String::from_utf8(raw).unwrap()
}

/// Writes a file the way a store does, and returns what is on disk.
pub(crate) fn store(path: &Path, text: &str) -> Vec<u8> {
    let bytes = text.as_bytes().to_vec();
    #[cfg(windows)]
    let bytes = windows::protect(bytes, true).unwrap();
    fs::write(path, &bytes).unwrap();
    bytes
}
