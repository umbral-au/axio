//! A search field of its own survives a picker opened over the page.
use super::{
    list::{Row, first_hit},
    *,
};
use crate::page::{Open, Page};
use std::sync::Arc;
use voice::dictate::Outside;

pub(crate) const SEARCH: (i32, &str) = (15, "Search settings");
/// The button of a section that is empty without a project.
pub(crate) const OPEN_PROJECT: &str = "open-from-settings";

pub(crate) struct SettingsPage {
    pub section: &'static str,
    pub sections: ui::Browser,
    pub file_row: Option<(String, bool)>,
    pub search: Editor,
    pub setup: String,
    /// New each time Settings open or are asked for again. A list that comes
    /// late belongs to the opening that asked for it.
    pub opening: Arc<()>,
    /// While the command of a row runs.
    pub pressed: bool,
    /// Since when a row has the keyboard, unless a key that moves there gave
    /// it. The second of two quick presses was not meant for that row.
    came: question::Since,
    /// Since when each row is where it is. One that is gone leaves its place,
    /// and the pointer there, to the next.
    moved: question::Since,
    /// The same after a step of the text size, which moves most rows a little.
    shifted: question::Since,
    /// The step that the last click took, with the section and the search it was
    /// in. Quick clicks after it go on with it there, for larger text can move
    /// its button away from under the pointer.
    stepping: Option<(crate::Command, &'static str, String)>,
    outside: Outside,
    _changes: gpui::Task<()>,
    _read: Option<gpui::Task<()>>,
}

impl SettingsPage {
    fn new(app: &Axio, window: &mut Window, cx: &mut Context<Axio>) -> Self {
        let search = Editor::new(window, cx);
        search.set("", SEARCH, 0, "", cx);
        #[cfg(axio_appkit)]
        {
            Axio::reserve(areas::Text::Other, &search.view);
            search.view.reserve_action::<FocusSettingsResults>();
            search.view.reserve_action::<EnterSettingsResults>();
            search.set_scale(app.text_size.factor());
        }
        let changes = search.changes.clone();
        let watch = cx.spawn_in(window, async move |this, cx| {
            loop {
                let edited = changes.next().await;
                if this
                    .update_in(cx, |app, window, cx| {
                        if edited
                            && app
                                .settings_page()
                                .is_some_and(|s| s.search.focused(window, cx))
                            && let Some(open) = &app.page
                        {
                            open.list.scroll.set_offset(Default::default());
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        // Read only the saved choices. Opening the page must not enumerate files
        // or start Git, and a late read belongs to this page alone.
        let read = (app.index != 0).then(|| {
            let main = app.projects[group::home(&app.projects, app.index)]
                .root
                .clone();
            let load = cx.background_executor().spawn(async move {
                if !main.join(".git").is_dir() {
                    return "Not checked".into();
                }
                match drafts::data_dir().and_then(|data| drafts::setup::load(&data, &main)) {
                    Ok(choices) => setup_value(&choices),
                    Err(_) => "Unavailable".into(),
                }
            });
            cx.spawn_in(window, async move |this, cx| {
                let value = load.await;
                let _ = this.update_in(cx, |app, _, cx| {
                    if let Some(Open {
                        page: Page::Settings(state),
                        ..
                    }) = &mut app.page
                    {
                        state.setup = value;
                        cx.notify();
                    }
                });
            })
        });
        Self {
            section: app.first_section(),
            sections: ui::Browser::new(cx),
            file_row: app.focused_row(window, cx),
            search,
            setup: "Checking…".into(),
            opening: Arc::default(),
            pressed: false,
            came: Default::default(),
            moved: Default::default(),
            shifted: Default::default(),
            stepping: None,
            outside: app.read_outside(),
            _changes: watch,
            _read: read,
        }
    }
}

fn setup_value(setup: &drafts::setup::Setup) -> String {
    match (setup.files.len(), setup.command.is_empty()) {
        (0, true) => "None".into(),
        (0, false) => "Command".into(),
        (n, no_command) => {
            let files = if n == 1 {
                "1 file".into()
            } else {
                format!("{n} files")
            };
            if no_command {
                files
            } else {
                format!("{files} + command")
            }
        }
    }
}

impl Axio {
    pub(crate) fn settings_page(&self) -> Option<&SettingsPage> {
        match &self.page.as_ref()?.page {
            Page::Settings(state) => Some(state),
            Page::Activity => None,
        }
    }

    fn settings_page_mut(&mut self) -> Option<&mut SettingsPage> {
        match &mut self.page.as_mut()?.page {
            Page::Settings(state) => Some(state),
            Page::Activity => None,
        }
    }

    pub fn settings_open(&self) -> bool {
        self.picker.is_none() && self.settings_page().is_some()
    }

    /// For Commands without the page, this looks once for their whole list.
    pub(super) fn outside(&self) -> Outside {
        let mut known = match self.settings_page() {
            Some(state) => state.outside,
            None => self.read_outside(),
        };
        // This only reads how much has arrived so far.
        if matches!(known.model, speech_model::Status::Arriving(_)) {
            known.model = self.speech.model.status();
        }
        known
    }

    /// Something outside the app may have changed.
    pub(crate) fn look_outside(&mut self) {
        let now = self.settings_page().map(|_| self.read_outside());
        if let Some(Open {
            page: Page::Settings(state),
            ..
        }) = &mut self.page
            && let Some(now) = now
        {
            state.outside = now;
        }
    }

    /// Whether the Space or Return that came up last chose the setting that has
    /// the keyboard.
    pub(super) fn chose_a_setting(&self, cx: &App) -> bool {
        self.settings_page()
            .is_some_and(|state| state.came.chosen(cx) && state.moved.chosen(cx))
    }

    /// Runs the command of a row, which leads back to it.
    pub(super) fn press_setting(
        &mut self,
        cmd: crate::Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings_pressed(true);
        self.act(cmd, window, cx);
        self.settings_pressed(false);
    }

    fn settings_pressed(&mut self, pressed: bool) {
        if let Some(state) = self.settings_page_mut() {
            state.pressed = pressed;
        }
    }

    /// A row is gone, and the next one has the keyboard or the pointer. The
    /// second of two quick presses was not meant for that one.
    pub(crate) fn settings_moved(&mut self) {
        if let Some(open) = &self.page {
            open.list.forget_row();
        }
        if let Some(state) = self.settings_page_mut() {
            state.came = question::Since::now();
            state.moved = question::Since::now();
        }
    }

    /// Whether a click that begins now is meant for the row under it.
    pub(super) fn settings_settled(&self) -> bool {
        self.settings_page()
            .is_some_and(|state| state.moved.takes() && state.shifted.takes())
    }

    /// A click on the page, before any of its buttons gets it.
    pub(super) fn clicked_settings(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.settings_page_mut() else {
            return;
        };
        let quick = event.click_count > 1 && event.button == gpui::MouseButton::Left;
        state.stepping.take_if(|(_, section, search)| {
            !quick || *section != state.section || *search != state.search.text()
        });
        let Some((cmd, ..)) = state.stepping.clone() else {
            return;
        };
        // The press itself steps. The button that is under it now gets neither
        // the press nor its release.
        cx.stop_propagation();
        window.prevent_default();
        let goes_on = match cmd {
            crate::Command::LargerText => self.text_size.step(true) != self.text_size,
            crate::Command::SmallerText => self.text_size.step(false) != self.text_size,
            _ => self.layout.can(&cmd, window.viewport_size()),
        };
        if goes_on && !self.decision_pending(window) {
            self.press_setting(cmd.clone(), window, cx);
            self.stepped(&cmd, true, window, cx);
        }
    }

    /// A button of a row changed its value. The one that leads back to the first
    /// value is gone after that, and gives the keyboard to the one beside it.
    /// After a search that is the search, unless somebody searched for both.
    pub(super) fn stepped(
        &mut self,
        cmd: &crate::Command,
        clicked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let beside = match cmd {
            crate::Command::DefaultText => Some("Smaller text"),
            crate::Command::Terminal(terminal::Command::Reset) => Some("Decrease terminal height"),
            _ => None,
        };
        if let (Some(name), Some(state), Some(open)) = (beside, self.settings_page(), &self.page) {
            let query = state.search.text();
            let sections = self.setting_sections();
            let mut hits = sections.iter().flat_map(|it| it.results("", &query));
            if query.trim().is_empty() || hits.any(|row| row.label == name) {
                open.list.focus_row(format!("setting-{name}"));
            } else {
                self.focus_settings_search(window, cx);
            }
        }
        if let Some(state) = self.settings_page_mut() {
            state.stepping = (clicked && beside.is_none())
                .then(|| (cmd.clone(), state.section, state.search.text()));
            if beside.is_some() {
                state.came = question::Since::now();
            }
            if cmd.changes_text_size() {
                state.shifted = question::Since::now();
            }
        }
    }

    /// New worktrees of the project whose folder is `main` get something else.
    pub(crate) fn settings_set_up(&mut self, main: &std::path::Path, now: &drafts::setup::Setup) {
        let here = group::home(&self.projects, self.index);
        if self.projects[here].root == main
            && let Some(state) = self.settings_page_mut()
        {
            state.setup = setup_value(now);
        }
    }

    /// Whatever was over the page gives the keyboard back to where it was, and
    /// the key that closed it can come once more.
    pub(crate) fn watch_settings(&mut self, window: &Window) {
        let under = self.picker.is_some() || self.decision_pending(window);
        if let Some(Open {
            page: Page::Settings(state),
            ..
        }) = &mut self.page
        {
            state.came.covered(under);
            if under {
                state.stepping = None;
            }
        }
    }

    /// A key that is down when the window comes to the front was not pressed
    /// on a setting, but X11 doesn't mark its repeats.
    pub(crate) fn settings_start_again(&mut self) {
        self.look_outside();
        if let Some(Open {
            page: Page::Settings(state),
            ..
        }) = &mut self.page
        {
            state.came = question::Since::now();
        }
    }

    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirming {
            return;
        }
        if self.settings_page().is_none() {
            let state = SettingsPage::new(self, window, cx);
            self.toggle_page(Page::Settings(Box::new(state)), window, cx);
        } else {
            self.finish_picker();
            if let Some(state) = self.settings_page_mut() {
                state.opening = Arc::default();
            }
        }
        self.focus_settings_search(window, cx);
        cx.notify();
    }

    pub(crate) fn focus_settings_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.settings_page() else {
            return;
        };
        window.focus(&state.search.view.focus_handle(cx), cx);
        // The native field attaches on the next frame.
        let this = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let _ = this.update(cx, |app, cx| {
                if let Some(state) = app.settings_page()
                    && state.search.focused(window, cx)
                {
                    state.search.focus_text();
                }
            });
        });
    }

    pub(super) fn visit_setting(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(window, cx);
        if !self.settings_open() || self.confirming {
            return;
        }
        for section in self.setting_sections() {
            if let Some(row) = section.rows.iter().find(|r| r.label == name) {
                self.choose_section(section.title, window, cx);
                if let Some(open) = &self.page {
                    open.list.focus_row(row.id());
                }
                return;
            }
        }
        self.tell("That setting is no longer available.");
    }

    pub(super) fn choose_section(
        &mut self,
        title: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Open {
            page: Page::Settings(state),
            list,
            ..
        }) = &mut self.page
        else {
            return;
        };
        state.section = title;
        state.came = question::Since::now();
        state.search.set("", SEARCH, 0, "", cx);
        list.scroll.set_offset(Default::default());
        list.forget_row();
        window.focus(&list.focus, cx);
        cx.notify();
    }

    pub(crate) fn focus_settings_results(
        &mut self,
        by_return: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picker.is_some() {
            return;
        }
        let sections = self.setting_sections();
        let scratch = self.index == 0;
        let Some(Open {
            page: Page::Settings(state),
            list,
            ..
        }) = &mut self.page
        else {
            return;
        };
        let query = state.search.text();
        let hit = first_hit(&sections, state.section, &query).map(Row::id);
        // Return in an empty search opens nothing.
        let empty = !by_return && scratch && query.trim().is_empty();
        if let Some(id) = hit.or_else(|| empty.then(|| OPEN_PROJECT.into())) {
            state.came = if by_return {
                question::Since::now()
            } else {
                Default::default()
            };
            list.focus_row(id);
            window.focus(&list.focus, cx);
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_counts_and_the_presence_of_a_command_are_shown() {
        let mut setup = drafts::setup::Setup::default();
        assert_eq!(setup_value(&setup), "None");
        setup.command = "echo tide".into();
        assert_eq!(setup_value(&setup), "Command");
        setup.files.push("island.txt".into());
        assert_eq!(setup_value(&setup), "1 file + command");
        setup.files.push("reef.txt".into());
        setup.command.clear();
        assert_eq!(setup_value(&setup), "2 files");
    }
}
