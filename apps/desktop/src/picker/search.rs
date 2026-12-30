pub mod replace;
use super::*;
use std::collections::BTreeMap;

const LIMIT: usize = 80;
const BUDGET: usize = 32 * 1024 * 1024;

#[cfg(axio_appkit)]
unsafe extern "C" {
    fn axio_matching_lines(
        text: *const u8,
        len: usize,
        query: *const u8,
        size: usize,
        offsets: *mut usize,
        capacity: usize,
        options: find::Options,
    ) -> usize;
}

#[derive(Clone)]
pub struct Hit {
    pub at: Arc<Location>,
    pub preview: String,
}

pub struct Location {
    root: PathBuf,
    pub path: String,
    pub line: usize,
    stamp: String,
}

#[cfg(test)]
impl Location {
    pub fn sample() -> Self {
        Self {
            root: "tide".into(),
            path: "wave.txt".into(),
            line: 1,
            stamp: String::new(),
        }
    }
}

// Keep one bounded list per project. Snippets belong only to the open picker.
pub struct Results {
    pub options: find::Options,
    pub query: String,
    lines: Vec<Arc<Location>>,
    selected: usize,
    partial: bool,
}

impl Results {
    fn picked(picker: &Picker, query: String, target: &Hit) -> Option<Self> {
        if !picker.current_search(&query) {
            return None;
        }
        let lines: Vec<_> = picker
            .entries
            .iter()
            .filter_map(|e| match &e.command {
                Command::OpenHit(hit) => Some(hit.at.clone()),
                _ => None,
            })
            .collect();
        // A click can arrive from a previous paint, including a previous
        // scan of the same query. Only accept a row from this exact scan.
        let selected = lines.iter().position(|at| Arc::ptr_eq(at, &target.at))?;
        Some(Self {
            options: picker.search_options,
            query,
            lines,
            selected,
            partial: picker.partial,
        })
    }

    fn resume(&self, hits: &[Hit]) -> usize {
        let at = &self.lines[self.selected];
        hits.iter()
            .position(|h| h.at.path == at.path && h.at.line >= at.line)
            // Saving can move a file out of the edited group. Continue in
            // the previous search order when its last hit has gone.
            .or_else(|| {
                self.lines[self.selected + 1..]
                    .iter()
                    .filter(|next| next.path != at.path)
                    .find_map(|next| hits.iter().position(|h| h.at.path == next.path))
            })
            .unwrap_or(0)
    }

    // Moving a file leaves its text and matching lines alone.
    pub fn rename(&mut self, from: &str, to: &str) {
        for line in self.lines.iter_mut().filter(|line| line.path == from) {
            *line = Arc::new(Location {
                root: line.root.clone(),
                path: to.into(),
                line: line.line,
                stamp: line.stamp.clone(),
            });
        }
    }

    pub fn path(&self) -> &str {
        &self.lines[self.selected].path
    }

    pub fn label(&self) -> String {
        format!(
            "{} of {}{}",
            self.selected + 1,
            self.lines.len(),
            if self.partial { "+" } else { "" }
        )
    }
}

struct Scan {
    root: PathBuf,
    edits: BTreeMap<String, Option<String>>,
    left: usize,
}

impl Scan {
    fn new(p: &Project) -> Self {
        let mut left = BUDGET;
        let edits = p
            .buffers
            .iter()
            .filter(|(_, b)| b.keep_edits())
            .map(|(name, b)| {
                let text = if b.text.len() <= left && b.text.len() <= 1024 * 1024 {
                    left -= b.text.len();
                    Some(b.text.clone())
                } else {
                    None
                };
                (name.clone(), text)
            })
            .collect();
        Self {
            root: p.root.clone(),
            edits,
            left,
        }
    }
    fn run(
        mut self,
        query: &str,
        options: find::Options,
        cancelled: impl Fn() -> bool,
    ) -> (Vec<Hit>, bool) {
        let mut hits = Vec::new();
        if query.is_empty() || cancelled() {
            return (hits, false);
        }
        let (paths, mut partial) = files(&self.root, &cancelled);
        let data = drafts::data_root();
        let names = self
            .edits
            .keys()
            .chain(paths.iter().filter(|name| !self.edits.contains_key(*name)));
        for name in names {
            if cancelled() {
                return (vec![], true);
            }
            if drafts::sensitive_path(name)
                || data
                    .as_ref()
                    .is_some_and(|dir| self.root.join(name).starts_with(dir))
            {
                continue;
            }
            let content;
            let text = match self.edits.get(name) {
                Some(Some(text)) => text,
                Some(None) => {
                    partial = true;
                    continue;
                }
                None => {
                    let Ok(file) = project::regular(&self.root, name) else {
                        partial = true;
                        continue;
                    };
                    let Ok(meta) = file.symlink_metadata() else {
                        partial = true;
                        continue;
                    };
                    if !crate::disk::single(&file, &meta) || meta.len() > 1024 * 1024 {
                        partial = true;
                        continue;
                    }
                    if meta.len() > self.left as u64 {
                        partial = true;
                        break;
                    }
                    self.left -= meta.len() as usize;
                    let Ok(text) = project::read_text(&file) else {
                        partial = true;
                        continue;
                    };
                    content = text;
                    &content
                }
            };
            let mut offsets = [0; LIMIT + 1];
            // The native matcher borrows both UTF-8 slices synchronously.
            #[cfg(not(axio_appkit))]
            let count = crate::portable::matching_lines(
                text,
                query,
                &mut offsets[..LIMIT + 1 - hits.len()],
                options,
            );
            #[cfg(axio_appkit)]
            let count = unsafe {
                axio_matching_lines(
                    text.as_ptr(),
                    text.len(),
                    query.as_ptr(),
                    query.len(),
                    offsets.as_mut_ptr(),
                    LIMIT + 1 - hits.len(),
                    options,
                )
            };
            if count == 0 {
                continue;
            }
            let stamp = drafts::fingerprint(text.as_bytes());
            let mut chars = text.char_indices().peekable();
            let (mut start, mut line, mut pos) = (0, 1, 0);
            for offset in &offsets[..count] {
                if hits.len() == LIMIT {
                    return (hits, true);
                }
                let mut cr = false;
                while pos < *offset
                    && let Some((i, c)) = chars.next()
                {
                    pos += c.len_utf16();
                    if newline(c) {
                        if !(c == '\n' && cr) {
                            line += 1;
                        }
                        start = i + c.len_utf8();
                    }
                    cr = c == '\r';
                }
                let at = chars.peek().map_or(text.len(), |(i, _)| *i);
                let first = text[start..at]
                    .char_indices()
                    .rev()
                    .nth(26)
                    .map_or(start, |(i, _)| start + i);
                let snippet: String = text[first..]
                    .chars()
                    .take_while(|c| !newline(*c))
                    .take(100)
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect();
                let preview = format!("{}{}", if first > start { "…" } else { "" }, snippet.trim());
                hits.push(Hit {
                    at: Arc::new(Location {
                        root: self.root.clone(),
                        path: name.clone(),
                        line,
                        stamp: stamp.clone(),
                    }),
                    preview,
                });
            }
        }
        (hits, partial)
    }
}

fn newline(c: char) -> bool {
    matches!(c, '\r' | '\n' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

impl Axio {
    pub fn toggle_find_filter(&mut self, case: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision_pending(window) {
            return;
        }
        let options = if let Some(picker) = &mut self.picker {
            if !picker.project_search {
                return;
            }
            // Invalidate this scan even though the query text hasn't changed.
            picker.query = None;
            &mut picker.search_options
        } else if self.find.surface == Some(find::Surface::Document) {
            &mut self.find.options
        } else {
            return;
        };
        if case {
            options.match_case = !options.match_case;
        } else {
            options.whole_word = !options.whole_word;
        }
        if self.picker.is_some() {
            self.update_picker(0, window, cx);
        } else {
            self.update_find(4);
        }
        cx.notify();
    }

    pub(super) fn search_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.field.text();
        let picker = self.picker.as_mut().unwrap();
        if picker.query.as_ref() == Some(&query) {
            return;
        }
        picker.outdated = false;
        picker.replace_error = None;
        picker.pending_open = None;
        picker.entries.clear();
        picker.matches.clear();
        picker.selected = 0;
        picker.total = 0;
        picker.partial = false;
        picker.scroll.scroll_to_item(0);
        picker.loading = None;
        picker.query = Some(query.clone());
        if !valid_query(&query) {
            return;
        }
        let options = picker.search_options;
        let lease = Arc::new(());
        let owner = Arc::downgrade(&lease);
        picker.loading = Some(lease);
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(180))
                .await;
            if owner.strong_count() == 0 {
                return;
            }
            let Ok(scan) = this.update(cx, |app, _| Scan::new(app.project())) else {
                return;
            };
            let worker = owner.clone();
            let (hits, partial) = cx
                .background_executor()
                .spawn(async move { scan.run(&query, options, || worker.strong_count() == 0) })
                .await;
            let _ = this.update_in(cx, |app, window, cx| {
                if owner.strong_count() == 0 {
                    return;
                }
                let Some(picker) = &mut app.picker else {
                    return;
                };
                if let Some(results) = &app.projects[app.index].results
                    && picker.query.as_ref() == Some(&results.query)
                    && options == results.options
                {
                    picker.selected = results.resume(&hits);
                    picker.scroll.scroll_to_item(picker.selected);
                }
                picker.entries = hits
                    .into_iter()
                    .map(|hit| {
                        Entry::new(
                            format!("{}:{} · {}", hit.at.path, hit.at.line, hit.preview),
                            "",
                            Command::OpenHit(hit),
                        )
                    })
                    .collect();
                picker.total = picker.entries.len();
                picker.matches = (0..picker.total).collect();
                picker.partial = partial;
                picker.loading = None;
                app.finish_pending_open(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn remember_hit(&mut self, hit: &Hit) -> bool {
        let Some(picker) = &self.picker else {
            return false;
        };
        if hit.at.root != self.project().root {
            return false;
        }
        let Some(results) = Results::picked(picker, self.field.text(), hit) else {
            return false;
        };
        self.project_mut().results = Some(results);
        true
    }

    pub fn open_result(&mut self, step: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(results) = &self.project().results else {
            self.open_picker(Command::ProjectSearch, window, cx);
            return;
        };
        let i = (results.selected as i32 + step).rem_euclid(results.lines.len() as i32) as usize;
        let at = results.lines[i].clone();
        if self
            .project_mut()
            .select_checked(&at.path, Some(&at.stamp))
            .is_err()
        {
            self.open_picker(Command::ProjectSearch, window, cx);
            if let Some(picker) = &mut self.picker {
                picker.outdated = true;
            }
            return;
        }
        self.work_mut().expanded = false;
        self.project_mut().dock = Some(Dock::Editor);
        self.project_mut().review = false;
        self.display(window, cx);
        if !self.document.jump(at.line) {
            self.tell("Could not locate the matching line.");
            return;
        }
        let results = self.projects[self.index].results.as_mut().unwrap();
        results.selected = i;
        // A project result must land on the exact substring the scan found.
        self.find.options = results.options;
        self.find.surface = Some(find::Surface::Document);
        self.find.field.set(&results.query, (6, "Find"), 0, "", cx);
        self.update_find(1);
    }
}

pub(super) fn valid_query(q: &str) -> bool {
    !q.trim().is_empty() && q.len() <= 1024 && !q.contains(newline)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::fixture;
    use std::fs;

    #[test]
    fn search_indexes_the_version_that_undo_keeps_open_for_redo() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        let name = "README.md";
        p.select(name).unwrap();
        fs::write(root.join(name), "read latest").unwrap();
        p.buffers.get_mut(name).unwrap().keep_history = true;
        p.check_disk();
        assert!(!p.current().unwrap().dirty());
        let (rows, _) = Scan::new(&p).run("read", Default::default(), || false);
        assert_eq!(rows.len(), 1);
        let hit = &rows[0];
        p.select_checked(&hit.at.path, Some(&hit.at.stamp)).unwrap();
        assert_eq!(hit.preview, "read me");
        assert!(
            Scan::new(&p)
                .run("latest", Default::default(), || false)
                .0
                .is_empty()
        );
    }

    #[test]
    fn resume_after_fixing_a_hit_stays_in_its_file_then_moves_to_the_next_file() {
        let root = fixture();
        let p = Project::open(&root).unwrap();
        let write = |s| fs::write(root.join("b.txt"), s).unwrap();
        let hits = || Scan::new(&p).run("needle", Default::default(), || false).0;
        fs::write(root.join("a.txt"), "needle").unwrap();
        fs::write(root.join("c.txt"), "needle").unwrap();
        write("needle\nneedle\nneedle");
        let saved = Results {
            options: Default::default(),
            query: "needle".into(),
            lines: hits().into_iter().map(|h| h.at).collect(),
            selected: 2,
            partial: false,
        };
        write("needle\nfixed\nneedle");
        let now = hits();
        assert_eq!(now[saved.resume(&now)].at.line, 3);
        write("needle\nfixed\nfixed");
        let now = hits();
        assert_eq!(now[saved.resume(&now)].at.path, "c.txt");
        fs::remove_file(root.join("b.txt")).unwrap();
        let now = hits();
        assert_eq!(now[saved.resume(&now)].at.path, "c.txt");
        fs::remove_file(root.join("c.txt")).unwrap();
        assert_eq!(saved.resume(&hits()), 0);
    }

    #[test]
    fn precise_find_filters_unsaved_lines_and_disk_with_the_same_rules() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        let repeated = "a".repeat(8192);
        let line = format!("{repeated}x a.a.a\r\nCafé\u{2028}Café2\r\ncafe\u{301}.café\n");
        fs::write(root.join("water"), &line).unwrap();
        p.select("README.md").unwrap();
        p.edit("CAFÉ\ncafé_\n☀️café".into());
        let options = find::Options {
            match_case: true,
            whole_word: true,
        };
        let rows = |q: &str| Scan::new(&p).run(q, options, || false).0;
        let hits = rows("café");
        assert_eq!(hits.len(), 2);
        assert_eq!((&*hits[0].at.path, hits[0].at.line), ("README.md", 3));
        assert_eq!((&*hits[1].at.path, hits[1].at.line), ("water", 4));
        assert!(rows(&repeated[..1024]).is_empty());
        assert_eq!(rows("a.a").len(), 1);
    }

    #[test]
    fn matches_edited_buffers_before_disk_and_uses_native_line_numbers() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        fs::write(root.join("README.md"), "Café\nold").unwrap();
        fs::write(root.join("other"), "🍃\r\nNo\rCafe\u{301}\u{2028}CAFÉ café").unwrap();
        p.select("README.md").unwrap();
        p.edit("edited Café".into());
        let (rows, partial) = Scan::new(&p).run("café", Default::default(), || false);
        assert!(!partial);
        assert_eq!(rows.len(), 3);
        assert_eq!((&*rows[0].at.path, rows[0].at.line), ("README.md", 1));
        assert!(rows[0].preview.contains("edited"));
        assert_eq!((rows[1].at.line, rows[2].at.line), (3, 4));
        assert_eq!(rows[1].at.root, p.root);
        assert_eq!(
            rows[1].at.stamp,
            drafts::fingerprint("🍃\r\nNo\rCafe\u{301}\u{2028}CAFÉ café".as_bytes())
        );
        assert_ne!(rows[1].at.stamp, drafts::fingerprint(b"changed"));
        p.edit("unsaved".into());
        assert_eq!(
            Scan::new(&p)
                .run("café", Default::default(), || false)
                .0
                .len(),
            2
        );
        assert!(
            Scan::new(&p)
                .run("🍃", Default::default(), || true)
                .0
                .is_empty()
        );
    }

    #[test]
    fn a_result_rechecks_dirty_and_disk_text_before_changing_tabs() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        let path = "README.md";
        let stamp = drafts::fingerprint(b"read me");
        p.select(path).unwrap();
        p.select("src/clock.rs").unwrap();
        fs::write(root.join(path), "updated").unwrap();
        assert!(p.select_checked(path, Some(&stamp)).is_err());
        assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
        assert_eq!(p.buffers[path].text, "read me");
        p.select(path).unwrap();
        p.edit("a local edit".into());
        p.select("src/clock.rs").unwrap();
        fs::write(root.join(path), "read me").unwrap();
        assert!(p.select_checked(path, Some(&stamp)).is_err());
        assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
        let edit = drafts::fingerprint(b"a local edit");
        p.select_checked(path, Some(&edit)).unwrap();
        let b = p.current().unwrap();
        assert_eq!(b.text, "a local edit");
        assert!(b.dirty() && b.conflict.is_some());
    }

    #[test]
    fn never_follows_links_or_searches_binary_sensitive_or_hidden_files() {
        let root = fixture();
        let other = fixture();
        let p = Project::open(&root).unwrap();
        for name in [".hidden", "credentials.txt", "sample.pem", "id_ed25519"] {
            fs::write(root.join(name), "needle").unwrap();
        }
        fs::write(root.join("binary"), "needle\0").unwrap();
        fs::write(other.join("text"), "needle").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(other.join("text"), root.join("link")).unwrap();
        fs::hard_link(other.join("text"), root.join("hard-link")).unwrap();
        fs::create_dir(root.join("target")).unwrap();
        fs::write(root.join("target/ignored"), "needle").unwrap();
        assert!(
            Scan::new(&p)
                .run("needle", Default::default(), || false)
                .0
                .is_empty()
        );
        fs::write(root.join("long"), "needle\n".repeat(110)).unwrap();
        let (rows, partial) = Scan::new(&p).run("needle", Default::default(), || false);
        assert_eq!(rows.len(), 80);
        assert!(partial);
        assert_eq!(rows.last().unwrap().at.line, 80);
    }
}
