//! Insert a project-relative name as editable prompt text.

use crate::*;
use picker::{Entry, List, Look, Picker, Rows, list::Fill};
use std::borrow::Cow;
use std::ops::Range;

#[derive(Clone, PartialEq, Eq)]
struct Destination {
    project: usize,
    chat: usize,
    revision: u64,
    selection: Range<usize>,
}

impl List for Destination {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Insert file path".into()
    }

    fn field(&self) -> (i32, &'static str) {
        (7, "File name or path, optional line and column")
    }

    fn keys(&self) -> &'static str {
        "Picker DraftPicker"
    }

    fn caret(&self, text: &str) -> Option<usize> {
        Some(text.encode_utf16().count())
    }

    fn returns(&self) -> Option<&'static str> {
        Some("↵  Insert name only")
    }

    fn pending(&self) -> &'static str {
        "Inserting when ready…"
    }

    fn look<'a>(&self, entry: &'a Entry) -> Look<'a> {
        let (folder, title) = entry.label.rsplit_once('/').unwrap_or(("", &entry.label));
        Look {
            folder,
            title,
            hint: entry.hint.as_str().into(),
        }
    }

    fn nothing(&self, rows: &Rows, app: &Axio) -> &'static str {
        if app.picker.as_ref().is_some_and(|p| p.position.is_some())
            && app.field.text().trim().starts_with(':')
        {
            "Open a file first, or enter a file name before the line number."
        } else if rows.entries.is_empty() {
            "No visible project files found."
        } else {
            "Try a shorter search or clear the field."
        }
    }

    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            if let Some(picker) = &mut app.picker {
                picker.search_paths(&app.projects[app.index].active, &app.field.text());
            }
        })
    }
}

impl Axio {
    pub(crate) fn open_paths(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut back) = self.leave_list(window, cx) else {
            return;
        };
        let Some(destination) = self.path_destination() else {
            self.focus_editor(window, cx);
            return;
        };
        back.restore = Some(self.editor.view.focus_handle(cx));
        let rows = self.file_rows(true, window, cx);
        let initial = destination.initial(&self.editor.text());
        self.show_rows(destination, rows, &initial, back, window, cx);
    }

    pub fn project_composer(&self) -> bool {
        self.index != 0 && !self.local_composer() && self.project().chat().agent.asks().is_none()
    }

    fn path_destination(&self) -> Option<Destination> {
        Some(Destination {
            project: self.index,
            chat: self.project().selected,
            revision: self.editor.revision(),
            selection: self.editor.prompt_range()?,
        })
    }

    pub fn file_drop_target(&self, prompt: gpui::Div, cx: &Context<Self>) -> gpui::Div {
        // GPUI translates a platform drop to a left release, but suppresses
        // on_drop after keyboard input. Hit-test the release even after typing.
        let pending = self.file_offer.clone();
        let exit = pending.clone();
        let release = pending.clone();
        let this = cx.weak_entity();
        prompt
            .on_drag_move::<gpui::ExternalPaths>(move |event, _, cx| {
                let mut offer = pending.borrow_mut();
                // A review can hide the target while an older drag exits.
                let files = event.drag(cx).paths();
                let files = if files.len() <= 16 { files } else { &[] };
                if offer.as_deref() != Some(files) {
                    *offer = Some(files.to_vec());
                }
            })
            .child(
                gpui::canvas(
                    |bounds, w, _| w.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
                    move |bounds, hit, w, cx| {
                        if release.borrow().is_some()
                            && cx.has_active_drag()
                            && hit.bounds.contains(&w.mouse_position())
                        {
                            w.paint_quad(gpui::outline(
                                bounds,
                                theme::FOCUS_RING,
                                gpui::BorderStyle::Solid,
                            ));
                        }
                        // Exit can arrive outside the prompt. Do not keep an old
                        // offer for the next drag or a later ordinary click.
                        w.on_mouse_event(move |_: &gpui::FileDropEvent, phase, _, _| {
                            if phase == gpui::DispatchPhase::Capture {
                                exit.take();
                            }
                        });
                        let cancel = release.clone();
                        w.on_mouse_event(move |_: &gpui::MouseDownEvent, phase, w, cx| {
                            if phase == gpui::DispatchPhase::Capture && cancel.take().is_some() {
                                cx.stop_active_drag(w);
                            }
                        });
                        w.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, w, cx| {
                            if phase == gpui::DispatchPhase::Capture
                                && let Some(paths) = release.take()
                                && event.button == gpui::MouseButton::Left
                                && hit.is_hovered_at(event.position, w)
                                && cx.stop_active_drag(w)
                            {
                                cx.stop_propagation();
                                let _ = this.update(cx, |app, cx| {
                                    app.act(
                                        Command::Prompt(prompt::Command::DropPaths(paths)),
                                        w,
                                        cx,
                                    )
                                });
                            }
                        });
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
    }

    fn can_drop_paths(&self, window: &Window) -> bool {
        if self.voice.active.is_some() {
            return false;
        }
        #[cfg(feature = "voice-local")]
        if self.voice.hands_free.is_some() {
            return false;
        }
        self.project_composer()
            && !self.project().chat().archived
            && self.input.is_none()
            && !self.covered()
            && !self.work().expanded
            && self.checking.is_none()
            && !self.decision_pending(window)
            && (!self.compact(window) || self.project().dock.is_none())
    }

    pub fn drop_paths(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_drop_paths(window) {
            return;
        }
        if pictures::all_named(&paths) {
            let sources = paths.into_iter().map(pictures::Source::File);
            return self.add_pictures(sources.collect(), cx);
        }
        let Some(target) = self.path_destination() else {
            return;
        };
        if !(1..=16).contains(&paths.len()) {
            self.tell(BAD_DROP);
            cx.notify();
            return;
        }
        let root = self.project().root.clone();
        let read = cx.background_executor().spawn(async move {
            let names = drop_names(&root, &paths, drafts::data_root().as_deref());
            (root, names)
        });
        self.path_drop = Some(cx.spawn_in(window, async move |this, cx| {
            let (root, names) = read.await;
            let _ = this.update_in(cx, move |app, w, cx| {
                app.path_drop = None;
                if app.project().root != root || !app.can_drop_paths(w) {
                    return;
                }
                let result = names.and_then(|names| app.insert_dropped(&target, &names));
                match result {
                    Ok(()) => {
                        app.show_draft(w, cx);
                        app.tell("Inserted relative paths only. No file contents added.");
                    }
                    Err(reason) => app.tell(reason),
                }
                cx.notify();
            });
        }));
    }

    fn insert_dropped(&self, target: &Destination, names: &[String]) -> Result<(), &'static str> {
        let changed = "The draft or selection changed. Drop the files again.";
        if self.path_destination().as_ref() != Some(target) {
            return Err(changed);
        }
        let text = self.editor.text();
        let value = drop_text(&text, target.selection.clone(), names)?;
        self.editor
            .complete_path(target.revision, &text[..target.selection.start], &value)
            .then_some(())
            .ok_or(changed)
    }

    fn apply_path(&self, path: &str) -> Result<(), &'static str> {
        let changed = "The draft or insertion point changed. Choose the file again.";
        let picker = self.picker.as_ref().ok_or(changed)?;
        let (target, _) = picker.shown::<Destination>().ok_or(changed)?;
        if !self.project_composer()
            || self.path_destination().as_ref() != Some(target)
            || picker.query.as_ref() != Some(&self.field.text().trim().to_lowercase())
            || !picker
                .matches
                .iter()
                .any(|&i| picker.entries[i].label == path)
        {
            return Err(changed);
        }
        let text = self.editor.text();
        let start = prefix(&text, target.selection.clone());
        let value = replacement(&text, start..target.selection.end, path, picker.position)?;
        let root = &self.project().root;
        if drafts::data_root().is_some_and(|d| root.join(path).starts_with(d))
            || project::regular(root, path).is_err()
        {
            return Err("The project file is unavailable. Choose the file again.");
        }
        if !self
            .editor
            .complete_path(target.revision, &text[..start], &value)
        {
            return Err(changed);
        }
        Ok(())
    }

    pub fn place_path(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window)
            || !self.picker.as_ref().is_some_and(Picker::inserting_path)
        {
            return;
        }
        let result = self.apply_path(path);
        self.dismiss_picker(window, cx);
        match result {
            Ok(()) => {
                self.show_draft(window, cx);
                self.tell("File path inserted. Only the name was added to the prompt.");
            }
            Err(reason) => self.tell(reason),
        }
        cx.notify();
    }
}

impl Picker {
    pub fn inserting_path(&self) -> bool {
        self.shown::<Destination>().is_some()
    }
}

impl Destination {
    fn initial(&self, text: &str) -> String {
        let start = prefix(text, self.selection.clone());
        if start < self.selection.start {
            text[start + 1..self.selection.start].into()
        } else {
            String::new()
        }
    }
}

// Only the explicit command completes a token. An ordinary @ in an
// address, a pasted question or a dictation never starts a scan.
fn prefix(text: &str, selection: Range<usize>) -> usize {
    let cursor = selection.start;
    let mut following = text[cursor..].chars();
    if !selection.is_empty()
        || following.next().is_some_and(|c| {
            !c.is_whitespace()
                && !")]}".contains(c)
                && (!".,;!?".contains(c) || following.next().is_some_and(|n| !n.is_whitespace()))
        })
    {
        return cursor;
    }
    let Some(at) = text[..cursor].rfind('@') else {
        return cursor;
    };
    if at > 0 && !text[..at].ends_with(|c: char| c.is_whitespace() || "([{".contains(c)) {
        return cursor;
    }
    let token = &text[at + 1..cursor];
    if token.len() > 4096
        || token.contains(|c: char| c.is_whitespace() || c.is_control() || "`@,;()[]{}".contains(c))
    {
        return cursor;
    }
    at
}

pub(crate) fn allowed(path: &str) -> bool {
    project::visible(Path::new(path))
        && !path.contains(['`', '\\'])
        && !path.contains(" @")
        && agent::review_text::visible(path, false)
        && !drafts::sensitive_name(path)
}

fn replacement(
    text: &str,
    range: Range<usize>,
    path: &str,
    position: Option<(usize, usize)>,
) -> Result<String, &'static str> {
    if !allowed(path) || text.get(range.clone()).is_none() {
        return Err("Choose a visible project path without credentials or formatting controls.");
    }
    let suffix = match position {
        Some((line, 1)) => format!(":{line}"),
        Some((line, column)) => format!(":{line}:{column}"),
        None => String::new(),
    };
    spaced(text, range, &format!("`{path}{suffix}`"))
}

fn spaced(text: &str, range: Range<usize>, body: &str) -> Result<String, &'static str> {
    if text.get(range.clone()).is_none() || body.is_empty() {
        return Err("Choose an insertion point in the project prompt.");
    }
    let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '`');
    let before = if text[..range.start].ends_with(word) {
        " "
    } else {
        ""
    };
    let after = if text[range.end..].starts_with(word) {
        " "
    } else {
        ""
    };
    let value = format!("{before}{body}{after}");
    if text.len() - range.len() + value.len() > 65536 {
        return Err("Shorten the prompt to fit the file path within 64 KiB.");
    }
    Ok(value)
}

const BAD_DROP: &str =
    "Drop up to 16 visible, unlinked files from this project. No paths were inserted.";

fn drop_text(text: &str, range: Range<usize>, names: &[String]) -> Result<String, &'static str> {
    let body = names
        .iter()
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(" ");
    spaced(text, range, &body)
}

// File URLs on macOS can decompose accents even in the project name.
// Only the same canonical folder qualifies, never a case-folded prefix.
#[cfg(target_os = "macos")]
fn same_spelling(a: &str, b: &str) -> bool {
    let nfc = icu_normalizer::ComposingNormalizer::new_nfc();
    a == b || nfc.normalize(a) == nfc.normalize(b)
}

fn under_root<'a>(root: &Path, file: &'a Path) -> Option<&'a Path> {
    if !file.is_absolute() || file.to_str().is_none() {
        return None;
    }
    if let Ok(path) = file.strip_prefix(root) {
        return Some(path);
    }
    #[cfg(target_os = "macos")]
    {
        let mut parts = file.components();
        for expected in root.components() {
            if !same_spelling(
                expected.as_os_str().to_str()?,
                parts.next()?.as_os_str().to_str()?,
            ) {
                return None;
            }
        }
        let remainder = parts.as_path();
        let folder = file.ancestors().nth(remainder.components().count())?;
        if folder.canonicalize().ok()? == root {
            return Some(remainder);
        }
    }
    // Explorer omits the verbatim prefix on drives and network shares.
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let mut base = root.components();
        let mut path = file.components();
        if let (Some(Component::Prefix(p)), Some(Component::Prefix(q))) = (base.next(), path.next())
        {
            match (p.kind(), q.kind()) {
                (Prefix::VerbatimDisk(a), Prefix::Disk(b)) if a == b => {}
                (Prefix::VerbatimUNC(a, x), Prefix::UNC(b, y)) if a == b && x == y => {}
                _ => return None,
            }
            return path.as_path().strip_prefix(base.as_path()).ok();
        }
    }
    None
}

// Only inspect file metadata after an explicit drop. A bad item refuses
// the entire batch so an incomplete list never replaces selected text.
fn drop_names(
    root: &Path,
    files: &[PathBuf],
    data: Option<&Path>,
) -> Result<Vec<String>, &'static str> {
    if !(1..=16).contains(&files.len()) {
        return Err(BAD_DROP);
    }
    let mut names = Vec::new();
    for file in files {
        let path = under_root(root, file).ok_or(BAD_DROP)?;
        if !project::visible(path) || path.as_os_str().len() > 4096 {
            return Err(BAD_DROP);
        }
        let name = project::relative_name(path);
        if !allowed(&name) || data.is_some_and(|base| root.join(path).starts_with(base)) {
            return Err(BAD_DROP);
        }
        let mut current = root.to_owned();
        for part in path.iter() {
            current.push(part);
            let meta = current.symlink_metadata().map_err(|_| BAD_DROP)?;
            if !crate::disk::plain(&meta)
                || (meta.is_dir()
                    && matches!(
                        part.to_str(),
                        Some("target" | "build" | "dist" | "node_modules")
                    ))
            {
                return Err(BAD_DROP);
            }
        }
        // Use the on-disk spelling only after rejecting linked components.
        #[cfg(target_os = "macos")]
        let name = if name.is_ascii() {
            name
        } else {
            let disk = current.canonicalize().map_err(|_| BAD_DROP)?;
            let actual = project::relative_name(disk.strip_prefix(root).map_err(|_| BAD_DROP)?);
            if !same_spelling(&name, &actual)
                || !allowed(&actual)
                || data.is_some_and(|base| disk.starts_with(base))
            {
                return Err(BAD_DROP);
            }
            actual
        };
        let checked = project::regular(root, &name).map_err(|_| BAD_DROP)?;
        if !crate::disk::single(&checked, &checked.symlink_metadata().map_err(|_| BAD_DROP)?) {
            return Err(BAD_DROP);
        }
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_path_prefix_is_explicit_and_never_consumes_surrounding_prose() {
        for (text, token) in [
            ("@", "@"),
            ("look at @src/clock:4:3", "@src/clock:4:3"),
            ("🪸\r\n@src/é", "@src/é"),
            ("See (@src/cl", "@src/cl"),
            ("mail me@example.org", ""),
            ("label@foo", ""),
            ("ordinary text", ""),
            ("@first and then", ""),
            ("@@ambiguous", ""),
        ] {
            let at = text.len();
            assert_eq!(&text[prefix(text, at..at)..], token, "{text}");
        }
        assert_eq!(prefix("@src/main.rs", 4..4), 4);
        assert_eq!(prefix("@main.rs", 5..5), 5);
        assert_eq!(prefix("@main🦀", 5..5), 5);
        assert_eq!(prefix("see @ab. More", 7..7), 4);
        assert_eq!(prefix("choose @ab", 8..10), 8);
        assert_eq!(prefix("see @ab.", 7..7), 4);
    }

    #[test]
    fn insert_path_names_only_one_file_and_counts_the_result_in_bytes() {
        let path = "src/sea salt.rs";
        assert_eq!(
            replacement("a!", 1..1, path, Some((4, 2))).unwrap(),
            " `src/sea salt.rs:4:2`"
        );
        assert_eq!(
            replacement("()", 1..1, path, None).unwrap(),
            "`src/sea salt.rs`"
        );
        assert_eq!(
            replacement("x?", 0..1, path, None).unwrap(),
            "`src/sea salt.rs`"
        );
        assert_eq!(
            replacement("two words", 0..4, "src/token.rs", Some((6, 1))).unwrap(),
            "`src/token.rs:6` "
        );
        let mut draft = "x".repeat(65531);
        draft.push(' ');
        assert!(replacement(&draft, draft.len()..draft.len(), "é", None).is_ok());
        draft.push(' ');
        assert!(replacement(&draft, draft.len()..draft.len(), "é", None).is_err());
        assert!(replacement(&draft, 0..draft.len(), "é", None).is_ok());
        assert!(replacement("🪸", 1..2, "file", None).is_err());
    }

    #[test]
    fn insert_path_excludes_unsafe_or_misleading_names() {
        for path in [
            "",
            ".env",
            "src/.hidden",
            "../outside",
            "/abs",
            "secret.txt",
            "creds.pem",
            "trick\u{202e}txt",
            "fake\nline",
            "name`out",
            "abc @other",
            "name\\different",
            "foo\u{200b}bar",
        ] {
            assert!(!allowed(path), "{path:?}");
            assert!(replacement("", 0..0, path, None).is_err());
        }
        for path in [
            "src/token.rs",
            "@types/dom.ts",
            "lib/海.rs",
            "docs/a project.md",
        ] {
            assert!(allowed(path), "{path}");
        }
    }
}

#[cfg(test)]
mod file_drops {
    use super::*;
    use std::fs;

    #[test]
    fn file_drop_preserves_order_selection_and_prompt_byte_budget() {
        let dir = project::fixture();
        let root = dir.canonicalize().unwrap();
        let paths = [root.join("海 salt.rs"), root.join("a.md")];
        for p in &paths {
            fs::write(p, [0xff, 0xff]).unwrap();
        }
        let text = "🪸 @src next";
        let range = "🪸 ".len().."🪸 @src".len();
        let names = drop_names(&root, &paths, None).unwrap();
        assert_eq!(names, vec!["海 salt.rs", "a.md"]);
        assert_eq!(
            drop_text(text, range.clone(), &names).unwrap(),
            "`海 salt.rs` `a.md`"
        );
        assert_eq!(
            drop_text(text, range.end..range.end, &names).unwrap(),
            " `海 salt.rs` `a.md`"
        );
        assert_eq!(
            drop_text("x?y", 1..2, &names).unwrap(),
            " `海 salt.rs` `a.md` "
        );
        let full = "🪸".repeat(16384);
        assert!(drop_text(&full, 0..0, &names).is_err());
        assert!(drop_text(&full, 0..full.len(), &names).is_ok());
        assert!(drop_text(&full, 1..2, &names).is_err());
    }

    #[test]
    fn file_drop_declines_the_whole_batch_on_an_unsafe_entry() {
        let dir = project::fixture();
        let root = dir.canonicalize().unwrap();
        let good = root.join("a.rs");
        fs::write(&good, "test").unwrap();
        let other = project::fixture();
        let outside = other.canonicalize().unwrap().join("a.rs");
        fs::write(&outside, "outside").unwrap();
        let directory = root.join("folder");
        fs::create_dir(&directory).unwrap();
        // Joining onto a verbatim Windows path normalizes away the parent.
        let mut traversal = directory.as_os_str().to_owned();
        traversal.push(std::path::MAIN_SEPARATOR_STR);
        traversal.push("..");
        traversal.push(std::path::MAIN_SEPARATOR_STR);
        traversal.push("a.rs");
        let traversal = PathBuf::from(traversal);
        assert!(
            traversal
                .components()
                .any(|c| c == std::path::Component::ParentDir)
        );
        fs::create_dir(root.join("target")).unwrap();
        for name in [
            ".env",
            "secret.txt",
            "mislead\u{202e}.rs",
            "target/log",
            "folder/data",
            "name`s",
        ] {
            fs::write(root.join(name), "").unwrap();
        }
        for bad in [
            outside,
            directory.clone(),
            root.join("absent"),
            PathBuf::from("a.rs"),
            root.join("target/log"),
            traversal,
            root.join(".env"),
            root.join("secret.txt"),
            root.join("mislead\u{202e}.rs"),
            root.join("name`s"),
            root.join("folder/data"),
        ] {
            assert!(
                drop_names(&root, &[good.clone(), bad.clone()], Some(&directory)).is_err(),
                "{bad:?}"
            );
        }
        assert!(drop_names(&root, &[], None).is_err());
        assert!(drop_names(&root, &vec![good.clone(); 17], None).is_err());
        assert_eq!(
            drop_names(&root, &[good.clone(), good], None).unwrap(),
            vec!["a.rs"]
        );
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn file_drop_recovers_the_on_disk_spelling_of_an_accented_url() {
        use std::os::unix::fs::symlink;
        let dir = project::fixture();
        let parent = dir.canonicalize().unwrap();
        let folder = parent.join("café");
        fs::create_dir(&folder).unwrap();
        let base = folder.canonicalize().unwrap();
        let file = folder.join("résumé.rs");
        fs::write(&file, "").unwrap();
        let offered = parent.join("cafe\u{301}").join("re\u{301}sume\u{301}.rs");
        // A case-sensitive remote volume may also distinguish normalization.
        if !offered.exists() {
            assert!(drop_names(&base, &[offered], None).is_err());
            return;
        }
        let name = file.canonicalize().unwrap();
        let expected = name.file_name().unwrap().to_str().unwrap();
        assert_eq!(
            drop_names(&base, std::slice::from_ref(&offered), None).unwrap(),
            [expected]
        );
        assert_eq!(
            drop_names(&parent, &[offered], None).unwrap(),
            [project::relative_name(name.strip_prefix(&parent).unwrap())]
        );
        let alias = folder.join("lié.rs");
        symlink(&file, &alias).unwrap();
        assert!(drop_names(&base, &[folder.join("lie\u{301}.rs")], None).is_err());
        assert!(drop_names(&base, &[parent.join("cafe\u{301}-other/résumé.rs")], None).is_err());
    }

    #[test]
    #[cfg(windows)]
    fn file_drop_accepts_explorer_names_for_a_canonical_drive() {
        let base = Path::new(r"\\?\C:\work");
        assert_eq!(
            under_root(base, Path::new(r"C:\work\folder\a.rs")),
            Some(Path::new(r"folder\a.rs"))
        );
        for path in [
            r"D:\work\a.rs",
            r"C:\worker\a.rs",
            r"\\host\work\a.rs",
            r"C:work\a.rs",
        ] {
            assert!(under_root(base, Path::new(path)).is_none());
        }
    }

    #[test]
    #[cfg(windows)]
    fn file_drop_matches_only_the_same_network_project() {
        let base = Path::new(r"\\?\UNC\server\share\work");
        assert_eq!(
            under_root(base, Path::new(r"\\server\share\work\a.rs")),
            Some(Path::new("a.rs"))
        );
        for path in [
            r"\\other\share\work\a.rs",
            r"\\server\other\work\a.rs",
            r"\\server\share\worker\a.rs",
            r"Z:\work\a.rs",
        ] {
            assert!(under_root(base, Path::new(path)).is_none());
        }
    }

    #[test]
    #[cfg(unix)]
    fn file_drop_rejects_aliases_and_non_text_names() {
        use std::os::unix::{ffi::OsStringExt, fs::symlink};
        let dir = project::fixture();
        let root = dir.canonicalize().unwrap();
        let real = root.join("file");
        fs::write(&real, "source").unwrap();
        let link = root.join("alias");
        symlink(&real, &link).unwrap();
        let linked = root.join("linked");
        fs::hard_link(&real, &linked).unwrap();
        let invalid = root.join(std::ffi::OsString::from_vec(vec![0xff]));
        assert!(under_root(&root, &invalid).is_none());
        #[cfg(target_os = "linux")]
        fs::write(&invalid, "").unwrap();
        for file in [link, linked, invalid] {
            assert!(drop_names(&root, &[file], None).is_err());
        }
    }
}
