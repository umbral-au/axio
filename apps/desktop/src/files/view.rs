use crate::*;
use gpui::{AnyElement, Div, FontWeight, div};
use theme::*;
use ui::{Icon, button, button_in, column, dot, muted, row};

pub(crate) fn tab_titles(tabs: &[String]) -> Vec<String> {
    // Project paths always use '/'. Count component suffixes once for the
    // entire strip, including the case of a root file with the same name.
    let mut counts = std::collections::HashMap::new();
    for path in tabs {
        for (i, _) in path.match_indices('/') {
            *counts.entry(&path[i + 1..]).or_insert(0) += 1;
        }
        *counts.entry(path.as_str()).or_insert(0) += 1;
    }
    tabs.iter()
        .map(|path| {
            path.rmatch_indices('/')
                .map(|(i, _)| &path[i + 1..])
                .find(|s| counts[s] == 1)
                .unwrap_or(path)
                .to_owned()
        })
        .collect()
}

impl Axio {
    fn file_tabs(&self, cx: &mut Context<Self>) -> Div {
        let p = self.project();
        let mut strip = row()
            .id("file-tabs")
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .track_scroll(&self.tabs_scroll)
            .gap(px(3.));
        for (i, (path, title)) in p.tabs.iter().zip(tab_titles(&p.tabs)).enumerate() {
            let current = Some(path) == p.active.as_ref();
            let dirty = p.buffers[path].dirty();
            let label = if dirty {
                format!("{path}, unsaved")
            } else {
                path.clone()
            };
            strip = strip.child(
                button(
                    ("file-tab", i),
                    title,
                    Icon::File,
                    Command::Files(files::Command::Open(path.clone())),
                    cx,
                )
                .max_w(px(174.))
                .aria_label(label)
                .aria_selected(current)
                .when(current, |s| {
                    s.bg(SURFACE_SELECTED).font_weight(FontWeight::MEDIUM)
                })
                .when(!current, |s| s.text_color(TEXT_SECONDARY))
                .when(dirty, |s| s.child(dot(STATUS_INFO_FG))),
            );
        }
        row()
            .h(px(40.))
            .flex_shrink_0()
            .gap(px(4.))
            .px(px(7.))
            .bg(SURFACE_PANEL)
            .child(strip)
            .child(
                button(
                    "close-file",
                    "Close file",
                    Icon::Close,
                    Command::Files(files::Command::Close),
                    cx,
                )
                .aria_label(format!(
                    "Close file {}",
                    p.active.as_deref().unwrap_or_default()
                )),
            )
    }

    pub(crate) fn file(
        &self,
        width: gpui::Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        macro_rules! line_action {
            ($key:ty, $action:ident) => {
                cx.listener(|app, _: &$key, window, cx| {
                    if let Some(target) = app.line_target() {
                        app.act(
                            Command::Files(files::Command::EditLines(
                                project::lines::Action::$action,
                                target,
                            )),
                            window,
                            cx,
                        );
                    } else {
                        cx.propagate();
                    }
                })
            };
        }
        let b = self.project().current().unwrap();
        let status = row();
        #[cfg(feature = "window-trial")]
        let status = status.on_children_prepainted(window_trial::editor::measure_status);
        let actions = row();
        #[cfg(feature = "window-trial")]
        let actions = actions.on_children_prepainted(window_trial::editor::measure_file_actions);
        // Leave room for the labels first. At higher zoom even the widest
        // button must fit without squeezing Save outside the pane.
        let show_icons = width >= px(184. + 210. * self.text_size.factor());
        let action = |id: &'static str, label: &'static str, glyph, cmd, cx: &mut Context<Self>| {
            button(id, label, show_icons.then_some(glyph), cmd, cx)
                .when(!show_icons, |s| s.px(px(4.)))
        };
        let info = if self.project().review {
            if b.dirty() {
                "Reviewing edits"
            } else {
                "No edits to review"
            }
        } else if b.dirty() {
            "Unsaved edits"
        } else {
            "Unmodified"
        };
        column()
            .flex_1()
            .w_full()
            .bg(SURFACE_SUNKEN)
            .when_some(b.conflict.as_ref(), |d, state| {
                d.child(
                    div()
                        .bg(STATUS_WARNING_BG)
                        .text_color(STATUS_WARNING_FG)
                        .px(px(12.))
                        .py(px(7.))
                        .flex_shrink_0()
                        .child(match state {
                            project::Conflict::Unavailable => {
                                "File unavailable. Save a copy to keep this buffer."
                            }
                            project::Conflict::Changed(_) if self.project().review => {
                                "Comparing with the changed file on disk."
                            }
                            project::Conflict::Changed(_) => {
                                "Changed on disk. Review, save a copy or reload."
                            }
                        })
                        .when(matches!(state, project::Conflict::Unavailable), |s| {
                            s.child(
                                button(
                                    "resolve-unavailable",
                                    "Resolve…",
                                    Icon::File,
                                    Command::Files(files::Command::ResolveUnavailable(
                                        self.index,
                                        self.project().active.clone().unwrap(),
                                    )),
                                    cx,
                                )
                                .aria_label("Recreate the missing file or discard this tab"),
                            )
                        })
                        .when(
                            !self.project().review
                                && b.dirty()
                                && b.recovered_base.is_none()
                                && matches!(state, project::Conflict::Changed(_)),
                            |s| {
                                s.child(
                                    button(
                                        "combine",
                                        "Combine separate edits",
                                        Icon::Diff,
                                        Command::Files(files::Command::CombineEdits(
                                            self.index,
                                            self.project().active.clone().unwrap(),
                                        )),
                                        cx,
                                    )
                                    .bg(SURFACE_INPUT)
                                    .aria_label(
                                        "Combine separate edits in the editor without saving",
                                    ),
                                )
                            },
                        ),
                )
            })
            .when(self.project().tabs.len() > 1, |d| {
                d.child(self.file_tabs(cx))
            })
            .children(self.results_bar(cx))
            .child(
                actions
                    .flex_wrap()
                    .min_h(px(48.))
                    .py(px(6.))
                    .px(px(7.))
                    .gap(px(3.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(BORDER_DEFAULT)
                    .child(if self.project().review {
                        action(
                            "edit",
                            "Edit",
                            Icon::Pen,
                            Command::Files(files::Command::Review),
                            cx,
                        )
                    } else {
                        action(
                            "review",
                            "Review",
                            Icon::Diff,
                            Command::Files(files::Command::Review),
                            cx,
                        )
                    })
                    .child(div().flex_1())
                    .child(action(
                        "reload-file",
                        "Reload",
                        Icon::Reload,
                        Command::Files(files::Command::Reload),
                        cx,
                    ))
                    .child(action(
                        "copy",
                        "Save copy…",
                        Icon::Copy,
                        Command::Files(files::Command::CopyTo),
                        cx,
                    ))
                    .when(b.dirty() && b.conflict.is_none(), |s| {
                        let glyph = show_icons.then_some(Icon::Save);
                        s.child(
                            button_in(
                                PRIMARY,
                                "save",
                                "Save",
                                glyph,
                                Command::Files(files::Command::Save),
                                cx,
                            )
                            .when(!show_icons, |s| s.px(px(4.))),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    // Tab indents a file being edited. A review is read-only,
                    // so there it moves focus like anywhere else.
                    .key_context(
                        match (
                            self.project().review,
                            self.find.surface == Some(find::Surface::Document),
                        ) {
                            (false, false) => "FileEditor",
                            (false, true) => "FileEditor DocumentFind",
                            (true, false) => "FileReview",
                            (true, true) => "FileReview DocumentFind",
                        },
                    )
                    .on_action(line_action!(MoveLinesUp, Up))
                    .on_action(line_action!(MoveLinesDown, Down))
                    .on_action(line_action!(DuplicateLines, Duplicate))
                    .on_action(line_action!(ToggleLineComment, Comment))
                    .border_2()
                    .border_color(if self.document.focused(window, cx) {
                        FOCUS_RING
                    } else {
                        CLEAR
                    })
                    .child(self.document.view.clone()),
            )
            .child(
                status
                    .flex_shrink_0()
                    .h(px(36.))
                    .border_t_1()
                    .border_color(BORDER_DEFAULT)
                    .px(px(18.))
                    .gap(px(8.))
                    .when(!show_icons, |s| s.px(px(8.)).gap(px(4.)))
                    .child(dot(if b.dirty() {
                        STATUS_INFO_FG
                    } else {
                        STATUS_NEUTRAL_FG
                    }))
                    .when(
                        !self.project().review && self.document.selection().is_some(),
                        |s| {
                            s.child(
                                button(
                                    "add-selection",
                                    "Add selection",
                                    Icon::Chat,
                                    Command::Prompt(prompt::Command::AddSelection),
                                    cx,
                                )
                                .aria_label("Add selected file text to the draft"),
                            )
                        },
                    )
                    .when(
                        self.project().review || self.document.selection().is_none(),
                        |s| s.child(muted(info).truncate()),
                    )
                    .child(div().flex_1())
                    .child({
                        let (line, column) = (self.document.line(), self.document.column());
                        let at = format!("Ln {line}, Col {column}");
                        let label = if show_icons {
                            at.clone()
                        } else {
                            format!("{line}:{column}")
                        };
                        if self.project().review {
                            muted(label).into_any_element()
                        } else {
                            button(
                                "go-to-line",
                                label,
                                show_icons.then_some(Icon::Location),
                                Command::Files(files::Command::GoToLine),
                                cx,
                            )
                            .aria_label(format!("Go to line and column, {at}"))
                            .text_size(type_size(12.))
                            .px(px(3.))
                            .into_any_element()
                        }
                    })
                    .child(muted("UTF-8")),
            )
            .into_any_element()
    }
}

#[test]
fn only_matching_filenames_need_their_distinguishing_parent_folders() {
    let mut tabs = [
        "readme",
        "α/src/main.rs",
        "β/src/main.rs",
        "lib/main.rs",
        "main.rs",
    ]
    .map(String::from)
    .to_vec();
    assert_eq!(
        tab_titles(&tabs),
        [
            "readme",
            "α/src/main.rs",
            "β/src/main.rs",
            "lib/main.rs",
            "main.rs"
        ]
    );
    tabs.remove(1);
    assert_eq!(
        tab_titles(&tabs),
        ["readme", "src/main.rs", "lib/main.rs", "main.rs"]
    );
    tabs.truncate(2);
    assert_eq!(tab_titles(&tabs), ["readme", "main.rs"]);
}
