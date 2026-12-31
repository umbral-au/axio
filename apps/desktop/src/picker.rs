//! The frame around the list that is open. Closing or replacing it makes late
//! results ineligible.
use super::*;
use std::sync::Arc;
mod commands;
mod early;
pub mod list;
mod outline;
mod shortcuts;
pub use commands::Commands;
use early::Early;
pub(crate) use early::{Lifts, asked_for};
pub use list::{Back, List, Look, Place};
pub use outline::folded;
use shortcuts::Shortcuts;

pub(crate) const ROW_LIMIT: usize = 80;

pub struct Entry {
    pub label: String,
    pub hint: String,
    pub command: Command,
    pub searchable: String,
}

impl Entry {
    pub(crate) fn new(label: String, hint: &str, command: Command) -> Self {
        Self {
            searchable: label.to_lowercase(),
            label,
            hint: hint.into(),
            command,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Pending {
    Choice,
    Replace,
}

/// The rows of a list, whatever it lists.
#[derive(Default)]
pub struct Rows {
    pub entries: Vec<Entry>,
    pub matches: Vec<usize>,
    pub selected: usize,
    moved: bool,
    /// How many rows stood here before these, in a list that renews them all.
    past: usize,
    pub total: usize,
    pub partial: bool,
    pub scroll: gpui::ScrollHandle,
    pub loading: Option<Arc<()>>,
    pub pending_open: Option<(u64, Pending)>,
    pub query: Option<String>,
}

pub struct Picker {
    pub rows: Rows,
    list: Box<dyn List>,
    pub row: Option<(String, bool)>,
    restore: Option<gpui::FocusHandle>,
    early: Early,
}

impl std::ops::Deref for Picker {
    type Target = Rows;
    fn deref(&self) -> &Rows {
        &self.rows
    }
}
impl std::ops::DerefMut for Picker {
    fn deref_mut(&mut self) -> &mut Rows {
        &mut self.rows
    }
}

impl Picker {
    /// Where the keyboard goes when it closes.
    pub fn restore(&self) -> Option<&gpui::FocusHandle> {
        self.restore.as_ref()
    }

    /// Whether closing it would lose something the user types.
    pub fn holds(&self, text: &str) -> bool {
        self.written().is_some() || !text.is_empty()
    }

    /// The field, if its text is something a person writes.
    fn written(&self) -> Option<(i32, &'static str)> {
        let list = self.list();
        list.writes().then(|| list.field())
    }
}

impl Picker {
    pub(crate) fn search(&mut self, query: &str) {
        let query = query.trim().to_lowercase();
        if self.query.as_ref() == Some(&query) {
            return;
        }
        let commands = self.shown::<Commands>().is_some();
        let mut hits: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let score = if commands {
                    Commands::rank(e, &query)
                } else {
                    rank(&e.searchable, &query)
                };
                Some((score?, i))
            })
            .collect();
        hits.sort_unstable();
        let select = !commands
            || query.is_empty()
            || Commands::select_first(&mut hits, &self.entries, &query);
        let total = hits.len();
        let matches = hits.into_iter().take(ROW_LIMIT).map(|(_, i)| i).collect();
        self.show(query, matches, total);
        if !select {
            // One past the last row has no command. Down wraps to the first.
            self.selected = self.matches.len();
        }
    }

    pub(crate) fn step(&mut self, forward: bool) {
        let n = self.matches.len().max(1);
        let next = match forward {
            true if self.selected >= n => 0,
            true => self.selected + 1,
            false => self.selected + n - 1,
        };
        self.highlight(next % n);
    }

    fn highlight(&mut self, row: usize) {
        self.pending_open = None;
        self.moved = !self.matches.is_empty();
        self.selected = row;
        self.scroll.scroll_to_item(row);
    }

    #[cfg(axio_appkit)]
    fn announce_selection(&self) {
        if let Some(index) = self.matches.get(self.selected) {
            let entry = &self.entries[*index];
            if matches!(
                entry.command,
                Command::Files(files::Command::JumpToSymbol(_))
            ) {
                transcript::announce(&format!("{}, {}", entry.label, entry.hint));
            } else {
                transcript::announce(&entry.label);
            }
        }
    }

    pub(crate) fn choice(&self) -> Option<Command> {
        self.list().choice(self)
    }
}

pub(crate) fn rank(path: &str, query: &str) -> Option<u8> {
    let file = path.rsplit('/').next()?;
    if query.is_empty() || file == query || path == query {
        Some(0)
    } else if file.starts_with(query) {
        Some(1)
    } else if file.contains(query) {
        Some(2)
    } else if path.contains(query) {
        Some(3)
    } else {
        let mut chars = path.chars();
        query.chars().all(|c| chars.any(|p| p == c)).then_some(4)
    }
}

impl Axio {
    pub fn open_picker(&mut self, kind: Command, window: &mut Window, cx: &mut Context<Self>) {
        let Some(back) = self.leave_list(window, cx) else {
            return;
        };
        if matches!(kind, Command::Shortcuts) {
            return self.show_rows(
                Shortcuts,
                Shortcuts::rows(!self.send_key.new_line),
                "",
                back,
                window,
                cx,
            );
        }
        let rows = self.command_rows(&back, window, cx);
        self.show_rows(Commands, rows, "", back, window, cx);
    }

    pub fn update_picker(&mut self, step: i32, window: &mut Window, cx: &mut Context<Self>) {
        let fill = self.picker.as_ref().and_then(|p| p.list().fill());
        if let Some(fill) = fill {
            fill(self, window, cx);
        }
        if let Some(picker) = &mut self.picker {
            if picker
                .pending_open
                .is_some_and(|(r, _)| r != self.field.revision())
            {
                picker.pending_open = None;
            }
            if fill.is_none() {
                picker.search(&self.field.text());
            }
            if step != 0 {
                picker.step(step > 0);
                #[cfg(axio_appkit)]
                picker.announce_selection();
            }
        }
    }

    pub fn page_picker(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.update_picker(0, window, cx);
        let Some(picker) = &mut self.picker else {
            return;
        };
        let page = picker
            .scroll
            .bottom_item()
            .saturating_sub(picker.scroll.top_item())
            .max(1);
        let row = if down {
            (picker.selected + page).min(picker.matches.len().saturating_sub(1))
        } else {
            picker.selected.saturating_sub(page)
        };
        picker.highlight(row);
        #[cfg(axio_appkit)]
        picker.announce_selection();
        cx.notify();
    }

    pub fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // First, so that the row it looks at is the one that runs.
        self.update_picker(0, window, cx);
        let text = self.field.revision();
        if self.picker.as_ref().is_some_and(|p| !p.takes_return(text)) {
            return;
        }
        if let Some(picker) = &mut self.picker
            && picker.loading.is_some()
            && picker.list().waits(&picker.rows)
        {
            picker.pending_open = Some((self.field.revision(), Pending::Choice));
            cx.notify();
            return;
        }
        if let Some(command) = self.picker.as_ref().and_then(Picker::choice) {
            self.select_entry(command, window, cx);
        }
    }

    pub(crate) fn finish_pending_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        let Some((revision, pending)) = picker.pending_open.take() else {
            return;
        };
        let command = match pending {
            Pending::Replace => picker.start_replace(),
            Pending::Choice => picker.choice(),
        };
        if let Some(command) = command
            && revision == self.field.revision()
            && self.field.focused(window, cx)
            && !self.decision_pending(window)
        {
            self.select_entry(command, window, cx);
        }
    }

    pub fn select_entry(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_for_zoom(&command, window, cx);
        self.act(command, window, cx);
    }

    pub(crate) fn dismiss_for_zoom(
        &mut self,
        command: &Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Picking a zoom command closes the list. A keyboard shortcut while
        // filtering any picker keeps the field, selection and query.
        if command.changes_text_size()
            || self.settings_open() && matches!(command, Command::Files(files::Command::ToggleWrap))
        {
            self.dismiss_picker(window, cx);
        }
    }

    /// Goes to another region, but not from a note or a commit message. The list closes on the way,
    /// and the text would be gone.
    pub fn change_region(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.picker.as_ref().is_some_and(|it| it.holds("")) {
            self.act(Command::Region(forward), window, cx);
        }
    }

    pub fn finish_picker(&mut self) -> Option<gpui::FocusHandle> {
        let picker = self.picker.take()?;
        picker.list().closed(self);
        picker.restore
    }

    pub fn dismiss_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.picker.as_ref().and_then(Picker::written) {
            self.field.set("", field, 0, "", cx);
        }
        if let Some(restore) = self.finish_picker() {
            window.focus(&restore, cx);
        } else {
            self.focus_surface(window, cx);
        }
        cx.notify();
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_favors_filenames_and_accepts_path_fragments() {
        assert!(rank("src/clock.rs", "clock.rs") < rank("clock.rs/test", "clock.rs"));
        assert!(rank("clock.rs", "clkr").is_some());
        assert!(rank("src/clock.rs", "src/cl").is_some());
        assert!(rank("src/clock.rs", "clock/").is_none());
        assert!(rank("名前/雪.rs", "名雪").is_some());
    }

    #[test]
    fn keyboard_moves_wrap_and_a_changed_query_resets_the_choice() {
        let mut picker = Picker::commands(true);
        let count = picker.matches.len();
        assert!(count > 6);
        picker.step(false);
        assert_eq!(picker.selected, count - 1);
        picker.step(true);
        assert_eq!(picker.selected, 0);
        picker.step(true);
        picker.search("TERM");
        assert_eq!(picker.selected, 0);
        assert!(matches!(
            picker.choice(),
            Some(Command::Terminal(terminal::Command::Toggle))
        ));
        picker.search("none of these");
        picker.step(false);
        assert!(picker.choice().is_none());
        assert!(Picker::commands(false).entries.iter().all(|e| !matches!(
            e.command,
            Command::Files(files::Command::Open(_)) | Command::Files(files::Command::QuickOpen)
        )));
    }
}
