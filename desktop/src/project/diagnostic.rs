//! Explicitly selected terminal locations. Never interpret a terminal string
//! as a URL, shell expression or fuzzy file search.
use super::{Dock, Project, Selection, position};
use crate::{agent::review_text, disk, drafts};
use std::path::Path;

const SELECT: &str = "Select a project location such as src/main.rs:12:4 in the terminal.";
const UNAVAILABLE: &str =
    "Couldn’t open that file. Select a regular text file inside this project.";
const MISSING: &str =
    "That line or column is unavailable. Check the location or select just the path and line.";

fn location(text: &str) -> Option<(&str, usize, usize)> {
    let text = text
        .strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .unwrap_or(text);
    let text = text.trim_matches([' ', '\t']);
    if text.len() > 4096 || !review_text::visible(text, false) {
        return None;
    }
    let text = text.strip_prefix("--> ").unwrap_or(text);
    // A diagnostic can refer to more files in its explanation. Only
    // the location at the start of the selected line is actionable.
    let text = text.split_once(": ").map_or(text, |(head, _)| head);
    let text = text.strip_suffix(':').unwrap_or(text);
    if let Some(position) = super::position_suffix(text) {
        return Some(position);
    }
    let number = |s: &str| s.parse().ok().filter(|n| *n > 0 && !s.starts_with('+'));
    if let Some((path, line)) = text.rsplit_once("#L") {
        return Some((path, number(line)?, 1));
    }
    let (path, coords) = text.strip_suffix(')')?.rsplit_once('(')?;
    let (line, col) = coords.split_once(',').unwrap_or((coords, "1"));
    Some((path, number(line)?, number(col)?))
}

fn file(root: &Path, path: &str) -> Option<String> {
    // Reject remote and device paths before any filesystem queries. A
    // relative diagnostic always starts at the project, even after cd.
    let path = path.replace('\\', "/");
    if path.starts_with("//") || path.ends_with('/') || path.contains('?') {
        return None;
    }
    #[cfg(windows)]
    let root = {
        let name = root.to_str()?;
        Path::new(name.strip_prefix(r"\\?\").unwrap_or(name))
    };
    let path = Path::new(&path);
    let relative = if path.is_absolute() {
        path.strip_prefix(root).ok()?
    } else {
        path.strip_prefix(".").unwrap_or(path)
    };
    if !super::visible(relative) {
        return None;
    }
    let name = super::relative_name(relative);
    (!name.contains(':') && !drafts::sensitive_path(&name)).then_some(name)
}

impl Project {
    pub fn open_diagnostic(&mut self, selected: &str) -> Result<Selection, &'static str> {
        let (path, line, column) = location(selected).ok_or(SELECT)?;
        let name = file(&self.root, path).ok_or(UNAVAILABLE)?;
        if drafts::data_root().is_some_and(|d| self.root.join(&name).starts_with(d)) {
            return Err(UNAVAILABLE);
        }
        // select_verified normally reuses a dirty buffer without opening
        // its backing file. Do not follow a diagnostic to a replaced link.
        if self
            .buffers
            .get(&name)
            .is_some_and(super::Buffer::keep_edits)
        {
            super::regular(&self.root, &name)
                .and_then(|p| disk::read(&p))
                .map_err(|_| UNAVAILABLE)?;
        }
        let selection = self
            .select_verified(&name, |text| {
                position::offset(text, line, column)
                    .and_then(|i| Selection::from_bytes(text, i..i, false))
                    .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))
            })
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::InvalidInput => MISSING,
                _ => UNAVAILABLE,
            })?;
        self.dock = Some(Dock::Editor);
        self.review = false;
        self.work.expanded = false;
        Ok(selection)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::fixture;
    use std::fs;

    fn at(n: usize) -> Selection {
        Selection {
            anchor: n,
            caret: n,
        }
    }

    #[test]
    fn terminal_locations_use_open_edits_and_one_based_grapheme_columns() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        p.select("src/clock.rs").unwrap();
        let edited = "first\r\n🦀e\u{301}nd";
        p.edit(edited.into());
        let absolute = p.root.join("src/clock.rs");
        let absolute = absolute.to_str().unwrap().trim_start_matches(r"\\?\");
        for location in [
            "./src/clock.rs:2:3",
            "  --> src/clock.rs:2:3 ",
            r"src\clock.rs(2,3)",
            &format!("{absolute}:2:3:"),
        ] {
            p.select("README.md").unwrap();
            assert_eq!(
                p.open_diagnostic(location).unwrap(),
                at(if cfg!(axio_appkit) { 11 } else { 14 }),
                "{location}"
            );
            assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
            assert_eq!(p.current().unwrap().text, edited);
            assert!(p.current().unwrap().dirty());
            assert!(p.editing() && !p.review && !p.work.expanded);
        }
        assert_eq!(p.open_diagnostic("src/clock.rs:2").unwrap(), at(7));
        assert_eq!(p.open_diagnostic("src/clock.rs#L2").unwrap(), at(7));
        fs::write(root.join("with space.rs"), "one\ntwo").unwrap();
        assert_eq!(p.open_diagnostic("with space.rs:2:4").unwrap(), at(7));
        assert_eq!(
            fs::read_to_string(root.join("src/clock.rs")).unwrap(),
            "before"
        );
    }

    #[test]
    fn terminal_locations_recognize_one_leading_diagnostic_without_guessing() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        for text in [
            "src/clock.rs:1:3: error: no such name\r\n",
            "src/clock.rs(1,3): warning C123: check README.md:1:2",
            "src/clock.rs:1:3: note: other locations are ignored",
        ] {
            assert_eq!(p.open_diagnostic(text).unwrap(), at(2));
            assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
        }
        for invalid in [
            "src/clock.rs:1:3: error\nREADME.md:1:3",
            "missing:1:2: error: see src/clock.rs:1:3",
            "src/clock.rs:1:3: hidden\u{202e} words",
            "src/clock.rs:1:3: \n\n",
            "not a location: src/clock.rs:1:3",
        ] {
            assert!(p.open_diagnostic(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn terminal_location_does_not_revive_a_replaced_file_or_discard_edits() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        p.select("src/clock.rs").unwrap();
        p.select("README.md").unwrap();
        let target = root.join("src/clock.rs");
        fs::write(&target, b"other\0content").unwrap();
        assert!(p.open_diagnostic("src/clock.rs:1").is_err());
        assert_eq!(p.active.as_deref(), Some("README.md"));
        fs::write(&target, "restored").unwrap();
        p.select("src/clock.rs").unwrap();
        p.edit("revised".into());
        p.select("README.md").unwrap();
        fs::remove_file(&target).unwrap();
        fs::hard_link(root.join("README.md"), target).unwrap();
        assert!(p.open_diagnostic("src/clock.rs:1").is_err());
        assert_eq!(p.active.as_deref(), Some("README.md"));
        assert_eq!(p.buffers["src/clock.rs"].text, "revised");
    }

    #[test]
    fn terminal_location_refusals_leave_tabs_and_current_work_alone() {
        let root = fixture();
        let other = fixture();
        let mut p = Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        p.edit("my work".into());
        p.work.expanded = true;
        fs::write(root.join(".env"), "private").unwrap();
        fs::write(root.join("secret.txt"), "private").unwrap();
        fs::write(root.join("binary"), b"a\0b").unwrap();
        fs::hard_link(other.join("README.md"), root.join("linked")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("src/clock.rs"), root.join("alias")).unwrap();
        for location in [
            "",
            "src/clock.rs:0",
            "src/clock.rs:1:0",
            "src/clock.rs:2",
            "src/clock.rs:1:8",
            "src/clock.rs:1:1:2",
            "src/clock.rs#L0",
            "src/clock.rs:18446744073709551615",
            "src/clock.rs:18446744073709551616",
            "src/clock.rs:1\nREADME.md:1",
            "src/\u{200b}clock.rs:1",
            ".env:1",
            "secret.txt:1",
            "src/../README.md:1",
            "src/clock.rs:stream:1",
            "missing:1",
            "alias:1",
            "linked:1",
            "binary:1",
            "https://example.invalid/src/clock.rs:1",
            "file:///src/clock.rs:1",
            r"\\server\share\src\clock.rs:1",
            &format!("{}:1", other.join("README.md").display()),
        ] {
            assert!(p.open_diagnostic(location).is_err(), "{location}");
            assert_eq!(p.active.as_deref(), Some("README.md"));
            assert_eq!(p.current().unwrap().text, "my work");
            assert!(p.work.expanded);
            assert_eq!(p.tabs, ["README.md"]);
        }
    }
}
