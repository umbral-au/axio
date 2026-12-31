//! What the scratchpad shows before a project is open, and how the message box
//! adapts to the window.
use super::*;
use crate::Command;
use crate::theme::*;
use crate::ui::{
    Icon, button, button_in, column, input, keys_tip, mark, muted, named_button, row, sidebar_width,
};
use gpui::{AnyElement, FontWeight, div};

impl Axio {
    pub(crate) fn draft(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.project();
        let start = self.index == 0
            && self
                .projects
                .iter()
                .skip(1)
                .all(|p| p.root.as_os_str().is_empty());
        let action = if self.index == 0 {
            let label = if p.chat().note.is_empty() {
                "Open project"
            } else {
                "Move draft to project…"
            };
            named_button(
                "choose",
                label,
                label,
                Icon::Folder,
                Command::Chats(chats::Command::Pick),
                cx,
            )
        } else {
            button(
                "show",
                keys::hint("Show in Finder", "Show project folder"),
                Icon::Reveal,
                Command::Chats(chats::Command::Reveal),
                cx,
            )
        };
        let text = div().w_full().h(px(88.)).child(self.editor.view.clone());
        let text = self.agent_prompt(text, false, cx);
        let actions = row()
            .px(px(5.))
            .pb(px(4.))
            .gap(px(8.))
            .child(action)
            .child(div().flex_1())
            .child(if p.chat().note.is_empty() {
                muted("Local draft").mr(px(10.)).into_any_element()
            } else {
                let save = Command::Files(files::Command::Save);
                let write = button_in(
                    PRIMARY,
                    "write",
                    "Save draft…",
                    Icon::Save,
                    save.clone(),
                    cx,
                );
                keys_tip(write, "Save draft…", &save, cx).into_any_element()
            });
        let actions = self.dictation_row(actions, px(editor::TEXT_LEFT), cx);
        column()
            .flex_1()
            .w_full()
            .items_center()
            .justify_center()
            .px(px(26.))
            .child(mark(48.))
            .child(
                div()
                    .text_size(type_size(28.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .mt(px(18.))
                    .mb(px(if start { 6. } else { 32. }))
                    .child(if self.index == 0 {
                        "What should we work on?"
                    } else {
                        "What’s the next change?"
                    }),
            )
            .when(start, |s| {
                let hint = muted("Open a project to let Axio work in it, or write a note here.")
                    .text_center()
                    .mb(px(20.));
                #[cfg(feature = "navigation-trial")]
                let hint = hint.on_children_prepainted(crate::runner::watch("start-hint".into()));
                s.child(hint)
            })
            .child(
                input(6., self.editor.focused(window, cx))
                    .w_full()
                    .max_w(px(728.))
                    .rounded(px(16.))
                    .gap(px(4.))
                    .child(text)
                    .child(actions),
            )
            .child(
                row()
                    .mt(px(14.))
                    .gap(px(8.))
                    .max_w_full()
                    .flex_wrap()
                    .justify_center()
                    .text_color(TEXT_SECONDARY)
                    .when(self.index == 0 && p.chat().note.is_empty(), |s| {
                        s.when_some(self.recent.first(), |s, e| {
                            let suffix = e
                                .path
                                .ancestors()
                                .skip(1)
                                .filter_map(|parent| e.path.strip_prefix(parent).ok())
                                .find(|suffix| {
                                    !self
                                        .recent
                                        .iter()
                                        .skip(1)
                                        .any(|other| other.path.ends_with(suffix))
                                })
                                .unwrap_or(&e.path);
                            let label = format!("Resume {}", suffix.display());
                            s.child(
                                button(
                                    "resume-project",
                                    label,
                                    Icon::History,
                                    Command::Chats(chats::Command::Resume(e.clone())),
                                    cx,
                                )
                                .min_w_0()
                                .max_w(px(252.))
                                .bg(SURFACE_TINT)
                                .aria_label(format!("Resume {}", e.path.display())),
                            )
                            .when(self.recent.len() > 1, |s| {
                                s.child(button(
                                    "all-recent",
                                    "All recent…",
                                    Icon::Folder,
                                    Command::Chats(chats::Command::RecentProjects),
                                    cx,
                                ))
                            })
                        })
                    })
                    .when(self.index == 0 && self.absent_projects() > 0, |s| {
                        s.child(button(
                            "reopen",
                            format!("Open again ({})", self.absent_projects()),
                            Icon::History,
                            Command::Chats(chats::Command::Reopen),
                            cx,
                        ))
                    })
                    .when(
                        self.index == 0 && self.place.is_none() && !self.place_unavailable,
                        |s| {
                            s.child(button(
                                "keep-place",
                                "Open where I left off…",
                                Icon::History,
                                Command::Settings(settings::Command::KeepPlace),
                                cx,
                            ))
                        },
                    )
                    .when(self.index == 0 && self.sample.is_some(), |s| {
                        s.child(button(
                            "try",
                            "Try Nocturne",
                            Icon::Moon,
                            Command::Sample,
                            cx,
                        ))
                    })
                    .when(self.index != 0, |s| {
                        s.child(muted("Pick a file in the sidebar to edit it."))
                    }),
            )
            .into_any_element()
    }

    /// Whether the prompt has little room beside it.
    pub(crate) fn narrow_prompt(&self, window: &Window) -> bool {
        let width = window.viewport_size().width;
        let sidebar = if self.layout.sidebar {
            sidebar_width(self.layout.sidebar_width, width)
        } else {
            px(0.)
        };
        self.project().dock.is_some() || width - sidebar < px(720.) * self.text_size.factor()
    }

    /// Whether a conversation with Axio is going on, which has its own button
    /// to end it and shows none to stop a turn.
    pub(crate) fn talking(&self) -> bool {
        #[cfg(feature = "voice-local")]
        {
            self.voice.hands_free.is_some()
        }
        #[cfg(not(feature = "voice-local"))]
        {
            false
        }
    }

    pub(crate) fn local_composer(&self) -> bool {
        #[cfg(feature = "voice-local")]
        {
            self.voice_controls
        }
        #[cfg(not(feature = "voice-local"))]
        {
            false
        }
    }
}
