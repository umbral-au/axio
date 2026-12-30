// The rows are from Axio's own unified diff. A hunk header resets both
// counters. A line of content always carries its own leading marker.
pub struct Row<'a> {
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub text: &'a str,
}

pub fn numbered(patch: &str) -> impl Iterator<Item = Row<'_>> {
    resumed(patch, Numbers::default())
}

pub(super) fn resumed(patch: &str, mut numbers: Numbers) -> impl Iterator<Item = Row<'_>> {
    patch.lines().map(move |text| numbers.row(text))
}

// The next line number on each side, or zero before the first hunk.
#[derive(Clone, Copy, Default)]
pub(super) struct Numbers {
    old: usize,
    new: usize,
}

impl Numbers {
    pub(super) fn row<'a>(&mut self, text: &'a str) -> Row<'a> {
        let take = |counter: &mut usize| {
            let value = *counter;
            *counter += 1;
            (value != 0).then_some(value)
        };
        let (old, new) = match text.as_bytes().first() {
            Some(b'@') => {
                let start = |part: &str| part.get(1..)?.split_once(',')?.0.parse::<usize>().ok();
                let mut fields = text.split_ascii_whitespace().skip(1);
                self.old = fields.next().and_then(start).unwrap_or(0);
                self.new = fields.next().and_then(start).unwrap_or(0);
                (None, None)
            }
            Some(b'+') => (None, take(&mut self.new)),
            Some(b'-') => (take(&mut self.old), None),
            Some(b' ') => (take(&mut self.old), take(&mut self.new)),
            _ => (None, None),
        };
        Row { old, new, text }
    }
}

#[derive(Clone)]
pub struct Location {
    pub path: String,
    pub stamp: String,
    pub line: usize,
}

impl super::Change {
    pub fn location(&self, line: usize) -> Option<Location> {
        Some(Location {
            path: self.path.clone(),
            stamp: self.stamp.clone()?,
            line,
        })
    }
}

impl crate::Project {
    pub fn open_change(&mut self, at: &Location) -> std::io::Result<usize> {
        use crate::project;
        if self
            .buffers
            .get(&at.path)
            .is_some_and(project::Buffer::dirty)
        {
            return Err(std::io::Error::other(
                "This file has unsaved edits. Open the working copy to review them.",
            ));
        }
        let text = project::read_text(&project::regular(&self.root, &at.path)?)?;
        if crate::drafts::fingerprint(text.as_bytes()) != at.stamp {
            return Err(std::io::Error::other(
                "The working copy differs from this patch. Refresh Changes or open the working copy.",
            ));
        }
        // Git counts LF. Both editor backends also count bare CR and
        // Unicode line separators, with a CRLF pair counted once.
        let (mut git, mut editor) = (1, 1);
        let mut chars = text.chars().peekable();
        while git < at.line {
            let Some(c) = chars.next() else {
                return Err(std::io::Error::other("This line is no longer available."));
            };
            match c {
                '\n' => {
                    git += 1;
                    editor += 1;
                }
                '\r' if chars.peek() != Some(&'\n') => editor += 1,
                '\u{85}' | '\u{2028}' | '\u{2029}' => editor += 1,
                _ => {}
            }
        }
        // Install exactly the bytes checked above. A second read could
        // land on a replacement file between verification and display.
        self.install_text(&at.path, text);
        self.activate_file(&at.path);
        self.dock = Some(project::Dock::Editor);
        self.review = false;
        self.work.expanded = false;
        Ok(editor)
    }
}

pub const PREVIEW_LINES: usize = 400;
pub const PREVIEW_WIDTH: usize = 1000;

#[derive(Clone, PartialEq, Eq)]
pub struct PatchTarget {
    owner: usize,
    chat: usize,
    scope: super::Scope,
    reference: Option<std::sync::Arc<super::Reference>>,
    path: String,
    digest: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct CommentTarget {
    owner: usize,
    chat: usize,
    scope: super::Scope,
    reference: Option<std::sync::Arc<super::Reference>>,
    path: String,
    row: usize,
    line: usize,
    added: bool,
    text: String,
}

#[cfg(test)]
impl PatchTarget {
    pub fn sample() -> Self {
        Self {
            owner: 1,
            chat: 0,
            scope: super::Scope::All,
            reference: None,
            path: "wave.txt".into(),
            digest: String::new(),
        }
    }
}

#[cfg(test)]
impl CommentTarget {
    pub fn sample() -> Self {
        Self {
            owner: 1,
            chat: 0,
            scope: super::Scope::All,
            reference: None,
            path: "wave.txt".into(),
            row: 0,
            line: 1,
            added: true,
            text: String::new(),
        }
    }
}

impl CommentTarget {
    pub fn label(&self) -> String {
        let side = if self.added { "added" } else { "removed" };
        format!("Comment on {side} line {} of {}", self.line, self.path)
    }
}

fn scope_label(scope: super::Scope, reference: Option<&super::Reference>) -> String {
    match reference {
        Some(super::Reference::Commit(c)) => return format!("Commit {}", &c.id[..10]),
        Some(super::Reference::Branch(_)) => return "Branch".into(),
        None => {}
    }
    match scope {
        super::Scope::All => "Uncommitted",
        super::Scope::Tracked => "Tracked",
        super::Scope::Staged => "Staged",
        super::Scope::Unstaged => "Unstaged",
        super::Scope::Untracked => "Untracked",
    }
    .into()
}

impl crate::Project {
    fn expanded_patch(&self) -> Option<&super::Change> {
        self.open_patch().filter(|_| !self.stale)
    }

    // An outdated patch can still be read. Nothing can be done with it.
    pub(super) fn open_patch(&self) -> Option<&super::Change> {
        if self.dock != Some(crate::project::Dock::Changes) || self.comparing {
            return None;
        }
        self.snapshot
            .as_ref()?
            .as_ref()
            .ok()?
            .files
            .get(self.patch?)
    }

    pub fn patch_target(&self, owner: usize) -> Option<PatchTarget> {
        let file = self.expanded_patch()?;
        if !file.patch.starts_with("@@ ")
            || file.patch.len() > 65536
            || file
                .patch
                .lines()
                .enumerate()
                .any(|(n, l)| n >= PREVIEW_LINES || l.len() > PREVIEW_WIDTH)
        {
            return None;
        }
        Some(PatchTarget {
            owner,
            chat: self.selected,
            scope: self.change_scope,
            reference: self.reference.clone(),
            path: file.path.clone(),
            digest: crate::drafts::fingerprint(file.patch.as_bytes()),
        })
    }

    pub fn patch_context(
        &self,
        owner: usize,
        target: &PatchTarget,
    ) -> Result<String, &'static str> {
        let changed = "The chat or patch changed. Check the comparison again.";
        if self.patch_target(owner).as_ref() != Some(target) {
            return Err(changed);
        }
        let file = self.expanded_patch().ok_or(changed)?;
        let label = scope_label(self.change_scope, self.reference.as_deref());
        crate::work::context_block(
            &file.path,
            &file.patch,
            &format!(" · {label} patch (snapshot)"),
            "diff",
            self.chat().note.len(),
        )
    }

    // Rendering asks this for every visible row, so it never reads the
    // rest of the patch. A line shortened on screen is not offered.
    pub fn comment_target(&self, owner: usize, row: usize, diff: &Row) -> Option<CommentTarget> {
        let file = self.expanded_patch()?;
        if row / PREVIEW_LINES != self.patch_page() || diff.text.len() > PREVIEW_WIDTH {
            return None;
        }
        let (line, added) = match (diff.old, diff.new) {
            (None, Some(line)) => (line, true),
            (Some(line), None) => (line, false),
            _ => return None,
        };
        Some(CommentTarget {
            owner,
            chat: self.selected,
            scope: self.change_scope,
            reference: self.reference.clone(),
            path: file.path.clone(),
            row,
            line,
            added,
            text: diff.text.get(1..)?.to_owned(),
        })
    }

    pub fn comment_context(
        &self,
        owner: usize,
        target: &CommentTarget,
    ) -> Result<String, &'static str> {
        let current = self
            .expanded_patch()
            .and_then(|file| numbered(&file.patch).nth(target.row))
            .and_then(|diff| self.comment_target(owner, target.row, &diff));
        if current.as_ref() != Some(target) {
            return Err("The chat or line changed. Check the comparison again.");
        }
        let side = if target.added {
            "added, new"
        } else {
            "removed, old"
        };
        // The side is named above the quote. A leading marker would alter
        // the text and could hide a credential prefix from screening.
        crate::work::context_block(
            &target.path,
            &target.text,
            &format!(
                " · {} · {side} line {} (snapshot)",
                scope_label(target.scope, target.reference.as_deref()),
                target.line
            ),
            "",
            self.chat().note.len(),
        )
    }
}
