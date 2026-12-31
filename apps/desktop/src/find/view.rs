//! The bars of Find and Replace, above what they look through.
use super::*;
use crate::Command;
use crate::theme::*;
use crate::ui::{Icon, button, muted, named_button, row, tip};
use gpui::{Div, FontWeight, Pixels, Role, Toggled, div};

// Both bars are one group for Tab. Their buttons have the index 0.
const FIND_FIRST: isize = -2;
const REPLACE_NEXT: isize = -1;

impl Axio {
    /// Moves the keyboard to the next control of the bars and from the last one
    /// to Find. Does nothing if it is somewhere else.
    pub fn step_in_find(&self, forward: bool, window: &mut Window, cx: &mut App) -> bool {
        let inside = |window: &Window| {
            let places = window.context_stack();
            places.iter().any(|place| place.contains("FindControls"))
        };
        if !inside(window) {
            return false;
        }
        let first = self.find.field.view.focus_handle(cx);
        if forward {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
        if inside(window) {
            return true;
        }
        // Past either end it goes on at the other one.
        window.focus(&first, cx);
        if forward {
            return true;
        }
        let mut last = first.clone();
        loop {
            window.focus_next(cx);
            match window.focused(cx) {
                Some(next) if inside(window) && next != first => last = next,
                _ => break,
            }
        }
        window.focus(&last, cx);
        true
    }

    /// `area` is the width of the page and `height` that of a bar.
    pub fn find_bar(&self, area: Pixels, height: Pixels, cx: &mut Context<Self>) -> Option<Div> {
        let surface = self.finds_in()?;
        let p = self.project();
        let scale = self.text_size.factor();
        let name = match surface {
            Surface::Document if p.review => "Review",
            Surface::Document => "File",
            Surface::Terminal => "Output",
            _ if self.find_pages().is_some() && self.find.pages.indexed() => "All pages",
            _ if self.find_pages().is_some() => "This page",
            _ => "Conversation",
        };
        let document = surface == Surface::Document;
        let short = area < px(if document { 770. } else { 560. }) * scale;
        let tight = document && area < px(430.) * scale;
        let controls = row()
            .h(height)
            .flex_shrink_0()
            .px(px(if tight { 6. } else { 10. }))
            .gap(px(if tight { 3. } else { 6. }))
            .bg(SURFACE_RAISED)
            .tab_group()
            .key_context(if document {
                "FindControls DocumentFind"
            } else {
                "FindControls"
            })
            .when(!tight, |r| r.child(muted(name)))
            .child(
                div()
                    .key_context(if surface == Surface::Terminal {
                        "FindBar TerminalFind"
                    } else {
                        "FindBar"
                    })
                    .tab_group()
                    .tab_index(FIND_FIRST)
                    .flex_1()
                    .min_w_0()
                    .h(px(30.))
                    .child(self.find.field.view.clone()),
            )
            .when(document, |r| filters(r, self.find.options, short, cx))
            .child(
                muted(if tight {
                    self.find.count.replace(" of ", "/")
                } else {
                    self.find.count.clone()
                })
                .id("find-count")
                .role(Role::Status)
                .aria_label(self.find.count.clone())
                .flex_shrink_0(),
            )
            .when(
                document && !p.review && self.find.replacement.is_none(),
                |s| {
                    s.child(
                        named_button(
                            "show-replace",
                            "",
                            "Find and replace in file",
                            Icon::Pen,
                            Command::Find(super::Command::ShowReplace),
                            cx,
                        )
                        .when(tight, |b| b.px(px(3.))),
                    )
                },
            )
            .child(
                named_button(
                    "find-prev",
                    if short { "" } else { "Previous" },
                    "Previous match",
                    Icon::Up,
                    Command::Find(super::Command::Previous),
                    cx,
                )
                .when(tight, |b| b.px(px(3.))),
            )
            .child(
                named_button(
                    "find-next",
                    if short { "" } else { "Next" },
                    "Next match",
                    Icon::Down,
                    Command::Find(super::Command::Next),
                    cx,
                )
                .when(tight, |b| b.px(px(3.))),
            )
            .child(
                named_button(
                    "find-close",
                    if short { "" } else { "Done" },
                    "Close Find",
                    Icon::Close,
                    Command::Find(super::Command::Close),
                    cx,
                )
                .when(tight, |b| b.px(px(3.))),
            );
        #[cfg(feature = "navigation-trial")]
        let controls = controls.when(document, |r| {
            r.on_children_prepainted(move |items, w, _| {
                runner::measure_find(items, usize::from(!tight), w)
            })
        });
        Some(controls)
    }

    pub fn replace_bar(&self, height: Pixels, cx: &mut Context<Self>) -> Option<Div> {
        self.finds_in()?;
        let field = self.find.replacement.as_ref()?;
        Some(
            row()
                .h(height)
                .flex_shrink_0()
                .px(px(10.))
                .gap(px(6.))
                .bg(SURFACE_RAISED)
                .tab_group()
                .key_context("FindControls DocumentFind")
                .child(
                    div()
                        .key_context("ReplaceBar")
                        .tab_group()
                        .tab_index(REPLACE_NEXT)
                        .flex_1()
                        .min_w_0()
                        .h(px(30.))
                        .child(field.view.clone()),
                )
                .child(named_button(
                    "replace",
                    "Replace",
                    "Replace",
                    Icon::Pen,
                    Command::Find(super::Command::ReplaceOne),
                    cx,
                ))
                .child(button(
                    "replace-all",
                    "Replace all",
                    Icon::Pen,
                    Command::Find(super::Command::ReplaceAll),
                    cx,
                )),
        )
    }
}

/// The switches for case and whole words.
pub fn filters(r: Div, options: Options, short: bool, cx: &mut Context<Axio>) -> Div {
    let on = |active| {
        if active {
            Toggled::True
        } else {
            Toggled::False
        }
    };
    let toggle = |id: &'static str,
                  label,
                  title: &'static str,
                  active,
                  cmd: Command,
                  cx: &mut Context<Axio>| {
        tip(button(id, label, None, cmd.clone(), cx), title, &cmd, cx)
            .aria_toggled(on(active))
            .px(px(5.))
            .when(active, |b| {
                b.bg(SURFACE_SELECTED)
                    .underline()
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
    };

    r.child(toggle(
        "match-case",
        if short { "Aa" } else { "Match case" },
        "Match case",
        options.match_case,
        Command::Find(super::Command::MatchCase),
        cx,
    ))
    .child(toggle(
        "whole-word",
        if short { "Word" } else { "Whole word" },
        "Whole word",
        options.whole_word,
        Command::Find(super::Command::WholeWord),
        cx,
    ))
}
