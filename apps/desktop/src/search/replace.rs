// Project replacement is scoped to listed lines. The disk version and the
// editing version can differ. Both must still agree with the preview.
use super::*;
use crate::Command;
use picker::Picker;
mod apply;
mod controls;
mod view;
pub use controls::{Action, Panel};
use std::ops::Range;

const STALE: &str = "File or draft changed. Search again before replacing.";
const LARGE: &str = "Select fewer files or narrow the search.";
const MATCH_LIMIT: usize = 4096;
const MAX_FILES: usize = 32;
const FILE_LIMIT: usize = 1024 * 1024;
const TOTAL_LIMIT: usize = 4 * FILE_LIMIT;
type Result<T> = std::result::Result<T, &'static str>;

#[cfg(axio_appkit)]
fn ranges(text: &str, query: &str, options: find::Options) -> Vec<Range<usize>> {
    unsafe extern "C" {
        fn axio_line_matches(
            text: *const u8,
            length: usize,
            query: *const u8,
            size: usize,
            pairs: *mut usize,
            capacity: usize,
            options: find::Options,
        ) -> usize;
    }
    let mut pairs = vec![[0usize; 2]; text.len().min(MATCH_LIMIT) + 1];
    // SAFETY: the slices live through the call. Each contiguous array holds
    // the start and end offsets of one hit, and capacity is in pairs.
    let count = unsafe {
        axio_line_matches(
            text.as_ptr(),
            text.len(),
            query.as_ptr(),
            query.len(),
            pairs.as_mut_ptr().cast(),
            pairs.len(),
            options,
        )
    };
    pairs[..count]
        .iter()
        .map(|&[start, end]| start..end)
        .collect()
}

#[cfg(not(axio_appkit))]
use crate::portable::filtered_matches as ranges;

struct Input {
    name: String,
    stamp: String,
    lines: Vec<usize>,
    buffer: Option<(String, String)>,
}

pub struct Request {
    root: PathBuf,
    query: String,
    options: find::Options,
    inputs: Vec<Input>,
    skipped: Vec<String>,
}

fn disk(root: &Path, name: &str) -> Result<String> {
    if drafts::sensitive_path(name)
        || drafts::data_root().is_some_and(|dir| root.join(name).starts_with(dir))
    {
        return Err(STALE);
    }
    let path = project::regular(root, name).map_err(|_| STALE)?;
    if path
        .symlink_metadata()
        .map_err(|_| STALE)?
        .permissions()
        .readonly()
    {
        return Err("A result is read-only. Narrow the search before replacing.");
    }
    project::read_text(&path).map_err(|_| STALE)
}

impl Request {
    fn new<'a>(
        p: &Project,
        query: &str,
        options: find::Options,
        hits: impl Iterator<Item = &'a Arc<Location>>,
    ) -> Result<Self> {
        let mut inputs: Vec<Input> = Vec::new();
        let mut skipped = Vec::new();
        let mut budget = TOTAL_LIMIT;
        for at in hits {
            if at.root != p.root {
                return Err(STALE);
            }
            if inputs.last().is_none_or(|i| i.name != at.path) {
                if skipped.last() == Some(&at.path) {
                    continue;
                }
                let buffer = if let Some(b) = p.buffers.get(&at.path).filter(|b| b.keep_edits()) {
                    if b.conflict.is_some() || b.recovered_base.is_some() || b.text.len() > budget {
                        skipped.push(at.path.clone());
                        continue;
                    }
                    budget -= b.text.len();
                    Some((b.text.clone(), drafts::fingerprint(b.original.as_bytes())))
                } else {
                    None
                };
                inputs.push(Input {
                    name: at.path.clone(),
                    stamp: at.stamp.clone(),
                    lines: vec![],
                    buffer,
                });
            }
            inputs.last_mut().unwrap().lines.push(at.line);
        }
        if inputs.is_empty() && !skipped.is_empty() {
            return Err("Resolve file conflicts or narrow the search first.");
        }
        if inputs.is_empty() || !valid_query(query) {
            return Err("Find text before replacing.");
        }
        Ok(Self {
            root: p.root.clone(),
            query: query.into(),
            options,
            inputs,
            skipped,
        })
    }

    fn read(self, cancelled: impl Fn() -> bool) -> Result<Preview> {
        let mut files = Vec::new();
        let mut skipped = self.skipped;
        let mut left = TOTAL_LIMIT;
        let mut count = MATCH_LIMIT;
        for input in self.inputs {
            if cancelled() {
                return Err(STALE);
            }
            let Ok(disk) = disk(&self.root, &input.name) else {
                skipped.push(input.name);
                continue;
            };
            let target = project::Target::read(&self.root, &input.name).map_err(|_| STALE)?;
            let base = drafts::fingerprint(disk.as_bytes());
            let text = match input.buffer {
                Some((text, stamp)) if stamp == base => text,
                Some(_) => {
                    skipped.push(input.name);
                    continue;
                }
                None => disk,
            };
            if drafts::fingerprint(text.as_bytes()) != input.stamp {
                return Err(STALE);
            }
            if text.len() > left {
                skipped.push(input.name);
                continue;
            }
            left -= text.len();
            let mut rows = Vec::new();
            let mut lines = project::position::lines(&text).enumerate();
            for number in input.lines {
                let (_, line) = lines.find(|(i, _)| *i + 1 == number).ok_or(STALE)?;
                let matches = ranges(&text[line.clone()], &self.query, self.options);
                if matches.is_empty() {
                    return Err(STALE);
                }
                count = count
                    .checked_sub(matches.len())
                    .ok_or("More than 4,096 matches. Narrow the search.")?;
                rows.push(Row {
                    number,
                    line,
                    matches,
                });
            }
            drop(lines);
            files.push(File {
                name: input.name,
                base,
                text,
                rows,
                target,
                included: files.len() < MAX_FILES,
            });
        }
        if files.is_empty() {
            return Err("No editable results. Check file permissions and conflicts.");
        }
        Ok(Preview {
            root: self.root,
            skipped,
            query: self.query,
            files,
        })
    }
}

struct Row {
    number: usize,
    line: Range<usize>,
    matches: Vec<Range<usize>>,
}

struct File {
    target: project::Target,
    name: String,
    base: String,
    text: String,
    rows: Vec<Row>,
    included: bool,
}

pub struct Preview {
    root: PathBuf,
    query: String,
    files: Vec<File>,
    skipped: Vec<String>,
}

struct Change {
    target: project::Target,
    name: String,
    base: String,
    before: String,
    after: String,
}

pub struct Batch {
    root: PathBuf,
    changes: Vec<Change>,
    count: usize,
}

#[cfg(test)]
impl Batch {
    pub fn sample() -> Self {
        Self {
            root: "tide".into(),
            changes: vec![],
            count: 0,
        }
    }
}

impl Preview {
    fn batch(&self, value: &str) -> Result<Batch> {
        if value.len() > 1024 || value.contains(newline) || value.contains('\0') {
            return Err("Use one line of replacement text up to 1 KiB.");
        }
        let mut batch = Batch {
            root: self.root.clone(),
            changes: vec![],
            count: 0,
        };
        let mut budget = TOTAL_LIMIT;
        for f in self.files.iter().filter(|f| f.included) {
            let mut at = 0;
            let mut after = String::new();
            for row in &f.rows {
                for hit in &row.matches {
                    let start = row.line.start + hit.start;
                    let end = row.line.start + hit.end;
                    if &f.text[start..end] == value {
                        continue;
                    }
                    if after.len() + (start - at) + value.len() > FILE_LIMIT {
                        return Err("Replacement exceeds 1 MiB in a file.");
                    }
                    after.push_str(&f.text[at..start]);
                    after.push_str(value);
                    at = end;
                    batch.count += 1;
                }
            }
            if at == 0 {
                continue;
            }
            after.push_str(&f.text[at..]);
            if after.len() > FILE_LIMIT {
                return Err("Replacement exceeds 1 MiB in a file.");
            }
            budget = budget.checked_sub(after.len()).ok_or(LARGE)?;
            if batch.changes.len() >= MAX_FILES {
                return Err("Select at most 32 files per edit.");
            }
            batch.changes.push(Change {
                target: f.target.clone(),
                name: f.name.clone(),
                base: f.base.clone(),
                before: f.text.clone(),
                after,
            });
        }
        if batch.changes.is_empty() {
            return Err("No changes selected.");
        }
        Ok(batch)
    }
}

impl Batch {
    fn check(&self, p: &Project) -> Result<()> {
        if self.root != p.root {
            return Err(STALE);
        }
        for c in &self.changes {
            let source = disk(&self.root, &c.name)?;
            if p.target(&c.name).as_ref().ok() != Some(&c.target)
                || drafts::fingerprint(source.as_bytes()) != c.base
            {
                return Err(STALE);
            }
            match p.buffers.get(&c.name).filter(|b| b.keep_edits()) {
                Some(b)
                    if b.text == c.before
                        && b.original == source
                        && b.conflict.is_none()
                        && b.recovered_base.is_none() => {}
                None if source == c.before => {}
                _ => return Err(STALE),
            }
        }
        if p.drafts.is_some() && !self.fits_recovery(p) {
            return Err("Save other edits first to keep draft recovery within its limits.");
        }
        Ok(())
    }

    fn fits_recovery(&self, p: &Project) -> bool {
        let others = p
            .buffers
            .iter()
            .filter(|(name, b)| b.dirty() && !self.changes.iter().any(|c| c.name == **name))
            .map(|(_, b)| b.text.len());
        let edited = self
            .changes
            .iter()
            .filter(|c| drafts::fingerprint(c.after.as_bytes()) != c.base)
            .map(|c| c.after.len());
        let prompts = p
            .work
            .chats
            .iter()
            .flat_map(|c| {
                [
                    (!c.note.is_empty()).then_some(c.note.len()),
                    c.agent
                        .pending_prompt()
                        .filter(|s| *s != c.note)
                        .map(str::len),
                ]
            })
            .flatten();
        let (bytes, count) = others
            .chain(edited)
            .chain(prompts)
            .fold((0, 0), |(total, n), len| (total + len, n + 1));
        bytes <= drafts::MAX_BYTES && count <= drafts::MAX_COUNT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::fixture;
    use crate::search::Scan;
    use std::fs;

    fn scan(p: &Project, query: &str, opts: find::Options) -> Preview {
        let hits = Scan::new(p).run(query, opts, || false).0;
        Request::new(p, query, opts, hits.iter().map(|h| &h.at))
            .unwrap()
            .read(|| false)
            .unwrap()
    }

    #[test]
    fn project_replace_previews_each_hit_in_the_list_only_and_preserves_line_endings() {
        let dir = fixture();
        let path = dir.join("a.txt");
        let sample = "🪸 café cafe\u{301} CAFÉ café_x\r\ncafé\r".to_owned() + &"café\n".repeat(79);
        fs::write(&path, &sample).unwrap();
        let p = Project::open(&dir).unwrap();
        let preview = scan(
            &p,
            "café",
            find::Options {
                match_case: true,
                whole_word: true,
            },
        );
        let batch = preview.batch("港").unwrap();
        assert_eq!(batch.count, 81);
        assert_eq!(batch.changes.len(), 1);
        assert_eq!(
            batch.changes[0].after,
            "🪸 港 港 CAFÉ café_x\r\n港\r".to_owned() + &"港\n".repeat(78) + "café\n"
        );
        assert_eq!(fs::read_to_string(path).unwrap(), sample);
        assert!(p.buffers.is_empty());
    }

    #[test]
    fn project_replace_uses_dirty_buffers_excludes_whole_files_and_checks_every_target() {
        let dir = fixture();
        let mut p = Project::open(&dir).unwrap();
        p.select("README.md").unwrap();
        p.edit("port and port".into());
        fs::write(dir.join("b.txt"), "port").unwrap();
        let mut preview = scan(&p, "port", Default::default());
        let batch = preview.batch("dock").unwrap();
        assert!(batch.check(&p).is_ok());
        assert_eq!(batch.count, 3);
        p.edit("port had newer edits".into());
        assert!(batch.check(&p).is_err());
        p.edit("port and port".into());
        fs::write(dir.join("b.txt"), "newer").unwrap();
        assert!(batch.check(&p).is_err());
        assert_eq!(p.current().unwrap().text, "port and port");
        assert_eq!(p.tabs.len(), 1);
        preview
            .files
            .iter_mut()
            .find(|f| f.name == "b.txt")
            .unwrap()
            .included = false;
        let reduced = preview.batch("").unwrap();
        assert!(reduced.check(&p).is_ok());
        assert_eq!(reduced.changes[0].after, " and ");
        fs::write(dir.join("README.md"), "external edit").unwrap();
        assert!(reduced.check(&p).is_err());
    }

    #[test]
    fn project_replace_uses_the_search_version_for_clean_background_tabs() {
        let dir = fixture();
        let mut p = Project::open(&dir).unwrap();
        p.select("README.md").unwrap();
        p.select("src/clock.rs").unwrap();
        fs::write(dir.join("README.md"), "\u{feff}port\nport").unwrap();
        let batch = scan(&p, "port", Default::default()).batch("dock").unwrap();
        assert_eq!(batch.changes[0].before, "\u{feff}port\nport");
        assert_eq!(batch.changes[0].after, "\u{feff}dock\ndock");
        assert!(batch.check(&p).is_ok());
        p.buffers.get_mut("README.md").unwrap().text = "user edit".into();
        assert!(batch.check(&p).is_err());
    }

    #[test]
    fn project_replace_leaves_conflicted_files_out_of_a_large_batch() {
        let dir = fixture();
        let mut p = Project::open(&dir).unwrap();
        p.select("README.md").unwrap();
        p.edit("port".into());
        fs::write(dir.join("README.md"), "another edit").unwrap();
        p.check_disk();
        for n in 0..40 {
            fs::write(dir.join(format!("{n}.txt")), "port").unwrap();
        }
        let preview = scan(&p, "port", Default::default());
        let batch = preview.batch("dock").unwrap();
        assert_eq!(batch.count, 32);
        assert!(!batch.contains("README.md"));
        assert_eq!(preview.files.len(), 40);
        assert!(batch.check(&p).is_ok());
    }

    #[test]
    fn project_replace_rejects_an_identical_file_swapped_after_preview() {
        let dir = fixture();
        let p = Project::open(&dir).unwrap();
        let batch = scan(&p, "before", Default::default())
            .batch("after")
            .unwrap();
        let path = dir.join("src/clock.rs");
        fs::rename(&path, dir.join("moved.rs")).unwrap();
        fs::write(&path, "before").unwrap();
        assert!(batch.check(&p).is_err(), "the reviewed file was moved");
    }

    #[test]
    fn project_replace_protects_recovery_space_for_unrelated_unsaved_files() {
        let dir = fixture();
        let mut p = Project::open(&dir).unwrap();
        let batch = scan(&p, "before", Default::default())
            .batch("after")
            .unwrap();
        for i in 0..4 {
            let name = format!("other-{i}.txt");
            p.install_text(&name, String::new());
            p.buffers.get_mut(&name).unwrap().text = "x".repeat(FILE_LIMIT);
        }
        assert!(!batch.fits_recovery(&p));
        p.buffers.remove("other-3.txt");
        assert!(batch.fits_recovery(&p));
        p.chat_mut().note = "x".repeat(FILE_LIMIT);
        assert!(!batch.fits_recovery(&p));
    }

    #[test]
    fn project_replace_save_invalidates_only_the_affected_batch() {
        let dir = fixture();
        let mut p = Project::open(&dir).unwrap();
        let batch = scan(&p, "before", Default::default())
            .batch("after")
            .unwrap();
        p.select("src/clock.rs").unwrap();
        p.edit(batch.changes[0].after.clone());
        p.search.undo_replace = Some(Arc::new(batch));
        p.select("README.md").unwrap();
        p.edit("unrelated".into());
        p.save().unwrap();
        assert!(p.search.undo_replace.is_some());
        assert_eq!(p.save_all().unwrap(), 1);
        assert!(p.search.undo_replace.is_none());
    }

    #[test]
    fn project_replace_never_treats_the_match_limit_as_a_complete_line() {
        let dir = fixture();
        let path = dir.join("limit.txt");
        fs::write(&path, "x".repeat(MATCH_LIMIT)).unwrap();
        let p = Project::open(&dir).unwrap();
        let batch = scan(&p, "x", Default::default()).batch("xx").unwrap();
        assert_eq!(batch.count, MATCH_LIMIT);
        assert_eq!(batch.changes[0].after, "xx".repeat(MATCH_LIMIT));
        fs::write(path, "x".repeat(MATCH_LIMIT + 1)).unwrap();
        let hits = Scan::new(&p).run("x", Default::default(), || false).0;
        let request =
            Request::new(&p, "x", Default::default(), hits.iter().map(|h| &h.at)).unwrap();
        assert!(matches!(
            request.read(|| false),
            Err("More than 4,096 matches. Narrow the search.")
        ));
    }

    #[test]
    fn project_replace_rejects_link_swaps_stale_searches_and_oversized_results() {
        let dir = fixture();
        let p = Project::open(&dir).unwrap();
        let path = dir.join("a.txt");
        fs::write(&path, "x".repeat(1024)).unwrap();
        let preview = scan(&p, "x", Default::default());
        assert!(preview.batch("x").is_err());
        assert!(preview.batch("x\ny").is_err());
        assert!(preview.batch(&"猫".repeat(400)).is_err());
        let batch = preview.batch("z").unwrap();
        let hits = Scan::new(&p).run("x", Default::default(), || false).0;
        fs::hard_link(&path, dir.join("extra")).unwrap();
        assert!(batch.check(&p).is_err());
        fs::remove_file(dir.join("extra")).unwrap();
        fs::write(&path, "x").unwrap();
        assert!(
            Request::new(&p, "x", Default::default(), hits.iter().map(|h| &h.at))
                .unwrap()
                .read(|| false)
                .is_err()
        );
    }
}
