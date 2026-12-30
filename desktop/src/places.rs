//! Where Axio keeps its own data.
use std::io;
use std::path::PathBuf;

pub fn reject() -> io::Error {
    io::Error::other("Cannot use this recovery folder or its contents.")
}

pub fn data_dir() -> io::Result<PathBuf> {
    let from_env = |s: &str| {
        std::env::var_os(s)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if let Some(path) = from_env("AXIO_DIR") {
        return path.is_absolute().then_some(path).ok_or_else(reject);
    }
    #[cfg(windows)]
    {
        Ok(from_env("LOCALAPPDATA")
            .filter(|v| v.is_absolute())
            .ok_or_else(reject)?
            .join("axio"))
    }
    #[cfg(unix)]
    {
        Ok(from_env("XDG_DATA_HOME")
            .filter(|p| p.is_absolute())
            .or_else(|| {
                from_env("HOME")
                    .filter(|p| p.is_absolute())
                    .map(|p| p.join(".local/share"))
            })
            .ok_or_else(reject)?
            .join("axio"))
    }
}

pub fn data_root() -> Option<PathBuf> {
    data_dir()
        .ok()
        .map(|path| path.canonicalize().unwrap_or(path))
}
