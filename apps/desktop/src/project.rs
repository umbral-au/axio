mod buffer;
mod diagnostic;
pub(crate) use diagnostic::diagnostic_at;
pub mod lines;
mod manage;
mod merge;
mod navigation;
mod open_files;
mod opening;
pub mod position;
mod showing;
mod tree;
pub use buffer::{Buffer, Conflict};
pub use manage::Target;
pub use merge::combine_at;
pub use navigation::Selection;
pub(crate) use tree::Tree as Files;

pub use crate::chats::{Added, Chat, Earlier, FollowUp, MAX_FOLLOW_UPS, Queued};
pub(crate) use axio_files::names::{relative_name, visible};
use axio_files::text::{LIMIT, problem};
pub(crate) use axio_files::text::{read_text, regular};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
#[cfg(all(unix, test))]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

// Parse the location separately from resolving the path. Only files already
// admitted by the project browser or link resolver can be opened.
pub fn position_suffix(s: &str) -> Option<(&str, usize, usize)> {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit());
    let number = |part: &str| part.parse::<usize>().ok().filter(|n| *n > 0);
    let (head, last) = s.rsplit_once(':')?;
    if !digits(last) {
        return None;
    }
    if let Some((path, line)) = head.rsplit_once(':')
        && digits(line)
    {
        return Some((path, number(line)?, number(last)?));
    }
    Some((head, number(last)?, 1))
}

#[derive(Default)]
pub struct Project {
    pub drafts: Option<crate::drafts::Recovery>,
    // Recovery slot to chat index. New chats initially use their own index.
    pub prompt_order: Vec<usize>,
    pub recoverable: bool,
    // What the next launch restores, once the user has chosen to return to
    // their place. A slot can also wait for a folder that has not opened.
    pub keep: Option<crate::drafts::Keep>,
    pub absent: Option<crate::drafts::Row>,
    // The chat that was selected while its saved session loads.
    pub returning: Option<(usize, String)>,
    // The chat on screen that the one being loaded takes the place of. A
    // prompt sent from it would leave the earlier conversation out.
    pub awaiting: Option<usize>,
    pub organization: Option<crate::drafts::Organization>,
    pub organization_unavailable: bool,
    pub organized: Vec<crate::saved::Saved>,
    // Chats the last window had open, until they are opened here.
    pub left: Vec<crate::drafts::Left>,
    pub queues: Option<crate::drafts::Queues>,
    pub queues_found: bool,
    // A failed deletion must not turn recovery on or leave a partial copy.
    pub(crate) queue_undo: Option<crate::storage::queues::HeldCopies>,
    pub positions: BTreeMap<String, usize>,
    pub panes: Option<crate::drafts::Panes>,
    pub work: crate::work::Work,
    pub open: OpenProject,
    pub selected: usize,
    pub collapsed: bool,
    pub dock: Option<Dock>,
    /// The pane that made room for the chat, until somebody opens another.
    pub aside: Option<Dock>,
    pub review: bool,
    pub history: crate::chats::History,
    pub changes: crate::changes::Comparison,
}

/// What is open of a project: its folder, the list of its files, the tabs with
/// their text and what was visited. It knows no chat, and nothing of recovery.
#[derive(Default)]
pub struct OpenProject {
    pub root: PathBuf,
    /// Git kept its records at the top of this folder when it was opened.
    pub git: bool,
    /// Whose linked worktree this folder is, from Git's own records.
    pub linked: Option<crate::group::Linked>,
    pub linking: crate::group::Reads,
    pub files: tree::Tree,
    pub file_scan: Option<gpui::Task<()>>,
    pub editor_scan: Option<gpui::Task<()>>,
    pub active: Option<String>,
    pub buffers: BTreeMap<String, Buffer>,
    pub tabs: Vec<String>,
    pub closed: Vec<navigation::ClosedTab>,
    pub recent: Vec<String>,
    pub navigation: navigation::History,
    pub search: crate::search::Latest,
}

impl std::ops::Deref for Project {
    type Target = OpenProject;
    fn deref(&self) -> &OpenProject {
        &self.open
    }
}

impl std::ops::DerefMut for Project {
    fn deref_mut(&mut self) -> &mut OpenProject {
        &mut self.open
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dock {
    Files,
    Editor,
    Changes,
}

pub fn read_copy(path: &Path) -> io::Result<String> {
    let supported = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("txt"));
    if !supported
        || !path
            .file_name()
            .is_some_and(|name| visible(Path::new(name)))
        || !path.symlink_metadata()?.is_file()
    {
        return Err(problem("Choose a regular .txt or .md draft copy."));
    }
    let text = read_text(path)?;
    if text.is_empty() {
        return Err(problem("That draft copy is empty."));
    }
    Ok(text)
}

/// Whether this folder or one above it is in Git, so that its files have an
/// earlier version to go back to.
pub fn in_git(root: &Path) -> bool {
    root.ancestors()
        .any(|folder| folder.join(".git").symlink_metadata().is_ok())
}

impl Project {
    pub fn open(root: &Path) -> io::Result<Self> {
        let root = root.canonicalize()?;
        let files = Self::list(&root)?;
        Ok(Self::with_files(root, files))
    }
    // Separate from the project so a slow folder can be read on a worker.
    pub fn list(root: &Path) -> io::Result<Files> {
        Files::default().scan(root).read()
    }
    pub fn with_files(root: PathBuf, files: Files) -> Self {
        let mut project = Self {
            open: OpenProject {
                root,
                files,
                ..Default::default()
            },

            ..Self::default()
        };
        project.git = project.root.join(".git").symlink_metadata().is_ok();
        #[cfg(all(feature = "voice-local", not(axio_apple_voice)))]
        crate::local::exclude_project(&project.root);
        project
    }

    pub fn dirty(&self) -> bool {
        self.queue_undo.is_some()
            || self.work.chats.iter().any(|c| {
                c.has_draft() || !c.follow_ups.is_empty() || c.agent.pending_prompt().is_some()
            })
            || self.buffers.values().any(Buffer::dirty)
    }
    // Unsaved work that closing the window would lose.
    pub fn unkept(&self) -> bool {
        self.dirty()
            && (self.keep.is_none()
                || self.drafts.is_none()
                || self.loses_follow_ups()
                || self.loses_pictures()
                || self.expires_soon())
    }
    pub fn loses_pictures(&self) -> bool {
        self.work.chats.iter().any(|c| !c.pictures.is_empty())
    }
}
pub fn save_copy(path: &Path, text: &str) -> io::Result<()> {
    if text.contains('\0') || text.len() as u64 > LIMIT {
        return Err(problem("Only UTF-8 text up to 1 MiB can be saved."));
    }
    let mut out = crate::disk::create(path)?;
    if let Err(e) = out.write_all(text.as_bytes()).and_then(|_| out.sync_all()) {
        let _ = fs::remove_file(path);
        return Err(e);
    }
    Ok(())
}

// The view's text is the selectable content. Neither Find nor Copy sees
// a change marker, even when the source itself starts with "+ " or "- ".
pub struct Review {
    pub text: String,
    // One ASCII tag per logical line. Bit 7 denotes a missing line ending.
    pub marks: Vec<u8>,
}

pub const NO_EOL: u8 = 0x80;

#[cfg(test)]
fn combine(base: &str, draft: &str, disk: &str) -> Option<String> {
    merge::combine_at(
        base,
        draft,
        disk,
        Selection {
            anchor: 0,
            caret: 0,
        },
    )
    .map(|(text, _)| text)
}

fn review_lines(s: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    for (i, c) in s.match_indices(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']) {
        if c == "\r" && s[i + 1..].starts_with('\n') {
            continue;
        }
        let end = i + c.len();
        lines.push(&s[start..end]);
        start = end;
    }
    if start < s.len() {
        lines.push(&s[start..]);
    }
    lines
}

pub fn diff(original: &str, working: &str) -> Review {
    let rows = crate::changes::line_edits(&review_lines(original), &review_lines(working));
    let mut text = String::new();
    let mut marks = Vec::with_capacity(rows.len());
    for (tag, line) in rows {
        if marks.last().is_some_and(|mark| mark & NO_EOL != 0) {
            text.push('\n');
        }
        text.push_str(line);
        let ended = line.ends_with(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']);
        marks.push(if ended { tag } else { tag | NO_EOL });
    }
    Review { text, marks }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn draft_recovery_only_opens_explicit_regular_text_copies() {
        let root = fixture();
        let path = root.join("saved.md");
        save_copy(&path, "Working draft 🌿\n").unwrap();
        assert_eq!(read_copy(&path).unwrap(), "Working draft 🌿\n");
        for name in [
            ".hidden.md",
            "keys.pem",
            "empty.txt",
            "binary.txt",
            "invalid.txt",
            "too-big.md",
            #[cfg(unix)]
            "alias.md",
            "src",
        ] {
            let file = root.join(name);
            match name {
                "src" => {}
                #[cfg(unix)]
                "alias.md" => std::os::unix::fs::symlink(&path, &file).unwrap(),
                "binary.txt" => fs::write(&file, [1, 0, 2]).unwrap(),
                "invalid.txt" => fs::write(&file, [255]).unwrap(),
                "empty.txt" => fs::write(&file, []).unwrap(),
                "too-big.md" => fs::File::create(&file).unwrap().set_len(LIMIT + 1).unwrap(),
                _ => fs::write(&file, "test").unwrap(),
            }
            assert!(read_copy(&file).is_err(), "{name}");
        }
    }

    #[test]
    fn combine_accepts_an_identical_external_save_without_writing() {
        let root = fixture();
        let path = root.join("README.md");
        let mut p = Project::open(&root).unwrap();
        p.select("README.md").unwrap();
        p.edit("same draft".into());
        fs::write(&path, "different").unwrap();
        assert!(p.check_disk());
        fs::write(&path, "same draft").unwrap();
        let file = fs::File::open(&path).unwrap();
        assert!(p.check_disk());
        assert!(p.current().unwrap().conflict.is_none());
        assert!(!p.current().unwrap().dirty());
        assert_eq!(p.save_all().unwrap(), 0);
        p.save().unwrap();
        #[cfg(unix)]
        assert_eq!(
            file.metadata().unwrap().ino(),
            path.metadata().unwrap().ino()
        );
        drop(file);
        p.edit("next draft".into());
        fs::write(&path, "newer").unwrap();
        assert!(p.save().is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "newer");
    }
}

#[cfg(test)]
pub(crate) struct Fixture(std::path::PathBuf);
#[cfg(test)]
impl std::ops::Deref for Fixture {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
#[cfg(test)]
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
#[cfg(test)]
pub(crate) fn fixture() -> Fixture {
    static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "axio-window-{}-{}",
        std::process::id(),
        ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir(&path).unwrap();
    let root = Fixture(path);
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(root.join("README.md"), "read me").unwrap();
    std::fs::write(root.join("src/clock.rs"), "before").unwrap();
    root
}

#[cfg(test)]
#[test]
fn independent_edits_keep_middle_lines_once() {
    let review = diff(
        "one\n+ literal\ntwo\n雪\nlast\n",
        "new\n+ literal\ntwo\n雪\nend\n",
    );
    assert_eq!(review.text, "one\nnew\n+ literal\ntwo\n雪\nlast\nend\n");
    assert_eq!(review.marks, b"-+   -+");
}

#[cfg(test)]
#[test]
fn diff_keeps_unchanged_suffix_and_reports_added_lines() {
    let review = diff("one\ntwo\nthree\n", "one\n2\n2b\nthree\n");
    assert_eq!(review.text, "one\ntwo\n2\n2b\nthree\n");
    assert_eq!(review.marks, b" -++ ");
}

#[cfg(test)]
#[test]
fn review_keeps_line_endings_and_marks_missing_newlines_outside_the_source() {
    let review = diff("a\r\nb\rc\u{2028}d\u{85}old", "a\r\nb\rc\u{2028}d\u{85}new");
    assert_eq!(review.text, "a\r\nb\rc\u{2028}d\u{85}old\nnew");
    assert_eq!(&review.marks[..4], b"    ");
    assert_eq!(&review.marks[4..], [b'-' | NO_EOL, b'+' | NO_EOL]);
    assert_eq!(diff("", "\n").marks, b"+");
    assert_eq!(diff("x", "").marks, [b'-' | NO_EOL]);
    assert!(diff("", "").marks.is_empty());
    let review = diff("x\n- item", "x\n- item");
    assert_eq!(review.text, "x\n- item");
    assert_eq!(review.marks, [b' ', b' ' | NO_EOL]);
}

#[cfg(test)]
#[test]
fn saving_drafts_never_clobbers_existing_files_or_writes_binary_text() {
    let root = fixture();
    let path = root.join("Notes.md");
    assert!(save_copy(&path, "hello\0tail").is_err());
    assert!(!path.exists());
    save_copy(&path, "first 🌙").unwrap();
    assert!(save_copy(&path, "second").is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "first 🌙");
    #[cfg(unix)]
    assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
}

#[cfg(test)]
#[test]
fn browsing_nested_folders_keeps_siblings_open_without_touching_drafts() {
    let root = fixture();
    fs::create_dir(root.join("docs")).unwrap();
    fs::write(root.join("docs/tide.md"), "low").unwrap();
    fs::create_dir(root.join("src/nested")).unwrap();
    fs::write(root.join("src/nested/day.rs"), "sky").unwrap();
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.edit("draft".into());
    p.browse(Path::new("docs")).unwrap();
    p.browse(Path::new("src/nested")).unwrap();
    let names = |p: &Project| {
        p.files
            .entries
            .iter()
            .map(|e| e.0.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&p),
        [
            "docs",
            "docs/tide.md",
            "src",
            "src/nested",
            "src/nested/day.rs",
            "src/clock.rs",
            "README.md"
        ]
    );
    fs::remove_file(root.join("docs/tide.md")).unwrap();
    fs::write(root.join("docs/夜.md"), "night").unwrap();
    p.browse(Path::new("")).unwrap();
    assert_eq!(names(&p)[1], "docs/夜.md");
    assert_eq!(p.current().unwrap().text, "draft");
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "read me"
    );
}

#[cfg(test)]
#[test]
fn combine_preserves_line_endings_and_rejects_overlapping_or_ambiguous_changes() {
    let base = "a\r\n🪸\r\nz";
    assert_eq!(
        combine(base, "A\r\n🪸\r\nz", "a\r\n🪸\r\nZ"),
        Some("A\r\n🪸\r\nZ".into())
    );
    assert_eq!(
        combine(base, "a\r\n🪸\r\nz\nmore", "🪸\r\nz"),
        Some("🪸\r\nz\nmore".into())
    );
    assert_eq!(combine(base, "A\r\n🪸\r\nz", "B\r\n🪸\r\nz"), None);
    assert_eq!(combine("a\nb", "a\nL\nb", "a\nD\nb"), None);
    assert_eq!(combine("a\nb\nc", "A\nb\nC", "a\nB\nc"), None);
    assert_eq!(combine("a\nb", "a\nb", "b"), None);
}
