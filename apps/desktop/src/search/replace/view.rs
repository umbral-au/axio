//! The lines that a replacement would change, before anything does.
use super::*;
use crate::theme::*;
use crate::ui::{
    Icon, PRIMARY, button, button_in, column, muted, named_button, only_to_front, row,
};
use gpui::{Div, FontWeight, Role, Toggled, div};

impl Axio {
    pub(crate) fn project_replace_panel(
        &self,
        picker: &Picker,
        panel: &Panel,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut rows = column()
            .id("replacement-rows")
            .track_scroll(&picker.scroll)
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(3.))
            .p(px(5.))
            .rounded(px(9.))
            .bg(SURFACE_SUNKEN);
        for (n, line) in panel.rows.iter().enumerate() {
            let entry = &picker.entries[n];
            let cmd = entry.command.clone();
            let diff = |sign: &'static str, text: &str, color| {
                row()
                    .gap(px(8.))
                    .text_color(if line.included { color } else { TEXT_MUTED })
                    .child(sign)
                    .child(div().min_w_0().truncate().child(text.to_owned()))
            };
            rows = rows.child(
                column()
                    .id(("replace-line", n))
                    .flex_shrink_0()
                    .px(px(10.))
                    .py(px(6.))
                    .gap(px(3.))
                    .rounded(px(6.))
                    .role(Role::Button)
                    .aria_label(entry.label.clone())
                    .aria_toggled(if line.included {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .aria_selected(picker.selected == n)
                    .when(picker.selected == n, |s| s.bg(SURFACE_SELECTED))
                    .when(!panel.confirming(), |s| {
                        s.capture_any_mouse_down(only_to_front)
                            .cursor_pointer()
                            .hover(|s| s.bg(SURFACE_HOVER))
                            .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
                            .on_click(cx.listener(move |app, _, w, cx| app.act(cmd.clone(), w, cx)))
                    })
                    .child(
                        row()
                            .gap(px(7.))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(line.path.clone()),
                            )
                            .child(muted(if line.included {
                                "✓ Included"
                            } else {
                                "Excluded"
                            })),
                    )
                    .child(diff("−", &line.before, STATUS_DANGER_FG))
                    .child(diff("+", &line.after, STATUS_SUCCESS_FG)),
            );
        }
        let (toggle, all) = panel.toggle_all();
        let empty = self.field.text().is_empty();
        let helper = if panel.confirming() {
            if empty {
                "Delete matches from unsaved buffers?"
            } else {
                "Edits stay unsaved."
            }
        } else if empty {
            "Empty text deletes matches."
        } else {
            "↵  Include or exclude a file"
        };
        let submit = if let Some(cmd) = panel.apply() {
            button_in(
                PRIMARY,
                "apply-project",
                if empty {
                    "Delete matches ↵"
                } else {
                    "Apply edits ↵"
                },
                None,
                cmd,
                cx,
            )
        } else {
            let review = panel.review();
            button_in(PRIMARY, "review-project", "Review", None, review, cx)
                .child(keys::hint("⌘↵", "Ctrl+Enter"))
        };
        let footer = row()
            .gap(px(8.))
            .flex_shrink_0()
            .child(
                muted(panel.error.unwrap_or(helper))
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .when(empty || panel.error.is_some(), |m| {
                        m.text_color(STATUS_WARNING_FG)
                    }),
            )
            .when(!panel.confirming(), |s| {
                let toggle = button("toggle-replacements", toggle, None, all, cx);
                s.child(toggle.capture_any_mouse_down(only_to_front))
            })
            .when(panel.confirming(), |s| {
                s.child(named_button(
                    "change-replacement",
                    "Back",
                    "Back",
                    None,
                    Command::CancelField,
                    cx,
                ))
            })
            .child(
                submit
                    .capture_any_mouse_down(only_to_front)
                    .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default()),
            );
        #[cfg(feature = "navigation-trial")]
        let footer = footer.on_children_prepainted(runner::replace_controls);
        column().flex_1().items_center().p(px(18.)).child(
            column()
                .w_full()
                .max_w(px(670.))
                .max_h(px(520.))
                .min_h_0()
                .gap(px(9.))
                .child(
                    row()
                        .gap(px(8.))
                        .flex_shrink_0()
                        .child(button("back-to-find", "Find", Icon::Back, panel.back(), cx))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("Replace “{}”", panel.query())),
                        )
                        .child(div().flex_1())
                        .child(muted(panel.summary()).flex_shrink_0())
                        .child(named_button(
                            "close-preview",
                            "",
                            "Cancel replacement",
                            Icon::Close,
                            Command::Close,
                            cx,
                        )),
                )
                .child(
                    row()
                        .gap(px(10.))
                        .px(px(10.))
                        .h(px(44.))
                        .flex_shrink_0()
                        .border_2()
                        .border_color(FOCUS_RING)
                        .rounded(px(9.))
                        .bg(SURFACE_INPUT)
                        .child(muted("With"))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h(px(32.))
                                .key_context("Picker ProjectReplace")
                                .child(self.field.view.clone()),
                        ),
                )
                .when_some(panel.warning(picker.partial), |s, warning| {
                    s.child(
                        muted(warning)
                            .truncate()
                            .text_color(STATUS_WARNING_FG)
                            .flex_shrink_0(),
                    )
                })
                .child(rows)
                .child(footer),
        )
    }
}
