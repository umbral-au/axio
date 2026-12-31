//! What a kind of list says about itself. The frame around it, the keys and the
//! choice of a row are the same for all, in `picker.rs` and `ui/picker.rs`.
use super::*;
use gpui::Div;
use std::{any::Any, borrow::Cow, time::Instant};

/// Where a list can add to the frame.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    /// Beside the title, before what leads on and what closes the list.
    Title,
    /// Behind the text, in the same box.
    Field,
    /// Between the text and the rows.
    Note,
    /// Beside the keys, below the rows.
    Foot,
}

/// What stands beside the title.
pub enum Beside {
    /// Which of how many rows. It goes before the title is cut.
    Number(String),
    /// What the list says. It is cut before the title, but some of it stays.
    Words(String),
}

/// What a row shows beside the icon of its command.
pub struct Look<'a> {
    pub folder: &'a str,
    pub title: &'a str,
    pub hint: Cow<'a, str>,
}

/// Looks for the rows that belong to the text in the field.
pub type Fill = fn(&mut Axio, &mut Window, &mut Context<Axio>);

/// Has only what at least two lists need. What a single one needs stays with it.
pub trait List: Any {
    fn title(&self, app: &Axio) -> Cow<'static, str>;
    /// The number of its text field, which decides how the field behaves, and
    /// what the field is called.
    fn field(&self) -> (i32, &'static str);
    /// Where keys work in it.
    fn keys(&self) -> &'static str {
        "Picker"
    }
    /// Where typing goes on in the text it opens with, in UTF-16 units. None if
    /// the whole text is selected.
    fn caret(&self, _: &str) -> Option<usize> {
        None
    }
    /// The words beside the title, if not which of how many rows is selected.
    fn count(&self, _: &Rows, _: &Axio) -> Option<Cow<'static, str>> {
        None
    }
    /// The words in place of the rows if there are none.
    fn nothing(&self, _: &Rows, _: &Axio) -> &'static str;
    /// For a list that makes its rows from the text. The others keep their rows,
    /// and the text picks from them.
    fn fill(&self) -> Option<Fill> {
        None
    }
    /// Whether Return waits for the rows that are still to come.
    fn waits(&self, _: &Rows) -> bool {
        false
    }
    /// The words beside the title once Return waits for them.
    fn pending(&self) -> &'static str {
        "Opening when ready…"
    }
    /// What Return does. The usual is what the selected row runs.
    fn choice(&self, rows: &Rows) -> Option<Command> {
        rows.command()
    }
    /// The words for Return below the rows. None if the rows only show something.
    fn returns(&self) -> Option<&'static str> {
        Some("↵  Open")
    }
    /// Only for drawing the field and its keyboard hints.
    fn value_field(&self) -> bool {
        self.writes()
    }
    /// Whether its text is something a person writes rather than looks for.
    /// Nothing takes the place of such a list by itself, even while it is empty,
    /// and dismissing it clears the text. Another list in its place doesn't.
    fn writes(&self) -> bool {
        false
    }
    fn look<'a>(&self, entry: &'a Entry) -> Look<'a> {
        Look {
            folder: "",
            title: &entry.label,
            hint: entry.hint.as_str().into(),
        }
    }
    /// What the selected row shows in place of its hint.
    fn selected_hint(&self) -> Option<String> {
        None
    }
    /// Whether a button leads from here to Quick open.
    fn leads_on(&self) -> bool {
        true
    }
    /// Whether it lists files itself, so that the button leads to Commands.
    fn lists_files(&self) -> bool {
        false
    }
    /// The lines above the row in this place, or below the last one, for a list
    /// whose rows stand in groups.
    fn above(&self, _: &Rows, _: usize) -> Option<Div> {
        None
    }
    /// How high it may grow, in pixels.
    fn height(&self) -> f32 {
        486.
    }
    /// Gives `to` back with what the list adds there.
    fn add(&self, _: Place, to: Div, _: &Axio, _: &mut Context<Axio>) -> Div {
        to
    }
    /// It has closed, and the field still holds its text.
    fn closed(&self, _: &mut Axio) {}
}

/// Where the keyboard was before a list opened.
pub struct Back {
    pub row: Option<(String, bool)>,
    pub restore: Option<gpui::FocusHandle>,
}

impl Rows {
    /// Whether they are complete and belong to this text.
    pub fn answer(&self, text: &str) -> bool {
        self.loading.is_none() && self.query.as_deref() == Some(text)
    }

    /// Whether nobody has typed or moved to a row since the list opened.
    pub fn untouched(&self) -> bool {
        !self.moved && self.query.as_deref().is_none_or(str::is_empty)
    }

    /// Whether a person went to a row since these rows were shown.
    pub fn moved(&self) -> bool {
        self.moved
    }

    /// Makes room for other rows. None of them gets the id of an earlier one,
    /// or a mouse button that is down would choose what came in its place.
    pub fn renew(&mut self) {
        self.past += self.entries.len();
        self.entries.clear();
        self.query = None;
    }

    /// What the row of this entry is called on screen.
    pub fn id(&self, entry: usize) -> usize {
        self.past + entry
    }

    /// Stays on the row a person went to, now that there are other rows.
    pub fn keep(&mut self, row: usize) {
        self.selected = row;
        self.moved = true;
        self.scroll.scroll_to_item(row);
    }

    /// What the selected row runs.
    pub fn command(&self) -> Option<Command> {
        let entry = *self.matches.get(self.selected)?;
        Some(self.entries[entry].command.clone())
    }

    /// Shows these rows for these words. `total` counts those left out as well.
    pub fn show(&mut self, words: String, matches: Vec<usize>, total: usize) {
        self.matches = matches;
        self.total = total;
        self.query = Some(words);
        self.moved = false;
        self.selected = 0;
        self.scroll.scroll_to_item(0);
    }
}

impl Picker {
    /// A list that comes with its rows.
    pub fn with(list: impl List, rows: Rows) -> Self {
        Self {
            list: Box::new(list),
            rows,
            row: None,
            restore: None,
            early: Early::default(),
        }
    }

    /// Whether a Return that goes down now was meant for this list, with this
    /// text in the field. What runs can end while somebody waits, so a row that
    /// stops it only has to be theirs.
    pub fn takes_return(&self, text: u64) -> bool {
        let stops = || self.choice().is_some_and(|command| command.stops());
        self.early.over(text, self.moved, Instant::now())
            || self.early.used(text, self.moved) && stops()
    }

    /// As if somebody had read it, for trials of something else.
    #[cfg(feature = "navigation-trial")]
    pub fn read(&self) {
        self.early.read();
    }

    /// Shows other rows in the same list, for the text in its field. The chosen
    /// row stays chosen. If it is gone, Return waits again, since the next one
    /// can still be meant for it.
    pub fn show_others(&mut self, rows: Rows, text: &str, revision: u64) {
        // The list can be behind its field.
        self.search(text);
        let label = |rows: &Rows, at: usize| {
            let entry = *rows.matches.get(at)?;
            Some(rows.entries[entry].label.clone())
        };
        let (chosen, moved) = (label(self, self.selected), self.moved);
        self.rows = rows;
        self.search(text);
        let place = (0..self.matches.len()).find(|&at| label(self, at) == chosen);
        match place {
            Some(place) if moved => self.keep(place),
            Some(place) => self.selected = place,
            None => self.early = Early::new(Lifts::Nothing, revision),
        }
    }

    /// Goes into every frame that shows it.
    pub fn drawn(&self) {
        self.early.drawn(Instant::now());
    }

    pub(crate) fn hints(&self) -> (bool, Option<&'static str>) {
        let value = self.list().value_field();
        let select = self.matches.len() > usize::from(value);
        if self.shown::<Commands>().is_some() && self.selected == self.matches.len() {
            return (select, None);
        }
        let enter = if value || select {
            self.list().returns()
        } else {
            None
        };
        (select, enter)
    }

    pub fn list(&self) -> &dyn List {
        &*self.list
    }

    /// The list and its rows, if it is of this kind.
    pub fn shown<T: List>(&self) -> Option<(&T, &Rows)> {
        let list: &dyn Any = self.list();
        Some((list.downcast_ref()?, &self.rows))
    }

    pub fn shown_mut<T: List>(&mut self) -> Option<(&mut T, &mut Rows)> {
        let list: &mut dyn Any = &mut *self.list;
        Some((list.downcast_mut()?, &mut self.rows))
    }
}

impl Axio {
    /// Closes the list that is open. Nothing opens while a question waits for
    /// its answer.
    pub fn leave_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Back> {
        if self.confirming {
            return None;
        }
        let row = self.focused_row(window, cx);
        let restore = self
            .finish_picker()
            .or_else(|| self.page.as_ref()?.keyboard(window, cx))
            .or_else(|| window.focused(cx));
        Some(Back { row, restore })
    }

    pub fn show_list(
        &mut self,
        list: impl List,
        text: &str,
        back: Back,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_rows(list, Rows::default(), text, back, window, cx);
    }

    /// The same for a list that comes with its rows.
    pub fn show_rows(
        &mut self,
        list: impl List,
        rows: Rows,
        text: &str,
        back: Back,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = list.field();
        let caret = list.caret(text);
        self.picker = Some(Picker {
            row: back.row,
            restore: back.restore,
            ..Picker::with(list, rows)
        });
        let end = || text.encode_utf16().count();
        self.field
            .set(text, field, caret.unwrap_or_else(end), "", cx);
        self.wait_until_seen(early::asked_for(cx));
        self.update_picker(0, window, cx);
        if caret.is_none() && !text.is_empty() {
            self.field.select_all();
        }
        self.type_in_field(window, cx);
    }

    /// Lets the open list go on as another one, with the same rows and way back.
    /// The old one has not closed. Nothing may be loading, since the answer for
    /// the old list would reach this one.
    pub(crate) fn turn_into(
        &mut self,
        list: impl List,
        text: &str,
        lifts: Lifts,
        cx: &mut Context<Self>,
    ) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        debug_assert!(picker.rows.loading.is_none());
        let field = list.field();
        picker.list = Box::new(list);
        self.field
            .set(text, field, text.encode_utf16().count(), "", cx);
        self.wait_until_seen(lifts);
    }

    /// Starts the time before Return counts, for what the open list shows now
    /// and the text it has.
    pub(crate) fn wait_until_seen(&mut self, lifts: Lifts) {
        if let Some(picker) = &mut self.picker {
            picker.rows.moved = false;
            picker.early = Early::new(lifts, self.field.revision());
        }
    }

    /// For a list that comes by itself, after a check or because something ended.
    pub(crate) fn show_choice(
        &mut self,
        mut picker: Picker,
        text: &str,
        field: (i32, &'static str),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self.page.as_ref();
        picker.restore = page
            .and_then(|open| open.keyboard(window, cx))
            .or_else(|| window.focused(cx));
        self.picker = Some(picker);
        self.field
            .set(text, field, text.encode_utf16().count(), "", cx);
        self.wait_until_seen(Lifts::Nothing);
        window.focus(&self.field.view.focus_handle(cx), cx);
        // The native field attaches on the next frame.
        let this = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let _ = this.update(cx, |app, cx| {
                if app.picker.is_some() {
                    window.focus(&app.field.view.focus_handle(cx), cx);
                    app.field.focus_text();
                }
            });
        });
    }

    /// Gives the field of a list or of the chats the keyboard.
    pub(crate) fn type_in_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Route keys immediately, even before the native field attaches on the next frame.
        window.focus(&self.field.view.focus_handle(cx), cx);
        let this = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let _ = this.update(cx, |app, cx| {
                if app.field.focused(window, cx) {
                    app.field.focus_text();
                }
            });
        });
    }
}

#[test]
fn only_a_value_field_offers_return_without_matches() {
    let mut menu = Picker::commands(true);
    menu.search("zzzzzz");
    assert!(menu.matches.is_empty());
    assert_eq!(menu.hints(), (false, None));
    menu.search("new");
    assert_eq!(menu.hints(), (true, Some("↵  Run")));
    let commit = Picker::with(crate::changes::CommitMessage::default(), Rows::default());
    assert!(commit.list().value_field());
    assert_eq!(commit.hints(), (false, Some("↵  Review staged files")));
}
