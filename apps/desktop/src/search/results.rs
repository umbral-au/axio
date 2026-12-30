//! The matches a person went to, kept for each project.
use super::*;

// Keep one bounded list per project. Snippets belong only to the open picker.
pub struct Results {
    pub options: find::Options,
    pub query: String,
    pub(super) lines: Vec<Arc<Location>>,
    pub(super) selected: usize,
    partial: bool,
}

impl Results {
    pub(super) fn picked(picker: &Picker, query: String, target: &Hit) -> Option<Self> {
        if !picker.current_search(&query) {
            return None;
        }
        let lines: Vec<_> = picker
            .entries
            .iter()
            .filter_map(|e| match &e.command {
                crate::Command::ProjectSearch(Command::Hit(hit)) => Some(hit.at.clone()),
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

    pub(super) fn resume(&self, hits: &[Hit]) -> usize {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::fixture;
    use std::fs;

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
}
