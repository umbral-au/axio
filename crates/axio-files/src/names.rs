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
