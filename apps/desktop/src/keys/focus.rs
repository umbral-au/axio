//! Where the keyboard goes, and which part of the window has it.
use super::*;

impl Axio {
    pub(crate) fn focus_surface(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page.is_some() {
            self.focus_page(window, cx);
        } else if self.work().expanded {
            window.focus(&self.terminal_focus, cx);
        } else if self.project().editing() {
            window.focus(&self.document.view.focus_handle(cx), cx);
            self.document.focus_text();
        } else {
            // In a narrow window the side pane covers the prompt. Use a
            // persistent target there, since the controls in the pane can be
            // replaced on the next draw.
            match self.project().dock.filter(|_| self.compact(window)) {
                Some(Dock::Files) => window.focus(&self.file_browser.focus, cx),
                Some(Dock::Changes) => window.focus(&self.dock_focus, cx),
                _ => self.focus_editor(window, cx),
            }
        }
    }

    /// Moves the keyboard to the next control, or to the one before it.
    pub(crate) fn step_keyboard(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Inside the conversation Tab walks its links before moving on.
        if self.transcript.focused(window, cx) && self.transcript.step(forward)
            || self.step_in_find(forward, window, cx)
        {
            return;
        }
        if forward {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
        if self.transcript.focused(window, cx) {
            self.transcript.enter(forward);
        }
    }

    /// Notes the pane that has the keyboard, at the start of a frame. Later,
    /// `focus_lost_restore_target` names no project, and for a control that no
    /// frame ever had it goes by the control before.
    pub(crate) fn note_pane(&mut self, window: &Window, cx: &App) {
        // GPUI panics here before the first frame. No pane is noted then.
        self.layout.typed_in = self.layout.drawn.filter(|_| {
            // The bar of Find belongs to the file below it.
            let contexts = window.context_stack();
            contexts.iter().any(|it| it.contains("DocumentFind"))
                || self.dock_focus.contains_focused(window, cx)
        });
        self.layout.drawn = self.project().dock.map(|dock| (self.index, dock));
    }

    // A click focuses a control, and what it does can remove that control.
    // Shortcuts and menus start from the focused element, so with nothing
    // drawn there none of them would reach the app. GPUI calls this only then.
    // Nobody chose the next place, so it is never a shell, and a file only if
    // the control belonged to it. Return could run or change something there.
    pub(crate) fn keep_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(picker) = &mut self.picker {
            // A Return that still waits for its results counts only while the
            // field keeps the keyboard.
            picker.pending_open = None;
            window.focus(&self.field.view.focus_handle(cx), cx);
            self.field.focus_text();
        } else if !self.lost_card(window, cx) {
            let here = self.layout.drawn.filter(|_| !self.work().expanded);
            let pane = here.filter(|_| here == self.layout.typed_in);
            if self.page.is_some() || pane.is_some() && self.project().editing() {
                self.focus_surface(window, cx);
            } else if pane.is_some() {
                window.focus(&self.dock_focus, cx);
            } else {
                self.focus_conversation(window, cx);
            }
        }
        if !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
    }

    // The regions on screen, in reading order.
    pub(crate) fn regions(&self, window: &Window) -> Vec<keys::Region> {
        use keys::Region::*;
        if self.page.is_some() {
            // It takes the place of the chat and of the panes.
            let sidebar = self.layout.sidebar.then_some(Sidebar);
            return sidebar.into_iter().chain([Chat]).collect();
        }
        let expanded = self.work().expanded;
        let dock = self.project().dock.is_some();
        let mut shown = Vec::new();
        if self.layout.sidebar {
            shown.push(Sidebar);
        }
        if !expanded && (!dock || !self.compact(window)) {
            shown.push(Chat);
        }
        if !expanded && dock {
            shown.push(Dock);
        }
        if self.work().panel {
            shown.push(Terminal);
        }
        shown
    }

    pub(crate) fn region(&self, window: &Window, cx: &App) -> keys::Region {
        if self.terminal_focus.is_focused(window) {
            keys::Region::Terminal
        } else if self.sidebar_focus.contains_focused(window, cx) {
            keys::Region::Sidebar
        } else if self.dock_focus.contains_focused(window, cx) {
            keys::Region::Dock
        } else {
            keys::Region::Chat
        }
    }

    pub(crate) fn focus_region(
        &self,
        region: keys::Region,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let first_control = |handle: &gpui::FocusHandle, window: &mut Window, cx: &mut App| {
            // A region's own handle comes just before its controls in tab order.
            window.focus(handle, cx);
            window.focus_next(cx);
        };
        match region {
            keys::Region::Sidebar => first_control(&self.sidebar_focus, window, cx),
            keys::Region::Chat => self.focus_editor(window, cx),
            keys::Region::Dock if self.project().editing() => {
                window.focus(&self.document.view.focus_handle(cx), cx);
                self.document.focus_text();
            }
            keys::Region::Dock => first_control(&self.dock_focus, window, cx),
            keys::Region::Terminal => window.focus(&self.terminal_focus, cx),
        }
    }
}
