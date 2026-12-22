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

// Keep one bounded list per project. Snippets belong only to the open picker.
pub struct Results {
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
            query,
            lines,
            selected,
            partial: picker.partial,
        })
    }

    fn resume(&self, hits: &[Hit]) -> usize {
        let at = &self.lines[self.selected];
        hits.iter()
            .position(|h| h.at.path == at.path && h.at.line == at.line)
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
            .filter(|(_, b)| b.dirty())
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
    fn run(mut self, query: &str, cancelled: impl Fn() -> bool) -> (Vec<Hit>, bool) {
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
    pub(super) fn search_files(&mut self, cx: &mut Context<Self>) {
        let query = self.field.text();
        let picker = self.picker.as_mut().unwrap();
        if picker.query.as_ref() == Some(&query) {
            return;
        }
        picker.outdated = false;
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
        let lease = Arc::new(());
        let owner = Arc::downgrade(&lease);
        picker.loading = Some(lease);
        cx.spawn(async move |this, cx| {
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
                .spawn(async move { scan.run(&query, || worker.strong_count() == 0) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if owner.strong_count() == 0 {
                    return;
                }
                let Some(picker) = &mut app.picker else {
                    return;
                };
                if let Some(results) = &app.projects[app.index].results
                    && picker.query.as_ref() == Some(&results.query)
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
        self.find = Some(find::Surface::Document);
        self.find_box.set(&results.query, 6, 0, "", cx);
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
    fn matches_edited_buffers_before_disk_and_uses_native_line_numbers() {
        let root = fixture();
        let mut p = Project::open(&root).unwrap();
        fs::write(root.join("README.md"), "Café\nold").unwrap();
        fs::write(root.join("other"), "🍃\r\nNo\rCafe\u{301}\u{2028}CAFÉ café").unwrap();
        p.select("README.md").unwrap();
        p.edit("edited Café".into());
        let (rows, partial) = Scan::new(&p).run("café", || false);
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
        assert_eq!(Scan::new(&p).run("café", || false).0.len(), 2);
        assert!(Scan::new(&p).run("🍃", || true).0.is_empty());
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
        assert!(Scan::new(&p).run("needle", || false).0.is_empty());
        fs::write(root.join("long"), "needle\n".repeat(110)).unwrap();
        let (rows, partial) = Scan::new(&p).run("needle", || false);
        assert_eq!(rows.len(), 80);
        assert!(partial);
        assert_eq!(rows.last().unwrap().at.line, 80);
    }
}
