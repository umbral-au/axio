use super::*;
use crate::activity::row::activity;
use crate::picker::{Beside, Look, Place};

/// The least room for what a list says. "Looking…" fits into it.
const SAYS: f32 = 60.;
/// The room for a number before the keys may stand beside it. The widest usual
/// one is "Showing 80 of 10000", 121 px on a Mac and 127 px in a wide font.
const NUMBER: f32 = 128.;

/// Whether the head of a list has room for the keys of the button that leads on.
/// They go before anything else. That doesn't depend on what the list says now,
/// so nothing in the head moves once its rows are there.
fn keys_fit(name: &str, other: &str, keys: &str, page: gpui::Pixels, window: &Window) -> bool {
    let name = words_width(name, 16., true, window);
    let number = type_size(NUMBER).to_pixels(window.rem_size());
    let keys = words_width(keys, 12., false, window);
    // The gaps between the four, the one before the keys and the cross.
    let rest = px(4. * 12. + 8. + 36.);
    name + number + button_width(other, 13., window) + keys + rest <= (page - px(36.)).min(px(640.))
}

/// The name of a list and what stands beside it. A number stands on a second
/// line, which nobody sees, before the name is cut.
fn named(name: String, beside: Beside, window: &Window) -> Div {
    let line = || row().h_full().min_w_0().max_w_full();
    let names = row();
    #[cfg(feature = "navigation-trial")]
    let names = names.on_children_prepainted(runner::watch_each(&["list-name", "list-count"]));
    let names = gives_way(1, names)
        .min_w(type_size(44.))
        .h(type_size(26.))
        .gap_x(px(12.))
        .child(
            line()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(type_size(16.))
                .child(div().min_w_0().truncate().child(name)),
        );
    let said = |text: String| {
        muted(text.clone())
            .id("list-count")
            .role(Role::Label)
            .aria_label(text)
    };
    match beside {
        Beside::Number(number) => names
            .flex_wrap()
            .content_start()
            .child(line().flex_shrink_0().child(said(number))),
        Beside::Words(words) if words.is_empty() => names,
        Beside::Words(words) => {
            let least = type_size(SAYS).to_pixels(window.rem_size());
            let least = least.min(words_width(&words, 12., false, window));
            names.child(gives_way(1, said(words)).min_w(least))
        }
    }
}

impl Axio {
    /// The keys that work while the field of a list has the keyboard.
    pub(crate) fn picker_keys(picker: &crate::picker::Picker) -> &'static str {
        picker.list().keys()
    }

    pub(crate) fn picker_title(&self, picker: &crate::picker::Picker) -> String {
        picker.list().title(self).into_owned()
    }

    pub(crate) fn picker_count(&self, picker: &crate::picker::Picker) -> Beside {
        let own = picker.list().count(picker, self);
        match picker.total {
            _ if matches!(
                picker.pending_open,
                Some((_, crate::picker::Pending::Replace))
            ) =>
            {
                Beside::Words("Preview when ready…".to_owned())
            }
            _ if picker.pending_open.is_some() => Beside::Words(picker.list().pending().to_owned()),
            _ if let Some(own) = &own => Beside::Words(own.to_string()),
            _ if picker.loading.is_some() => Beside::Words("Looking for files…".to_owned()),
            n if n > picker.matches.len()
                && picker.shown::<crate::picker::Commands>().is_some() =>
            {
                let shown = picker.matches.len();
                Beside::Number(if self.text_size.percent() > 100 {
                    format!("{shown} of {n}")
                } else {
                    format!("{shown} of {n} · Type to filter")
                })
            }
            n if n > picker.matches.len() => {
                Beside::Number(format!("Showing {} of {n}", picker.matches.len()))
            }
            0 => Beside::Words("No matches".into()),
            n => Beside::Number(format!("{} of {n}", picker.selected + 1)),
        }
    }

    pub(crate) fn picker_empty(&self, picker: &crate::picker::Picker) -> &'static str {
        picker.list().nothing(picker, self)
    }

    pub(super) fn picker_panel(
        &self,
        picker: &crate::picker::Picker,
        page: gpui::Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        picker.drawn();
        if let Some((note, _)) = picker.shown::<turns::Decline>() {
            return self.decline_panel(note, cx);
        }
        if let Some((panel, _)) = picker.shown::<search::replace::Panel>() {
            return self.project_replace_panel(picker, panel, cx);
        }
        let count = self.picker_count(picker);
        let list = picker.list();
        let returns = list.returns();
        let (select, enter) = picker.hints();
        let mut results = column()
            .id("picker-results")
            .track_scroll(&picker.scroll)
            .overflow_y_scroll()
            .gap(px(2.))
            .px(px(6.))
            .py(px(6.));
        if picker.matches.is_empty() && picker.loading.is_none() {
            results = results.child(muted(self.picker_empty(picker)).p(px(12.)));
        }
        let revision = self.field.revision();
        let commands = picker.shown::<crate::picker::Commands>().is_some();
        for (n, i) in picker.matches.iter().enumerate() {
            let e = &picker.entries[*i];
            let Look {
                folder: dir,
                title,
                hint,
            } = list.look(e);
            let chat = match e.command {
                Command::Chats(chats::Command::Show(i, n)) => Some(&self.projects[i].work.chats[n]),
                Command::Activity(crate::activity::Command::Returned(turn)) => {
                    crate::activity::turn_chat(&self.returned, turn)
                }
                _ => None,
            };
            let activity = chat.map(activity);
            let mut state = None;
            let mut heard = None;
            let hint = if let Some(row) = activity {
                state = row.state;
                if state.is_none() && row.detail.is_empty() {
                    e.hint.clone()
                } else {
                    heard = Some(format!("{}{}", e.label, row.heard));
                    row.detail
                }
            } else {
                hint.into_owned()
            };
            let selected = picker.selected == n;
            let own = selected.then(|| list.selected_hint()).flatten();
            let hint = own.unwrap_or(hint);
            let glyph = if commands {
                crate::picker::Commands::icon(&e.command)
            } else if returns.is_none() {
                None
            } else if list.value_field() {
                e.command
                    .of()
                    .map(|own| own.icon())
                    .filter(|icon| !matches!(icon, Icon::Search))
            } else {
                Some(e.command.of().map_or(Icon::Search, |own| own.icon()))
            };
            let cmd = e.command.clone();
            let stops = cmd.stops();
            // What ran can end while the mouse is down, and then another action
            // takes this place. It is another row, so the press does not count.
            let id = (if stops { "stop" } else { "pick" }, picker.id(*i));
            let entry = row();
            #[cfg(feature = "navigation-trial")]
            let entry = entry.on_children_prepainted(runner::watch(id.into()));
            let line = entry
                .id(id)
                .h(px(37.))
                .gap(px(9.))
                .px(px(10.))
                .flex_shrink_0()
                .rounded(px(7.))
                .role(if returns.is_some() {
                    Role::Button
                } else {
                    Role::Label
                })
                .aria_label(heard.unwrap_or_else(|| format!("{} {}", e.label, hint)))
                .aria_selected(selected)
                .when(selected, |s| s.bg(SURFACE_CHOSEN))
                .child(glyph.map_or_else(
                    || div().size(px(18.)).flex_shrink_0().into_any_element(),
                    |glyph| icon(glyph).into_any_element(),
                ))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(title.to_owned()),
                )
                .when(!dir.is_empty(), |s| {
                    s.child(
                        muted(dir.to_owned())
                            .min_w_0()
                            .max_w(px(210.))
                            .truncate()
                            .when(
                                matches!(
                                    &e.command,
                                    Command::Worktrees(
                                        worktrees::Command::Visit(_)
                                            | worktrees::Command::ReviewRemoval(_)
                                    )
                                ),
                                |s| s.text_ellipsis_start(),
                            ),
                    )
                })
                .child(div().flex_1())
                .children(state.map(parts::state_mark))
                .child(muted(hint).flex_shrink_0())
                .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
                .when(returns.is_some(), |s| {
                    s.when(!stops, |s| s.capture_any_mouse_down(only_to_front))
                        .cursor_pointer()
                        .when(!selected, |s| s.hover(|s| s.bg(SURFACE_POINTED)))
                        .when(selected, |s| s.child(muted("↵").text_color(STATUS_INFO_FG)))
                        .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                            // The first click of two can open this list
                            // under the pointer.
                            if event.click_count() > 1
                                || turns::stop::goes_on(event, cx)
                                || commands && event.is_keyboard() && !question::tapped(cx)
                            {
                                return;
                            }
                            if app.picker.is_some() && app.field.revision() == revision {
                                app.dismiss_for_zoom(&cmd, w, cx);
                                app.use_button(event, cmd.clone(), w, cx)
                            }
                        }))
                });
            // Each row scrolls with its heading as a single child.
            results = results.child(match list.above(picker, n) {
                Some(above) => above.child(line).into_any_element(),
                None => line.into_any_element(),
            });
        }
        results = results.children(list.above(picker, picker.matches.len()));
        let add = |place, to, cx: &mut Context<Self>| list.add(place, to, self, cx);
        let (other, shortcut, cmd) = if list.lists_files() {
            (
                "Commands",
                keys::hint("⇧⌘P", "Ctrl+Shift+P"),
                Command::Commands,
            )
        } else {
            (
                "Quick open",
                keys::hint("⌘P", "Ctrl+P"),
                Command::Files(files::Command::QuickOpen),
            )
        };
        let title = self.picker_title(picker);
        let keyed = keys_fit(&title, other, shortcut, page, window);
        list_room().child(
            list_box(640.)
                .max_h(list_height(list.height()))
                .gap(px(10.))
                .child(
                    row()
                        .flex_shrink_0()
                        .gap(px(12.))
                        .child(named(title, count, window))
                        .child(div().flex_1())
                        .map(|r| add(Place::Title, r, cx))
                        .when(self.index != 0 && list.leads_on(), |s| {
                            s.child(
                                gives_way(
                                    0,
                                    button(
                                        "mode",
                                        other,
                                        if list.lists_files() {
                                            Icon::Search
                                        } else {
                                            Icon::File
                                        },
                                        cmd,
                                        cx,
                                    ),
                                )
                                .when(keyed, |s| s.child(muted(shortcut).flex_shrink_0())),
                            )
                        })
                        .child(named_button(
                            "dismiss-picker",
                            "",
                            "Close picker",
                            Icon::Close,
                            Command::CancelField,
                            cx,
                        )),
                )
                .child(
                    row()
                        .gap(px(8.))
                        .px(px(10.))
                        .h(px(42.))
                        .flex_shrink_0()
                        .border_2()
                        .border_color(FOCUS_RING)
                        .rounded(px(9.))
                        .bg(SURFACE_INPUT)
                        .when(!list.value_field(), |s| s.child(icon(Icon::Search)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h(px(32.))
                                .key_context(Self::picker_keys(picker))
                                .child(self.field.view.clone()),
                        )
                        .map(|r| add(Place::Field, r, cx)),
                )
                .map(|s| add(Place::Note, s, cx))
                .child(
                    column()
                        .min_h_0()
                        .bg(SURFACE_RAISED)
                        .rounded(px(10.))
                        .border_1()
                        .border_color(BORDER_DEFAULT)
                        .child(results)
                        .child(
                            row()
                                .px(px(14.))
                                .h(px(36.))
                                .flex_shrink_0()
                                .gap(px(18.))
                                .border_t_1()
                                .border_color(BORDER_DEFAULT)
                                .when(select, |s| s.child(muted("↑ ↓  Select")))
                                .when_some(enter, |s, word| s.child(muted(word)))
                                .child(muted(if returns.is_some() {
                                    "Esc  Cancel"
                                } else {
                                    "Esc  Close"
                                }))
                                .child(div().flex_1())
                                .when(select || enter.is_some(), |s| add(Place::Foot, s, cx))
                                .when(picker.partial, |s| {
                                    s.child(muted("Partial list").text_color(STATUS_WARNING_FG))
                                }),
                        ),
                ),
        )
    }
}
