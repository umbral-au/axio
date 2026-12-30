//! What a file in a project is called, and which names Axio never shows.
use std::path::{Component, Path};

pub fn visible(p: &Path) -> bool {
    !p.as_os_str().is_empty()
        && p.components().all(|part| {
            let Component::Normal(name) = part else {
                return false;
            };
            let Some(name) = name.to_str() else {
                return false;
            };
            #[cfg(windows)]
            if !crate::disk::windows_name(name) {
                return false;
            }
            !name.starts_with('.') && !name.chars().any(char::is_control)
        })
}

pub fn relative_name(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// A path as programs write it: without the prefix Windows adds to a
/// canonical path. The shorter name can lead somewhere else, for example if
/// it ends in a dot, so it is for reading and comparing only.
pub fn without_prefix(path: &str) -> String {
    match path.strip_prefix(r"\\?\") {
        Some(rest) if rest.starts_with(r"UNC\") => format!(r"\\{}", &rest[4..]),
        Some(rest) => rest.to_owned(),
        None => path.to_owned(),
    }
}

#[test]
fn a_canonical_path_loses_only_the_prefix_of_windows() {
    for (path, expected) in [
        (r"\\?\C:\work\tide", r"C:\work\tide"),
        (r"\\?\UNC\server\share\tide", r"\\server\share\tide"),
        (r"C:\work\tide", r"C:\work\tide"),
        ("/work/tide", "/work/tide"),
    ] {
        assert_eq!(without_prefix(path), expected);
    }
}
