//! What a kind of list says about itself. The frame around it, the keys and the
//! choice of a row are the same for all, in `picker.rs` and `ui/picker.rs`.
use super::*;
use gpui::Div;
use std::{any::Any, borrow::Cow};

/// Where a list can add to the frame.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    /// Behind the text, in the same box.
    Field,
    /// Between the text and the rows.
    Note,
    /// Beside the keys, below the rows.
    Foot,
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
    /// What Return does. The usual is what the selected row runs.
    fn choice(&self, rows: &Rows) -> Option<Command> {
        rows.command()
    }
    fn look<'a>(&self, entry: &'a Entry) -> Look<'a> {
        Look {
            folder: "",
            title: &entry.label,
            hint: entry.hint.as_str().into(),
        }
    }
    /// Whether a button leads from here to Quick open.
    fn leads_on(&self) -> bool {
        true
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
    /// The list that is open, if it answers for itself. It waits below while
    /// replacing shows its preview.
    pub fn list(&self) -> Option<&dyn List> {
        self.list.as_deref().filter(|_| self.preview.is_none())
    }

    /// The list and its rows, if it is of this kind.
    pub fn shown<T: List>(&self) -> Option<(&T, &Rows)> {
        let list: &dyn Any = self.list()?;
        Some((list.downcast_ref()?, &self.rows))
    }

    pub fn shown_mut<T: List>(&mut self) -> Option<(&mut T, &mut Rows)> {
        self.list()?;
        let list: &mut dyn Any = self.list.as_deref_mut()?;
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
            .or_else(|| self.page.as_ref()?.list.keyboard(window, cx))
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
        let field = list.field();
        self.picker = Some(Picker {
            list: Some(Box::new(list)),
            row: back.row,
            restore: back.restore,
            ..Default::default()
        });
        self.field
            .set(text, field, text.encode_utf16().count(), "", cx);
        self.update_picker(0, window, cx);
        if !text.is_empty() {
            self.field.select_all();
        }
        self.type_in_list(window, cx);
    }

    pub(super) fn type_in_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Route keys immediately, even before the native field attaches on the next frame.
        window.focus(&self.field.view.focus_handle(cx), cx);
        let this = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let _ = this.update(cx, |app, cx| {
                if app.picker.is_some() && app.field.focused(window, cx) {
                    app.field.focus_text();
                }
            });
        });
    }
}
