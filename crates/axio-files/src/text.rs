//! Opens a regular text file of a project, never one that a link leads to.
use crate::names::visible;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

pub const LIMIT: u64 = 1024 * 1024;

pub fn problem(reason: &str) -> io::Error {
    io::Error::other(reason)
}

pub fn regular(root: &Path, name: &str) -> io::Result<PathBuf> {
    let file = root.join(name);
    if !visible(Path::new(name))
        || file.canonicalize()? != file
        || !file.symlink_metadata()?.is_file()
        || !crate::disk::plain(&file.symlink_metadata()?)
    {
        return Err(problem("Choose a regular file inside the project."));
    }
    Ok(file)
}

pub fn read_text(path: &Path) -> io::Result<String> {
    let file = crate::disk::read(path)?;
    if !file.metadata()?.is_file() {
        return Err(problem("Choose a regular text file."));
    }
    read_bounded(file)
}

fn read_bounded(file: fs::File) -> io::Result<String> {
    let mut data = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut data)?;
    if data.len() as u64 > LIMIT {
        return Err(problem("The editor opens files up to 1 MiB."));
    }
    let text =
        String::from_utf8(data).map_err(|_| problem("Only UTF-8 text files are supported."))?;
    if text.contains('\0') {
        return Err(problem("This looks like a binary file."));
    }
    Ok(text)
}
