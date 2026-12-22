//! Native composition is transient. Only a final insertion can reach the PTY.
use crate::Axio;
use gpui::{App, Bounds, InputHandler, Pixels, Point, UTF16Selection, WeakEntity, Window};
use std::{cell::RefCell, ops::Range, rc::Rc};

pub type Mark = Rc<RefCell<Composition>>;

#[derive(Default)]
pub struct Composition {
    pub text: String,
    selected: Range<usize>,
}

impl Composition {
    fn range(&self) -> Range<usize> {
        0..self.text.encode_utf16().count()
    }

    fn replace(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        marked: bool,
        selection: Option<Range<usize>>,
    ) -> Option<String> {
        if text.len() > 65520 || text.chars().any(char::is_control) {
            return None;
        }
        let mut units: Vec<_> = self.text.encode_utf16().collect();
        let range = range.unwrap_or(0..units.len());
        units.get(range.clone())?;
        units.splice(range, text.encode_utf16());
        let next = String::from_utf16(&units).ok()?;
        if next.len() > 65520 {
            return None;
        }
        if marked {
            self.text = next;
            self.selected = selection
                .filter(|r| units.get(r.clone()).is_some())
                .unwrap_or(units.len()..units.len());
            None
        } else {
            *self = Self::default();
            (!next.is_empty()).then_some(next)
        }
    }
}

// A handler belongs to the exact terminal and focus interval it was drawn
// for. A delayed commit must not type into a replacement shell.
pub struct Input {
    pub app: WeakEntity<Axio>,
    pub mark: Mark,
    pub caret: Bounds<Pixels>,
}

impl Input {
    fn edit(
        &self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        marked: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let _ = self.app.update(cx, |app, cx| {
            if !app.terminal_focus.is_focused(window)
                || !app.work().panel
                || !app
                    .work()
                    .shell
                    .as_ref()
                    .is_some_and(|shell| shell.running() && Rc::ptr_eq(&shell.mark, &self.mark))
            {
                return;
            }
            let send = self
                .mark
                .borrow_mut()
                .replace(range, text, marked, selection);
            if let Some(send) = send {
                app.send_keys(send.as_bytes(), window, cx);
            }
            cx.notify();
        });
    }
}

impl InputHandler for Input {
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut App,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.mark.borrow().selected.clone(),
            reversed: false,
        })
    }
    fn marked_text_range(&mut self, _: &mut Window, _: &mut App) -> Option<Range<usize>> {
        let mark = self.mark.borrow();
        (!mark.text.is_empty()).then(|| mark.range())
    }
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<String> {
        let units: Vec<_> = self.mark.borrow().text.encode_utf16().collect();
        let text = String::from_utf16(units.get(range.clone())?).ok()?;
        *adjusted = Some(range);
        Some(text)
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.edit(range, text, None, false, window, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.edit(range, text, selection, true, window, cx);
    }
    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        self.edit(None, "", None, false, window, cx);
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<Bounds<Pixels>> {
        Some(self.caret)
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<usize> {
        self.caret
            .contains(&p)
            .then(|| self.mark.borrow().selected.end)
    }
    fn apple_press_and_hold_enabled(&mut self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_method_composes_in_utf16_without_sending_preedit_or_newlines() {
        let mut composition = Composition::default();
        assert_eq!(composition.replace(None, "東京🪸", true, Some(2..4)), None);
        assert_eq!(composition.selected, 2..4);
        assert_eq!(composition.text, "東京🪸");
        assert_eq!(composition.replace(Some(3..4), "x", false, None), None);
        assert_eq!(composition.text, "東京🪸");
        assert_eq!(
            composition
                .replace(Some(2..4), "都", false, None)
                .as_deref(),
            Some("東京都")
        );
        assert!(composition.text.is_empty());
        assert!(composition.replace(None, "exit\n", false, None).is_none());
        assert!(
            composition
                .replace(None, "\u{1b}[0m", false, None)
                .is_none()
        );
        assert_eq!(
            composition.replace(None, "ñ", false, None).as_deref(),
            Some("ñ")
        );
    }
}
