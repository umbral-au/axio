//! Insert a project-relative name as editable prompt text.

use super::*;
use std::ops::Range;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Destination {
    project: usize,
    chat: usize,
    revision: u64,
    selection: Range<usize>,
}

impl Axio {
    pub fn project_composer(&self) -> bool {
        self.index != 0
            && !self.local_composer()
            && !cfg!(all(feature = "voice-demo", not(feature = "voice-local")))
            && self.project().chat().agent.pending_review().is_none()
    }

    pub(super) fn path_destination(&self) -> Option<Destination> {
        Some(Destination {
            project: self.index,
            chat: self.project().selected,
            revision: self.editor.revision(),
            selection: self.editor.prompt_range()?,
        })
    }

    fn apply_path(&self, path: &str) -> Result<(), &'static str> {
        let changed = "The draft or insertion point changed. Choose the file again.";
        let picker = self.picker.as_ref().ok_or(changed)?;
        let target = picker.destination.as_ref().ok_or(changed)?;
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
        self.destination.is_some()
    }
}

impl Destination {
    pub(super) fn initial(&self, text: &str) -> String {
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

pub(super) fn allowed(path: &str) -> bool {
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
    let suffix = match position {
        Some((line, 1)) => format!(":{line}"),
        Some((line, column)) => format!(":{line}:{column}"),
        None => String::new(),
    };
    let value = format!("{before}`{path}{suffix}`{after}");
    if text.len() - range.len() + value.len() > 65536 {
        return Err("Shorten the prompt to fit the file path within 64 KiB.");
    }
    Ok(value)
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
