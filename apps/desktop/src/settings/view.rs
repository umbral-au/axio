//! Narrow windows put sections above the results and values below their labels.
use super::{
    Command, SettingsPage,
    list::{Form, Row, Section},
    page::SEARCH,
};
use crate::{
    theme::*,
    ui::{Icon, browse, button, column, icon, muted, only_to_front, parts, row},
    *,
};
use gpui::{AnyElement, Div, FontWeight, Pixels, Role, Stateful, Toggled, div};

impl SettingsPage {
    pub(crate) fn search_box(&self, window: &Window, cx: &App) -> Div {
        let focused = self.search.focused(window, cx);
        // Only the Mac's own text view centres its line, and says what an empty
        // field is for.
        let above = if cfg!(axio_appkit) {
            px(0.)
        } else {
            ((px(32.) - px(20.) * (window.rem_size() / px(16.))) / 2.).max(px(0.))
        };
        let empty = !cfg!(axio_appkit) && self.search.text().is_empty();
        let word = div().absolute().top(above).left(px(editor::TEXT_LEFT));
        let field = div().size_full();
        #[cfg(feature = "navigation-trial")]
        let (word, field) = (
            word.on_children_prepainted(runner::watch(SEARCH.1.into())),
            field.on_children_prepainted(runner::watch("settings-search".into())),
        );
        let said = muted(SEARCH.1)
            .whitespace_nowrap()
            .text_size(type_size(14.))
            .line_height(type_size(20.));
        row()
            .w(px(286.))
            .h(px(36.))
            .px(px(8.))
            .gap(px(7.))
            .border_2()
            .border_color(if focused { FOCUS_RING } else { BORDER_STRONG })
            .rounded(px(8.))
            .bg(SURFACE_INPUT)
            .child(icon(Icon::Search))
            .child(
                div()
                    .key_context("SettingsSearch")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .relative()
                    .pt(above)
                    .when(empty, |s| s.child(word.child(said)))
                    .child(field.child(self.search.view.clone())),
            )
    }

    fn navigation(
        &self,
        sections: &[Section],
        selected: &str,
        narrow: bool,
        covered: bool,
        window: &mut Window,
        cx: &mut Context<Axio>,
    ) -> AnyElement {
        let mut items = browse::Rows::new(covered);
        for section in sections {
            let title = section.title;
            let active = title == selected;
            let command = crate::Command::Settings(Command::Section(title));
            let button = parts::segment(title, format!("{title} settings"), active, command, cx)
                .flex_none()
                .px(px(9.))
                .when(!narrow, |s| {
                    s.w_full().text_left().text_size(type_size(13.))
                });
            items.push(button, active);
        }
        let container = if narrow {
            parts::segments()
                .flex_wrap()
                .w_full()
                .max_h(gpui::relative(0.45))
        } else {
            column()
                .w(px(180.))
                .flex_shrink_0()
                .h_full()
                .gap(px(3.))
                .pr(px(12.))
                .border_r_1()
                .border_color(BORDER_SUBTLE)
        };
        let list = container
            .id("settings-sections")
            .role(Role::List)
            .aria_label("Settings sections")
            .overflow_y_scroll();
        items
            .render(list, &self.sections, window, cx)
            .into_any_element()
    }
}

fn heading(id: String, title: String) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(title.clone())
        .flex_shrink_0()
        .px(px(9.))
        .py(px(8.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(TEXT_SECONDARY)
        .child(title)
}

fn note(text: &'static str) -> Stateful<Div> {
    let note = muted(text);
    #[cfg(feature = "navigation-trial")]
    let note = note.on_children_prepainted(runner::watch(text.into()));
    note.id(text)
        .role(Role::Status)
        .aria_label(text)
        .flex_shrink_0()
        .px(px(9.))
        .py(px(4.))
}

/// Its place and its fill both say whether it is on.
fn switch(on: bool, enabled: bool) -> Div {
    let (track, edge, knob) = match (enabled, on) {
        (true, true) => (ACTION_PRIMARY, ACTION_PRIMARY, ACTION_PRIMARY_TEXT),
        (true, false) => (SURFACE_RAISED, BORDER_STRONG, TEXT_MUTED),
        (false, _) => (SURFACE_DISABLED, SURFACE_DISABLED, BORDER_STRONG),
    };
    row()
        .flex_shrink_0()
        .w(type_size(34.))
        .h(type_size(20.))
        .p(type_size(3.))
        .border_1()
        .border_color(edge)
        .rounded_full()
        .bg(track)
        .when(on, |s| s.justify_end())
        .child(div().h_full().w(type_size(12.)).rounded_full().bg(knob))
}

/// What shows that a press changes the value here, or that it leads elsewhere.
fn control(setting: &Row) -> Div {
    let enabled = setting.enabled;
    let words = |text: &str| {
        div()
            .min_w_0()
            .text_size(type_size(12.))
            .line_height(type_size(17.))
            .when(!enabled, |s| s.text_color(TEXT_MUTED))
            .child(text.to_owned())
    };
    let control = row().gap(px(6.)).flex_shrink_0();
    match (setting.form(), setting.on) {
        (Form::Switch, Some(on)) => control
            .gap(px(9.))
            .children(setting.words().map(words))
            .child(switch(on, enabled)),
        (form, _) => control
            .rounded(px(7.))
            .bg(if enabled {
                SURFACE_RAISED
            } else {
                SURFACE_DISABLED
            })
            .px(px(9.))
            .py(px(5.))
            .child(words(&setting.value))
            .when(form == Form::Door && enabled, |s| {
                s.child(icon(Icon::Right))
            }),
    }
}

fn setting_row(setting: &Row, stacked: bool, cx: &mut Context<Axio>) -> Stateful<Div> {
    let cmd = setting.command.clone();
    let enabled = setting.enabled;
    let value = control(setting)
        .when(!stacked, |s| s.max_w(gpui::relative(0.44)))
        .when(stacked, |s| s.max_w_full());
    let words = column()
        .gap(px(3.))
        .when(!stacked, |s| s.flex_1())
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_size(type_size(13.))
                .line_height(type_size(18.))
                .when(!enabled, |s| s.text_color(TEXT_MUTED))
                .child(setting.title().to_owned()),
        )
        .child(muted(setting.note).line_height(type_size(17.)));
    let body = if stacked {
        column().items_start().gap(px(7.))
    } else {
        row().gap(px(14.))
    };
    let entry = column();
    #[cfg(feature = "navigation-trial")]
    let entry = entry.on_children_prepainted(runner::watch(setting.id().into()));
    entry
        .id(setting.id())
        .role(setting.form().role())
        .aria_label(setting.spoken())
        .when_some(setting.on, |s, on| {
            s.aria_toggled(if on { Toggled::True } else { Toggled::False })
        })
        .focusable()
        .tab_stop(true)
        .flex_shrink_0()
        .w_full()
        .min_h(px(44.))
        .border_2()
        .border_color(CLEAR)
        .rounded(px(7.))
        .focus_visible(|s| s.border_color(FOCUS_RING))
        .when(enabled, |s| {
            s.cursor_pointer().hover(|s| s.bg(SURFACE_HOVER))
        })
        .child(
            body.w_full()
                .px(px(8.))
                .py(px(11.))
                .border_b_1()
                .border_color(BORDER_SUBTLE)
                .child(words)
                .child(value),
        )
        .capture_any_mouse_down(only_to_front)
        .capture_any_mouse_down(cx.listener(|app, _, _, cx| {
            if !app.settings_settled() {
                cx.stop_propagation();
            }
        }))
        // Holding Return while leaving search or Commands cannot press
        // the button that has just taken the keyboard.
        .capture_key_down(|event, window, _| {
            if event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                window.prevent_default();
            }
        })
        .on_click(
            cx.listener(move |app, event: &gpui::ClickEvent, window, cx| {
                if !enabled
                    || !app.settings_open()
                    || app.decision_pending(window)
                    || (event.is_keyboard() && !app.chose_a_setting(cx))
                    // The rows can have moved since the button went down.
                    || (!event.is_keyboard() && !app.settings_settled())
                    || (event.click_count() > 1
                        && !matches!(cmd, crate::Command::Wider | crate::Command::Narrower))
                {
                    return;
                }
                app.press_setting(cmd.clone(), window, cx);
            }),
        )
}

impl Axio {
    pub(crate) fn settings_view(
        &self,
        open: &page::Open,
        state: &SettingsPage,
        space: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let sections = self.setting_sections();
        let query = state.search.text();
        let searching = !query.trim().is_empty();
        let selected = if searching { "" } else { state.section };
        let narrow = space < px(700.);
        let width = space - px(if narrow { 36. } else { 234. });
        let stacked = width < px(420.) * self.text_size.factor();
        let covered = self.picker.is_some();
        let mut items = browse::Rows::new(covered);
        let mut count = 0;
        for section in &sections {
            let rows = section.results(selected, &query);
            if rows.is_empty() && selected != section.title {
                continue;
            }
            let title = section.scope.as_deref().unwrap_or(section.title);
            items.info(heading(format!("settings-{}", section.title), title.into()));
            if !searching && let Some(message) = section.message {
                items.info(note(message));
                if self.index == 0 {
                    let open = crate::Command::Chats(chats::Command::Pick);
                    let button =
                        button("open-from-settings", "Open project", Icon::Folder, open, cx);
                    items.info(row().px(px(2.)).py(px(4.)).child(button.bg(SURFACE_RAISED)));
                }
            }
            let mut recent = false;
            for setting in rows {
                if !recent
                    && matches!(
                        setting.command,
                        crate::Command::Chats(
                            chats::Command::Resume(_) | chats::Command::ForgetRecent(_)
                        )
                    )
                {
                    items.info(heading("settings-recent".into(), "Recent projects".into()));
                    recent = true;
                }
                items.push(setting_row(setting, stacked, cx), false);
                count += 1;
            }
        }
        if searching && count == 0 {
            items.info(note(
                "No settings found. Try a shorter search or clear the field.",
            ));
        }
        let list = column()
            .id("settings-rows")
            .role(Role::List)
            .aria_label(if count == 1 {
                "Settings, 1 result".into()
            } else {
                format!("Settings, {count} results")
            })
            .flex_1()
            .w_full()
            .max_w(px(760.))
            .overflow_y_scroll();
        let on_row = open.list.focus.contains_focused(window, cx);
        let rows = items.render(list, &open.list, window, cx);
        // Its row is gone.
        if on_row && state.search.focused(window, cx) {
            self.focus_settings_search(window, cx);
        }
        let body = if narrow {
            column()
        } else {
            div().flex().justify_center()
        };
        body.flex_1()
            .min_h_0()
            .min_w_0()
            .gap(px(if narrow { 8. } else { 18. }))
            .p(px(18.))
            .child(state.navigation(&sections, selected, narrow, covered, window, cx))
            .child(rows)
            .into_any_element()
    }
}
