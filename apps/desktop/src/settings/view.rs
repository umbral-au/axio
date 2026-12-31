//! Narrow windows put sections above the results and values below their labels.
use super::{
    Command, SettingsPage,
    list::{Form, Row, Section, Step},
    page::{OPEN_PROJECT, SEARCH},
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

/// How much is left of a control that does nothing now.
const GREYED: f32 = 0.45;

/// Its place and its fill both say whether it is on.
fn switch(on: bool) -> Div {
    let (track, edge, knob) = if on {
        (ACTION_PRIMARY, ACTION_PRIMARY, ACTION_PRIMARY_TEXT)
    } else {
        (SURFACE_RAISED, BORDER_STRONG, TEXT_MUTED)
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

/// The value of a row, or a word beside a switch.
fn value(text: &str) -> Div {
    div()
        .min_w_0()
        .text_size(type_size(12.))
        .line_height(type_size(17.))
        .child(text.to_owned())
}

/// What shows that a press changes the value here, or that it leads elsewhere.
fn control(setting: &Row) -> Div {
    let control = row().gap(px(6.)).flex_shrink_0();
    let control = match (setting.form(), setting.on) {
        (Form::Switch, Some(on)) => control
            .gap(px(9.))
            .children(setting.words().map(value))
            .child(switch(on)),
        (form, _) => control
            .rounded(px(7.))
            .bg(SURFACE_RAISED)
            .px(px(9.))
            .py(px(5.))
            .child(value(&setting.value))
            .when(form == Form::Door, |s| s.child(icon(Icon::Right))),
    };
    control.when(!setting.enabled, |s| s.opacity(GREYED))
}

/// What the row is about, and its control at the end or, if `stacked`, below.
fn line(title: &str, note: &'static str, enabled: bool, stacked: bool, control: Div) -> Div {
    let words = column()
        .gap(px(3.))
        .when(!stacked, |s| s.flex_1())
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_size(type_size(13.))
                .line_height(type_size(18.))
                .when(!enabled, |s| s.text_color(TEXT_MUTED))
                .child(title.to_owned()),
        )
        .child(muted(note).line_height(type_size(17.)));
    let body = if stacked {
        column().items_start().gap(px(7.))
    } else {
        row().gap(px(14.))
    };
    body.w_full()
        .px(px(8.))
        .py(px(11.))
        .border_b_1()
        .border_color(BORDER_SUBTLE)
        .child(words)
        .child(control)
}

/// Runs the command of a row, or of a button in one.
fn pressed(entry: Stateful<Div>, setting: &Row, cx: &mut Context<Axio>) -> Stateful<Div> {
    let (cmd, enabled) = (setting.command.clone(), setting.enabled);
    let step = setting.step().map(|(_, step)| step);
    // Whoever goes step by step presses the same button again at once, also
    // while larger text moves it a little.
    let again = matches!(step, Some(Step::Less | Step::More));
    entry
        .focusable()
        .tab_stop(true)
        .flex_shrink_0()
        .border_2()
        .border_color(CLEAR)
        .rounded(px(7.))
        .focus_visible(|s| s.border_color(FOCUS_RING))
        .when(enabled, |s| s.cursor_pointer())
        .capture_any_mouse_down(only_to_front)
        .capture_any_mouse_down(cx.listener(move |app, _, _, cx| {
            if !again && !app.settings_settled() {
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
                    || (!event.is_keyboard() && !again && !app.settings_settled())
                    // Quick clicks go on with minus or plus before they get here.
                    || event.click_count() > 1
                {
                    return;
                }
                app.press_setting(cmd.clone(), window, cx);
                if step.is_some() {
                    app.stepped(&cmd, !event.is_keyboard(), window, cx);
                }
            }),
        )
}

fn setting_row(setting: &Row, stacked: bool, cx: &mut Context<Axio>) -> Stateful<Div> {
    let control = control(setting)
        .when(!stacked, |s| s.max_w(gpui::relative(0.44)))
        .when(stacked, |s| s.max_w_full());
    let entry = column();
    #[cfg(feature = "navigation-trial")]
    let entry = entry.on_children_prepainted(runner::watch(setting.id().into()));
    let entry = entry
        .id(setting.id())
        .role(setting.form().role())
        .aria_label(setting.spoken())
        .when_some(setting.on, |s, on| {
            s.aria_toggled(if on { Toggled::True } else { Toggled::False })
        })
        .w_full()
        .min_h(px(44.))
        .when(setting.enabled, |s| s.hover(|s| s.bg(SURFACE_HOVER)));
    let (title, enabled) = (setting.title(), setting.enabled);
    pressed(entry, setting, cx).child(line(title, setting.note, enabled, stacked, control))
}

fn step_button(setting: &Row, step: Step, cx: &mut Context<Axio>) -> Stateful<Div> {
    let sign = match step {
        Step::Less => "−",
        Step::More => "+",
        Step::Back if matches!(setting.command, crate::Command::DefaultText) => "Back to 100%",
        Step::Back => "Automatic",
    };
    let heard = if setting.enabled {
        setting.spoken()
    } else {
        format!("{} · at its limit", setting.spoken())
    };
    let button = row();
    #[cfg(feature = "navigation-trial")]
    let button = button.on_children_prepainted(runner::watch(setting.id().into()));
    let button = button
        .id(setting.id())
        .role(Role::Button)
        .aria_label(heard)
        .justify_center()
        .h(type_size(30.))
        .min_w(type_size(32.))
        .bg(SURFACE_RAISED)
        .map(|s| match step {
            Step::Back => s.px(px(7.)).text_size(type_size(12.)),
            Step::Less | Step::More => s.text_size(type_size(16.)),
        })
        .when(setting.enabled, |s| s.hover(|s| s.bg(SURFACE_ACTIVE)))
        .child(
            div()
                .when(!setting.enabled, |s| s.opacity(GREYED))
                .child(sign),
        );
    #[cfg(feature = "navigation-trial")]
    let button = button.child(runner::whole(setting.id().into()));
    pressed(button, setting, cx)
}

/// One row for a value that several commands change. The button that leads back
/// to the first value comes and goes, and never moves the two others by that.
fn value_row(
    items: &mut browse::Rows,
    title: &'static str,
    settings: &[Row],
    stacked: bool,
    cx: &mut Context<Axio>,
) {
    let note = match title {
        "Text size" => "Make the text in this window larger or smaller.",
        "Sidebar width" => "Give the list of projects and chats more room, or the chat.",
        _ => "Give the terminal more room, or the chat.",
    };
    let mut buttons = Vec::new();
    for step in [Step::Less, Step::More, Step::Back] {
        let own = |it: &&Row| it.step() == Some((title, step));
        if let Some(setting) = settings.iter().find(own) {
            buttons.push(step_button(setting, step, cx));
        }
    }
    let now = settings.first().map_or("", |it| &it.value).to_owned();
    items.group(buttons, move |buttons| {
        let mut buttons = buttons.into_iter();
        let (less, more, back) = (buttons.next(), buttons.next(), buttons.next());
        let shown = value(&now).min_w(type_size(62.)).text_center();
        let steps = row().gap(px(5.)).children(less).child(shown).children(more);
        let controls = row().gap(px(9.)).flex_shrink_0();
        // Below in a narrow window. The two others stay at the end of the line.
        let (back, below) = if stacked { (None, back) } else { (back, None) };
        let first = line(
            title,
            note,
            true,
            false,
            controls.children(back).child(steps),
        );
        column()
            .id(title)
            .role(Role::Group)
            .aria_label(format!("{title}. {note} {now}"))
            .flex_shrink_0()
            .w_full()
            // As wide as the edge of the other rows.
            .p(px(2.))
            .border_color(BORDER_SUBTLE)
            .map(|s| match below {
                Some(back) => s
                    .border_b_1()
                    .child(first.border_b_0().pb(px(2.)))
                    .child(row().justify_end().px(px(8.)).pb(px(9.)).child(back)),
                None => s.child(first),
            })
            .into_any_element()
    });
}

impl Axio {
    /// What changes this value now. One that is at its limit is greyed.
    fn value_buttons(&self, section: &Section, title: &str, window: &Window) -> Vec<Row> {
        let here = |it: &&Row| it.step().is_some_and(|(own, _)| own == title);
        let rows = section.rows.iter().filter(here).filter(|it| it.shown());
        rows.map(|it| Row {
            enabled: it.enabled && self.can_size(&it.command, window),
            ..it.clone()
        })
        .collect()
    }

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
                    let button = button(OPEN_PROJECT, "Open project", Icon::Folder, open, cx);
                    items.group(vec![button.bg(SURFACE_RAISED)], |button| {
                        let row = row().flex_shrink_0().px(px(2.)).py(px(4.));
                        row.children(button).into_any_element()
                    });
                    count += 1;
                }
            }
            let mut recent = false;
            let mut last = None;
            for setting in rows {
                if let Some((title, _)) = setting.step() {
                    if last.replace(title) != Some(title) {
                        let own = self.value_buttons(section, title, window);
                        value_row(&mut items, title, &own, stacked, cx);
                        count += 1;
                    }
                    continue;
                }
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
            .capture_any_mouse_down(cx.listener(Self::clicked_settings))
            .min_h_0()
            .min_w_0()
            .gap(px(if narrow { 8. } else { 18. }))
            .p(px(18.))
            .child(state.navigation(&sections, selected, narrow, covered, window, cx))
            .child(rows)
            .into_any_element()
    }
}
