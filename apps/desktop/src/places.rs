//! Where Axio keeps its own data.
use std::io;
use std::path::PathBuf;

pub fn reject() -> io::Error {
    io::Error::other("Cannot use this recovery folder or its contents.")
}

pub fn data_dir() -> io::Result<PathBuf> {
    use axio_protocol::folder;
    let from_env = |s: &str| {
        std::env::var_os(s)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if let Some(path) = from_env(folder::DIR_VARIABLE) {
        return path.is_absolute().then_some(path).ok_or_else(reject);
    }
    #[cfg(windows)]
    {
        Ok(from_env(folder::LOCAL_APP_DATA)
            .filter(|v| v.is_absolute())
            .ok_or_else(reject)?
            .join(folder::NAME))
    }
    #[cfg(unix)]
    {
        Ok(from_env(folder::XDG_DATA_HOME)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                from_env("HOME")
                    .filter(|p| p.is_absolute())
                    .map(|p| p.join(folder::LOCAL_SHARE))
            })
            .ok_or_else(reject)?
            .join(folder::NAME))
    }
}

/// The data folder chosen for this app instead of the usual one.
#[cfg(unix)]
pub fn own_data() -> Option<PathBuf> {
    let data = std::env::var_os("AXIO_DIR").filter(|data| !data.is_empty());
    data.map(PathBuf::from)
}

pub fn data_root() -> Option<PathBuf> {
    data_dir()
        .ok()
        .map(|path| path.canonicalize().unwrap_or(path))
}
