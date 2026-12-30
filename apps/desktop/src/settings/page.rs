//! A search field of its own survives a picker opened over the page.
use super::*;
use crate::page::{Open, Page};
use std::time::Instant;

pub(crate) const SEARCH: (i32, &str) = (15, "Search settings");

pub(crate) struct SettingsPage {
    pub section: &'static str,
    pub sections: ui::Browser,
    pub file_row: Option<(String, bool)>,
    pub search: Editor,
    pub setup: String,
    /// When a row got the keyboard without a key that moves there. The second
    /// of two quick presses was not meant for that row.
    came: Option<Instant>,
    /// A list or a question is over the page.
    under: bool,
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
            section: list::SECTIONS[0].0,
            sections: ui::Browser::new(cx),
            file_row: app.focused_row(window, cx),
            search,
            setup: "Checking…".into(),
            came: None,
            under: false,
            outside: Outside::look(app),
            _changes: watch,
            _read: read,
        }
    }
}

/// What some rows say about things outside the app. The answers take the system
/// or the disk a moment, so the page keeps them instead of asking on each draw.
#[derive(Clone, Copy)]
pub(super) struct Outside {
    /// The system acts on Ctrl+Space before Axio can see it.
    pub space_taken: bool,
    pub model: speech_model::Status,
    #[cfg(feature = "voice-local")]
    pub can_interrupt: bool,
}

impl Outside {
    fn look(app: &Axio) -> Self {
        Self {
            space_taken: app.space_taken(),
            model: app.speech.model.status(),
            #[cfg(feature = "voice-local")]
            can_interrupt: speech::interruption_available(),
        }
    }
}

/// Whether a press of Space or Return that `began` then was meant for the row
/// that has the keyboard. How long it lasts makes no difference.
fn meant(began: Instant, came: Option<Instant>) -> bool {
    came.is_none_or(|came| began.saturating_duration_since(came) >= question::READ)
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

    pub fn settings_open(&self) -> bool {
        self.picker.is_none() && self.settings_page().is_some()
    }

    /// For Commands without the page, this looks once for their whole list.
    pub(super) fn outside(&self) -> Outside {
        let mut known = match self.settings_page() {
            Some(state) => state.outside,
            None => Outside::look(self),
        };
        // This only reads how much has arrived so far.
        if matches!(known.model, speech_model::Status::Arriving(_)) {
            known.model = self.speech.model.status();
        }
        known
    }

    /// Something outside the app may have changed.
    pub(crate) fn look_outside(&mut self) {
        let now = self.settings_page().map(|_| Outside::look(self));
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
        let state = self.settings_page().filter(|state| !state.under);
        let began = question::tapped_at(cx);
        began
            .zip(state)
            .is_some_and(|(began, state)| meant(began, state.came))
    }

    /// Whatever was over the page gives the keyboard back to where it was, and
    /// the key that closed it can come once more.
    pub(crate) fn watch_settings(&mut self, window: &Window) {
        let under = self.picker.is_some() || self.decision_pending(window);
        if let Some(Open {
            page: Page::Settings(state),
            ..
        }) = &mut self.page
            && std::mem::replace(&mut state.under, under)
            && !under
        {
            state.came = Some(Instant::now());
        }
    }

    /// A key that is down when the window comes to the front was not pressed
    /// on a setting, but X11 doesn't mark its repeats.
    pub(crate) fn settings_start_again(&mut self, cx: &mut Context<Self>) {
        self.look_outside();
        if let Some(Open {
            page: Page::Settings(state),
            ..
        }) = &mut self.page
        {
            state.came = Some(Instant::now());
            question::wait_for_press(cx);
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
        }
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
        cx.notify();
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
        state.came = Some(Instant::now());
        state.search.set("", SEARCH, 0, "", cx);
        list.scroll.set_offset(Default::default());
        window.focus(&list.focus, cx);
        cx.notify();
    }

    pub(super) fn focus_settings_results(
        &mut self,
        by_return: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picker.is_some() {
            return;
        }
        let sections = self.setting_sections();
        let Some(Open {
            page: Page::Settings(state),
            list,
            ..
        }) = &mut self.page
        else {
            return;
        };
        let query = state.search.text();
        if let Some(id) = sections
            .iter()
            .find_map(|s| s.results(state.section, &query).first().map(|row| row.id()))
        {
            state.came = by_return.then(Instant::now);
            list.focus_row(id);
            window.focus(&list.focus, cx);
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_press_counts_from_when_it_went_down() {
        let came = Instant::now();
        for (began, counts) in [(0, false), (500, false), (699, false), (700, true)] {
            let began = came + Duration::from_millis(began);
            assert_eq!(meant(began, Some(came)), counts);
            assert!(meant(began, None));
        }
        let before = came.checked_sub(Duration::from_millis(5)).unwrap_or(came);
        assert!(!meant(before, Some(came)));
    }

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
