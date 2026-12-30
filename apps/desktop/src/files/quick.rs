use crate::project;
use std::path::{Path, PathBuf};

pub(crate) fn line_column(input: &str) -> Option<(usize, usize)> {
    if input.len() > 48 || input.chars().any(char::is_control) {
        return None;
    }
    let input = input.trim();
    let target = format!(":{}", input.strip_prefix(':').unwrap_or(input));
    let (path, line, column) = project::position_suffix(&target)?;
    path.is_empty().then_some((line, column))
}

// Breadth first so a deep tree cannot hide all top-level files. Inspect
// metadata only. Project::select rechecks the path before opening any bytes.
pub(crate) fn files(root: &Path, cancelled: impl Fn() -> bool) -> (Vec<String>, bool) {
    use std::collections::VecDeque;
    let mut dirs = VecDeque::from([PathBuf::new()]);
    let mut partial = false;
    let mut names = vec![];
    let mut remaining = 20_000;
    'scan: while let Some(folder) = dirs.pop_front() {
        if cancelled() {
            break;
        }
        let path = root.join(&folder);
        if !path.canonicalize().is_ok_and(|real| real == path) {
            partial = true;
            continue;
        }
        let Ok(entries) = std::fs::read_dir(path) else {
            partial = true;
            continue;
        };
        for item in entries {
            if cancelled() {
                break 'scan;
            }
            if remaining == 0 {
                partial = true;
                break 'scan;
            }
            remaining -= 1;
            let Ok(item) = item else {
                partial = true;
                continue;
            };
            let relative = folder.join(item.file_name());
            if !project::visible(&relative) {
                continue;
            }
            match item.file_type() {
                Ok(t) if t.is_file() => names.push(project::relative_name(&relative)),
                Ok(t) if t.is_dir() => {
                    if !matches!(
                        item.file_name().to_str(),
                        Some("node_modules" | "target" | "dist" | "build")
                    ) {
                        dirs.push_back(relative);
                    }
                }
                Err(_) => partial = true,
                _ => {}
            }
        }
    }
    names.sort_unstable();
    (names, partial)
}
