use super::*;
use std::rc::Rc;

type Stops = Vec<(usize, gpui::FocusHandle)>;

// Keep real button focus so keyboard, pointer and accessibility activation
// all go through the same click handler. Only one row participates in Tab.
pub(crate) struct Browser {
    pub focus: gpui::FocusHandle,
    pub scroll: gpui::ScrollHandle,
    revealed: std::cell::Cell<Option<usize>>,
    previous: std::cell::Cell<Rc<Stops>>,
    keep: std::cell::Cell<bool>,
    requested: std::cell::Cell<Option<gpui::ElementId>>,
    /// The row that had the keyboard last.
    row: std::cell::RefCell<Option<gpui::ElementId>>,
    /// What gets the keyboard once that row is gone. Without it a row nearby
    /// does.
    pub otherwise: Option<gpui::FocusHandle>,
    hovered: std::cell::RefCell<Option<String>>,
}

impl Browser {
    pub fn new(cx: &App) -> Self {
        Self {
            focus: cx.focus_handle(),
            scroll: gpui::ScrollHandle::new(),
            revealed: Default::default(),
            previous: Default::default(),
            keep: Default::default(),
            requested: Default::default(),
            row: Default::default(),
            otherwise: None,
            hovered: Default::default(),
        }
    }

    pub fn focused_index(&self, window: &Window, cx: &App) -> Option<usize> {
        self.revealed
            .get()
            .filter(|_| self.focus.contains_focused(window, cx))
    }

    /// What to focus again once the list is back, if the keyboard is in it.
    /// Its rows are new after a pause, but it knows which one was the last.
    pub fn keyboard(&self, window: &Window, cx: &App) -> Option<gpui::FocusHandle> {
        let here = self.focus.contains_focused(window, cx);
        here.then(|| self.focus.clone())
    }

    // The pointer can enter the next row before it leaves the previous one.
    pub fn hover(&self, path: &str, over: bool) {
        let mut row = self.hovered.borrow_mut();
        if over {
            *row = Some(path.to_owned());
        } else if row.as_deref() == Some(path) {
            *row = None;
        }
    }

    // A list that was hidden never hears the pointer leave.
    pub fn clear_hover(&self) {
        self.hovered.take();
    }

    pub fn hovers(&self, path: &str) -> bool {
        self.hovered.borrow().as_deref() == Some(path)
    }

    pub fn keep_place(&self) {
        self.keep.set(true);
    }

    // A background read may insert rows above both the keyboard and the
    // visible part of the list. A keyed focus handle follows the same button.
    fn retain_place(&self, stops: &Rc<Stops>, window: &mut Window) {
        let old = self.previous.replace(stops.clone());
        if !self.keep.take() {
            return;
        }
        if let Some(index) = self.revealed.get()
            && let Some((_, new)) = same_row(&old, stops, index)
        {
            self.revealed.set(Some(new));
        }
        let scroll = self.scroll.clone();
        let Some((before, after)) = same_row(&old, stops, scroll.top_item()) else {
            return;
        };
        if before == after {
            return;
        }
        let Some(bounds) = scroll.bounds_for_item(before) else {
            return;
        };
        let inset = bounds.top() + scroll.offset().y - scroll.bounds().top();
        scroll.scroll_to_top_of_item(after);
        // Once the new rows have been measured, put back even the fraction
        // of a row at the top, unless the person scrolled again.
        if inset != px(0.) {
            window.on_next_frame(move |window, _| {
                if let Some(row) = scroll.bounds_for_item(after)
                    && row.top() + scroll.offset().y == scroll.bounds().top()
                {
                    let mut offset = scroll.offset();
                    offset.y += inset;
                    scroll.set_offset(offset);
                    window.refresh();
                }
            });
        }
    }

    pub fn focus_row(&self, key: impl Into<gpui::ElementId>) {
        self.requested.set(Some(key.into()));
    }

    /// The keyboard need not go back to the row that had it.
    pub fn forget_row(&self) {
        self.row.take();
    }
}

fn same_row<T: Eq>(old: &[(usize, T)], new: &[(usize, T)], top: usize) -> Option<(usize, usize)> {
    let (index, key) = old.iter().find(|(i, _)| *i >= top)?;
    let (next, _) = new.iter().find(|(_, k)| k == key)?;
    Some((*index, *next))
}

#[derive(Default)]
pub(crate) struct Rows {
    // Whether a list lies over them. They keep their place and which one had the
    // keyboard, for when it closes.
    covered: bool,
    items: Vec<Row>,
    selected: usize,
    count: usize,
}

enum Row {
    Button(Box<Stateful<Div>>),
    Info(AnyElement),
}

impl Rows {
    pub fn new(covered: bool) -> Self {
        Self {
            covered,
            ..Self::default()
        }
    }

    pub fn push(&mut self, button: Stateful<Div>, selected: bool) {
        if selected {
            self.selected = self.count;
        }
        self.count += 1;
        self.items.push(Row::Button(Box::new(button)));
    }

    pub fn info(&mut self, label: impl IntoElement) {
        self.items.push(Row::Info(label.into_any_element()));
    }

    pub fn render(
        self,
        mut list: Stateful<Div>,
        browser: &Browser,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let mut stops = Vec::with_capacity(self.count);
        let mut keys = Vec::with_capacity(self.count);
        let requested = (!self.covered).then(|| browser.requested.take()).flatten();
        for (index, item) in self.items.iter().enumerate() {
            if let Row::Button(button) = item {
                let key = gpui::Element::id(&**button).expect("browser row id");
                let target = requested.as_ref() == Some(&key);
                let focus = window.use_keyed_state(key.clone(), cx, |_, cx| cx.focus_handle());
                keys.push(key);
                if target && browser.focus.contains_focused(window, cx) {
                    window.focus(&focus.read(cx).clone(), cx);
                    browser.revealed.set(None);
                }
                stops.push((index, focus.read(cx).clone()));
            }
        }
        let stops = Rc::new(stops);
        browser.retain_place(&stops, window);
        // A list that was hidden has new handles, so look for the same row. If
        // a refresh removed it, keep keyboard navigation inside this list. A
        // refresh must never pull focus from a sibling.
        if browser.focus.contains_focused(window, cx)
            && !stops.iter().any(|(_, h)| h.is_focused(window))
        {
            let last = browser.row.take();
            let same = last
                .as_ref()
                .and_then(|last| keys.iter().position(|key| key == last));
            let nearby = || {
                let index = browser.revealed.get()?;
                stops.iter().rev().find(|(row, _)| *row <= index)
            };
            let target = match (same, &browser.otherwise) {
                (Some(at), _) => Some(&stops[at].1),
                (None, Some(otherwise)) if last.is_some() => Some(otherwise),
                _ => nearby()
                    .or_else(|| stops.get(self.selected))
                    .map(|(_, h)| h)
                    .or(browser.otherwise.as_ref()),
            };
            window.focus(target.unwrap_or(&browser.focus), cx);
        }
        let current = stops.iter().position(|(_, h)| h.is_focused(window));
        // A question or a list only borrows the keyboard.
        if current.is_some() || !(self.covered || window.has_active_prompt()) {
            browser.row.replace(current.map(|at| keys[at].clone()));
        }
        // Tab can return to the selection after someone browsed to the
        // other end. Reveal focus once, then allow manual scrolling.
        let row = current.map(|at| stops[at].0);
        if !self.covered
            && browser.revealed.replace(row) != row
            && let Some(index) = row
        {
            // Above the first row only its heading can be.
            if current == Some(0) {
                browser.scroll.set_offset(Default::default());
            } else {
                browser.scroll.scroll_to_item(index);
            }
        }
        let mut pos = 0;
        for item in self.items {
            list = match item {
                Row::Info(label) => list.child(label),
                Row::Button(button) => {
                    let tab = pos == current.unwrap_or(self.selected);
                    let focus = stops[pos].1.clone().tab_stop(tab);
                    pos += 1;
                    list.child(
                        button
                            .track_focus(&focus)
                            .aria_position_in_set(pos)
                            .aria_size_of_set(self.count),
                    )
                }
            };
        }
        list.track_focus(&browser.focus)
            .track_scroll(&browser.scroll)
            .on_key_down(move |event, window, cx| {
                let key = &event.keystroke;
                if key.modifiers != Default::default() {
                    return;
                }
                let Some(at) = stops.iter().position(|(_, h)| h.is_focused(window)) else {
                    return;
                };
                let next = match key.key.as_str() {
                    "up" => at.saturating_sub(1),
                    "down" => (at + 1).min(stops.len() - 1),
                    "home" => 0,
                    "end" => stops.len() - 1,
                    _ => return,
                };
                window.focus(&stops[next].1, cx);
                window.refresh();
                cx.stop_propagation();
            })
    }
}

#[test]
fn saved_rows_arriving_above_the_view_keep_the_same_chat_at_the_top() {
    let before = [(0, "one"), (1, "draft"), (3, "two"), (4, "chat")];
    let after = [
        (0, "one"),
        (1, "draft"),
        (2, "saved"),
        (54, "two"),
        (55, "chat"),
    ];
    assert_eq!(same_row(&before, &after, 4), Some((4, 55)));
    // The first visible item may be a non-interactive heading.
    assert_eq!(same_row(&before, &after, 2), Some((3, 54)));
    assert_eq!(same_row(&before, &after, 0), Some((0, 0)));
    assert_eq!(same_row(&before, &after[..2], 4), None);
}
