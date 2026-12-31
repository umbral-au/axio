use super::*;
use crate::Command;
use crate::state::{self, State};
use crate::theme::*;
use crate::ui::{
    Icon, browse, button, button_in, button_width, column, dot, drag, icon, leaves_keyboard, mark,
    muted, named_button, project_label, row, tip, words_width,
};
use gpui::{AnyElement, Div, FontWeight, Role, Toggled, div, linear_color_stop, linear_gradient};
use ui::parts;

#[cfg(test)]
mod recent;

fn saved_rows<'a>(
    projects: &'a [Project],
    home: usize,
    query: &str,
    archived: bool,
    index: usize,
) -> (Vec<(usize, &'a saved::Saved)>, Option<String>) {
    let mut rows = group::saved(projects, home, query, archived, index);
    if archived || !query.is_empty() {
        return (rows, None);
    }
    let other = |&(i, chat): &(usize, &saved::Saved)| {
        let p = &projects[i];
        !p.is_pinned(chat)
            && p.left_open(chat).is_none()
            && p.waiting_follow_ups(Some(&chat.key)) == 0
    };
    // Keep the group's order within each part, even as further rows appear.
    rows.sort_by_key(other);
    if projects[home].history.full {
        return (rows, None);
    }
    let end = rows.partition_point(|row| !other(row)) + 5;
    let more = rows
        .get(end)
        .map(|(i, chat)| format!("saved-{i}-{}", chat.id))
        .or_else(|| {
            // Even an entire page can already be open or archived.
            group::members(projects, home).into_iter().find_map(|i| {
                projects[i]
                    .saved_page("")?
                    .offset_for(saved::Direction::Older)?;
                Some(page_row("Older chats", i))
            })
        });
    rows.truncate(end);
    (rows, more)
}

impl Axio {
    pub(crate) fn navigation(
        &self,
        width: gpui::Pixels,
        short: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let query = if self.input == Some(Field::Search) {
            self.field.text().trim().to_lowercase()
        } else {
            String::new()
        };
        // The keys go where the button would get wider than what the others leave:
        // the one that hides the sidebar, or the mark and the name.
        let shortcut = keys::hint("⇧⌘P", "Ctrl+Shift+P");
        let others = if short {
            px(2. * (2. + 7.) + 18.)
        } else {
            px(2. * 9. + 24. + 3. * 9.) + words_width("Axio", 19., true, window)
        };
        let room = width - px(6. + 2. * 12.) - others;
        let keys = button_width(shortcut, 12., window) <= room;
        let commands = button(
            "commands",
            if keys { shortcut } else { "" },
            Icon::Search,
            Command::Commands,
            cx,
        )
        .text_size(type_size(12.))
        .text_color(TEXT_SECONDARY)
        .bg(SURFACE_TINT);
        let commands = tip(commands, "Commands", &Command::Commands, cx);
        let mut top = column().gap(px(2.)).flex_shrink_0();
        let mut bar = row().h(px(48.)).flex_shrink_0().child(drag());
        let hide = leaves_keyboard(named_button(
            "hide",
            "",
            "Hide sidebar",
            Icon::Sidebar,
            Command::Sidebar,
            cx,
        ));
        if short {
            bar = bar.child(commands).child(hide);
            top = top.child(bar);
        } else {
            top = top.child(bar.child(hide)).child(
                row()
                    .px(px(9.))
                    .mb(px(13.))
                    .gap(px(9.))
                    .child(mark(24.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(type_size(19.))
                            .child("Axio"),
                    )
                    .child(div().flex_1())
                    .child(commands),
            );
        }
        if self.index != 0 {
            top = top.child(
                button(
                    "new",
                    "",
                    Icon::Note,
                    Command::Chats(chats::Command::New),
                    cx,
                )
                .bg(SURFACE_TINT)
                .aria_label("New chat")
                .child(with_keys("New chat", keys::hint("⌘N", "Ctrl+N"))),
            );
        }
        let open = if self.index == 0 && !self.project().chat().note.is_empty() {
            "Move draft…"
        } else {
            "Open project"
        };
        let pick = Command::Chats(chats::Command::Pick);
        top = top.child(
            button("open", "", Icon::Folder, pick, cx)
                .aria_label(open)
                .child(with_keys(open, keys::hint("⌘O", "Ctrl+O"))),
        );
        let reading = self
            .folders_here()
            .iter()
            .any(|&i| self.projects[i].history.loading);
        if let Some(field) = self.input {
            top = top.child(
                column()
                    .key_context("ChatField")
                    .mt(px(6.))
                    .gap(px(4.))
                    .child(
                        div()
                            .w_full()
                            .h(px(35.))
                            .p(px(1.))
                            .rounded(px(7.))
                            .border_2()
                            .border_color(FOCUS_RING)
                            .bg(SURFACE_INPUT)
                            .child(self.field.view.clone()),
                    )
                    .child(
                        row()
                            .flex_wrap()
                            .justify_end()
                            .child(named_button(
                                "cancel",
                                "Cancel",
                                "Cancel",
                                Icon::Close,
                                Command::CancelField,
                                cx,
                            ))
                            .when(
                                field == Field::Search
                                    && self.index != 0
                                    && !self.archived
                                    && !query.is_empty(),
                                |s| {
                                    if reading {
                                        s.child(muted("Reading…"))
                                    } else {
                                        s.child(
                                            leaves_keyboard(button(
                                                "search-saved",
                                                "Search saved",
                                                Icon::History,
                                                Command::Chats(chats::Command::SearchSaved),
                                                cx,
                                            ))
                                            .aria_label("Search saved prompts in this project"),
                                        )
                                    }
                                },
                            )
                            .when(field == Field::Rename, |s| {
                                s.child(button_in(
                                    PRIMARY,
                                    "rename-ok",
                                    if !self.project().chat().custom_title.is_empty()
                                        && self.field.text().trim().is_empty()
                                    {
                                        "Reset"
                                    } else {
                                        "Save"
                                    },
                                    Icon::Pen,
                                    Command::Chats(chats::Command::ApplyTitle),
                                    cx,
                                ))
                            }),
                    ),
            );
            // Outside the field's key context, so Return presses this button
            // instead of opening the first match.
            if field == Field::Search
                && self.index != 0
                && !self.archived
                && !query.is_empty()
                && !reading
            {
                top = top.child(
                    button(
                        "search-messages",
                        "Include saved replies",
                        Icon::Chat,
                        Command::Chats(chats::Command::SearchMessages),
                        cx,
                    )
                    .text_size(type_size(12.))
                    .text_color(TEXT_SECONDARY)
                    .aria_label("Search saved questions and replies in this project"),
                );
            }
        } else if self.projects.iter().any(|p| !p.root.as_os_str().is_empty()) {
            top = top.child(
                button(
                    "find",
                    "",
                    Icon::Search,
                    Command::Chats(chats::Command::Search),
                    cx,
                )
                .aria_label("Search chats")
                .child(with_keys("Search chats", keys::hint("⌘K", "Ctrl+K"))),
            );
        }
        if self.index != 0 && self.input.is_none() {
            top = top.child(
                button(
                    "quick-open",
                    "",
                    Icon::File,
                    Command::Files(files::Command::QuickOpen),
                    cx,
                )
                .aria_label("Quick open")
                .child(with_keys("Quick open", keys::hint("⌘P", "Ctrl+P"))),
            );
        }
        let states = state::tally(self.chats());
        // A list over the page leaves it on screen.
        let lists = self.lists_activity()
            || matches!(&self.page, Some(open) if matches!(open.page, crate::page::Page::Activity));
        let open = self.projects.iter().any(|p| !p.root.as_os_str().is_empty());
        if self.input.is_none() && (open || !self.returned.is_empty()) {
            top = top.child(
                named_button(
                    "activity",
                    "",
                    "Activity",
                    Icon::History,
                    Command::Activity(crate::activity::Command::List),
                    cx,
                )
                .aria_label(format!("Activity{}", counted(&states)))
                .aria_toggled(if lists { Toggled::True } else { Toggled::False })
                .when(lists, |s| s.bg(SURFACE_SELECTED))
                .map(|s| match states.into_iter().next() {
                    Some((label, state)) => s
                        .child(div().min_w_0().truncate().child("Activity"))
                        .child(div().flex_1())
                        .child(parts::marked(state, label)),
                    None => s.child(with_keys("Activity", keys::hint("⇧⌘A", "Ctrl+Shift+A"))),
                }),
            );
        }
        let scale = self.text_size.factor();
        let mut items = browse::Rows::default();
        let list = column()
            .id("project-browser")
            .flex_1()
            .overflow_y_scroll()
            .gap(px(2.));
        let mut found = false;
        let mut first_match = !self.archived && !query.is_empty();
        let shown = (self.index, self.project().selected);
        for home in group::homes(&self.projects) {
            let members = group::members(&self.projects, home);
            let member = || members.iter().map(|&i| &self.projects[i]);
            let here = members.contains(&self.index);
            let rows = group::rows(&self.projects, home, &query, self.archived, shown);
            let load_archives =
                self.archived && here && member().any(Project::has_archives) && query.is_empty();
            let (saved, more) = saved_rows(&self.projects, home, &query, self.archived, self.index);
            let full = self.projects[home].history.full;
            let controls = if query.is_empty() { full } else { here };
            let pages: Vec<_> = members
                .iter()
                .filter(|_| !self.archived && controls)
                .filter_map(|&i| Some((i, self.projects[i].saved_page(&query)?)))
                .collect();
            if (!query.is_empty() || self.archived)
                && rows.is_empty()
                && saved.is_empty()
                && !load_archives
                && !pages.iter().any(|(_, page)| page.paged())
            {
                continue;
            }
            found = true;
            let collapsed = self.projects[home].collapsed && query.is_empty() && !self.archived;
            // An expanded project's chats show their own.
            let states = if collapsed {
                let held = member().map(|p| p.waiting_follow_ups(None)).sum();
                project_states(member().flat_map(|p| &p.work.chats), held)
            } else {
                Vec::new()
            };
            items.push(
                button(
                    format!("project-{home}"),
                    project_label(&self.projects, home),
                    if collapsed { Icon::Folder } else { Icon::Down },
                    // On screen already, whichever chat of it: fold or unfold.
                    Command::Chats(chats::Command::Project(if here {
                        self.index
                    } else {
                        home
                    })),
                    cx,
                )
                .aria_label(format!(
                    "{} · {}{}",
                    project_label(&self.projects, home),
                    if collapsed { "collapsed" } else { "expanded" },
                    counted(&states)
                ))
                .aria_expanded(!collapsed)
                .mt(px(3.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(div().flex_1())
                .when_some(states.into_iter().next(), |r, (label, state)| {
                    r.child(parts::marked(state, label))
                })
                .when(
                    member().any(|p| p.buffers.values().any(project::Buffer::dirty)),
                    |s| s.child(dot(STATUS_INFO_FG)),
                ),
                collapsed && here,
            );
            if collapsed {
                continue;
            }
            let p = self.project();
            // Each folder has recovery copies of its own.
            let own = |label: &str| in_branch(label, group::branch(&self.projects, self.index));
            if here && !self.archived && query.is_empty() && (p.recoverable || p.drafts.is_some()) {
                let label = own(p.drafts.as_ref().map_or("Recover workspace…", |r| r.label));
                items.push(
                    named_button(
                        "project-recovery",
                        label.clone(),
                        format!("Draft recovery · {label} · Manage"),
                        Icon::History,
                        Command::Prompt(prompt::Command::DraftRecovery),
                        cx,
                    )
                    .ml(px(12.)),
                    false,
                );
            }
            if here && !self.archived && query.is_empty() && p.queues_found {
                items.push(
                    button(
                        "project-queues",
                        own("Recover follow-ups…"),
                        Icon::History,
                        Command::Prompt(prompt::Command::FollowUpRecovery),
                        cx,
                    )
                    .ml(px(12.)),
                    false,
                );
            }
            let names: Vec<_> = member().map(|p| chat_names(&p.work.chats)).collect();
            for (i, n) in rows {
                let p = &self.projects[i];
                let c = &p.work.chats[n];
                let branch = group::branch(&self.projects, i);
                let names = &names[members.iter().position(|&m| m == i).unwrap()];
                let mut states = state::all(c);
                // Archived chats only say whether they finished.
                states.retain(|state| !self.archived || state.word() == "Done");
                let title = c.label();
                let preview = p
                    .message_match(c, &query)
                    .map(saved::Match::summary)
                    .or_else(|| c.prompt_preview(&query));
                let selected = (i, n) == shown;
                // The macOS adapter drops the selected state of a button, so
                // the name carries it too.
                let mut heard = format!(
                    "{} {}{}{}",
                    if self.archived { "Restore" } else { "Open" },
                    in_branch(&names[n], branch),
                    state::spoken(&states),
                    if selected { " · selected" } else { "" }
                );
                if c.unread {
                    heard.push_str(" · unread");
                }
                if let Some(snippet) = &preview {
                    heard.push_str(" · ");
                    heard.push_str(snippet);
                }
                let mut r = row()
                    .id(format!("session-{i}-{n}"))
                    .h(row_height(branch.is_some() || preview.is_some(), scale))
                    .ml(px(12.))
                    .px(px(7.))
                    .border_2()
                    .border_color(CLEAR)
                    .gap(px(7.))
                    .flex_shrink_0()
                    .rounded(px(7.))
                    .role(Role::Button)
                    .tab_stop(true)
                    .focusable()
                    .aria_label(heard)
                    .aria_selected(selected)
                    .cursor_pointer()
                    .hover(|s| s.bg(SURFACE_HOVER))
                    .focus_visible(|s| s.border_color(FOCUS_RING))
                    .when(selected, |s| s.bg(here_mark(self.page.is_some())))
                    .when(c.unread && self.archived, |r| r.child(dot(STATUS_INFO_FG)))
                    .when(c.pinned, |r| r.child(icon(Icon::Pin)))
                    .when(!c.pinned, |r| r.child(icon(Icon::Chat)))
                    .child(
                        column()
                            .flex_1()
                            .child(div().min_w_0().truncate().child(title))
                            .children(second_line(branch, preview)),
                    )
                    .on_click(cx.listener(move |a, _, w, cx| {
                        a.act(Command::Chats(chats::Command::Show(i, n)), w, cx)
                    }));
                if first_match {
                    first_match = false;
                    r = r.child(muted("↵").text_color(STATUS_INFO_FG));
                }
                if self.archived {
                    r = r.child(muted("Restore"));
                } else if let Some(state) = state::shown(&states) {
                    r = r.child(parts::state_mark(state));
                }
                items.push(r, selected);
            }
            if !self.archived || load_archives || !saved.is_empty() {
                if query.is_empty() {
                    for &i in &members {
                        let refresh = full && self.index == i && !self.archived;
                        if let Some(label) = self.projects[i].history.list_label(refresh) {
                            let label = in_branch(label, group::branch(&self.projects, i));
                            items.push(
                                button(
                                    format!("history-{i}"),
                                    label,
                                    Icon::History,
                                    Command::Chats(chats::Command::LoadSaved(i)),
                                    cx,
                                )
                                .ml(px(10.))
                                .text_color(TEXT_SECONDARY)
                                .text_size(type_size(12.)),
                                false,
                            );
                        }
                    }
                }
                for (i, page) in pages {
                    use saved::Direction::*;
                    let branch = group::branch(&self.projects, i);
                    let named = |label: &str| in_branch(label, branch);
                    let paged = page.paged();
                    let replies = !page.matches.is_empty();
                    if paged || replies {
                        let mut heading = named(if replies {
                            "Questions and replies"
                        } else {
                            "Saved"
                        });
                        if paged {
                            heading.push_str(&format!(
                                " · {}–{}",
                                page.offset + 1,
                                page.offset + page.rows.len()
                            ));
                        }
                        items.info(muted(heading).truncate().ml(px(20.)).mt(px(6.)));
                    }
                    for (direction, label, icon) in [
                        (Newer, "Newer chats", Icon::Up),
                        (Older, "Older chats", Icon::Down),
                    ] {
                        if page.offset_for(direction).is_some() {
                            let page = Command::Chats(chats::Command::SavedPage(i, direction));
                            items.push(
                                button(page_row(label, i), named(label), icon, page, cx)
                                    .ml(px(10.))
                                    .aria_label(format!("{} · saved history", named(label))),
                                false,
                            );
                        }
                    }
                }
                for (i, chat) in saved {
                    let p = &self.projects[i];
                    let branch = group::branch(&self.projects, i);
                    let waiting = p.waiting_follow_ups(Some(&chat.key));
                    let left = p.left_open(chat);
                    let unread = left.is_some_and(|left| left.unread);
                    let ready = chat.state == "ready";
                    let states = if ready {
                        state::left(left.and_then(|left| left.state), unread, waiting)
                    } else {
                        Vec::new()
                    };
                    // What the file itself says, if nothing above it matters.
                    let file = chat.stands();
                    let state = state::shown(&states);
                    let label = p.saved_label(chat).to_owned();
                    let excerpt = p.saved_match(&chat.id, &query).map(saved::Match::summary);
                    let mut heard = format!(
                        "{}{}{}",
                        if self.archived {
                            "Restore "
                        } else if p.is_pinned(chat) {
                            "Pinned · "
                        } else {
                            ""
                        },
                        in_branch(&label, branch),
                        state::spoken(&states)
                    );
                    if state.is_none() {
                        heard.push_str(" · ");
                        heard.push_str(&file);
                    }
                    if unread {
                        heard.push_str(" · unread");
                    }
                    if let Some(excerpt) = &excerpt {
                        heard.push_str(" · ");
                        heard.push_str(excerpt);
                    }
                    items.push(
                        button(
                            format!("saved-{i}-{}", chat.id),
                            // Above a second line, the title is part of that column.
                            if branch.is_some() || excerpt.is_some() {
                                String::new()
                            } else {
                                label.clone()
                            },
                            if p.is_pinned(chat) {
                                Icon::Pin
                            } else {
                                Icon::Chat
                            },
                            Command::Chats(chats::Command::Restore(i, chat.id.clone())),
                            cx,
                        )
                        .aria_label(heard)
                        .ml(px(10.))
                        // Otherwise the mark of its state says so.
                        .when(unread && (self.archived || state.is_none()), |r| {
                            r.child(dot(STATUS_INFO_FG))
                        })
                        .map(|r| match second_line(branch, excerpt) {
                            None => r.child(div().flex_1()),
                            Some(line) => r.h(row_height(true, scale)).child(
                                column()
                                    .flex_1()
                                    .child(div().min_w_0().truncate().child(label))
                                    .child(line),
                            ),
                        })
                        .child(match state {
                            _ if self.archived && ready && waiting == 0 => {
                                muted("Restore").flex_shrink_0()
                            }
                            Some(state) => parts::state_mark(state),
                            None => muted(file).flex_shrink_0(),
                        }),
                        false,
                    );
                }
                if let Some(next) = more {
                    items.push(
                        button(
                            format!("more-{home}"),
                            "Show more",
                            Icon::Down,
                            Command::Chats(chats::Command::ShowMore(home, next)),
                            cx,
                        )
                        .aria_label(format!(
                            "Show more saved chats in {}",
                            project_label(&self.projects, home)
                        ))
                        .ml(px(10.)),
                        false,
                    );
                }
            }
        }
        if !found && (!query.is_empty() || self.archived) {
            items.info(
                muted(if self.archived {
                    "No archived chats"
                } else {
                    "No matching chats"
                })
                .ml(px(10.))
                .mt(px(10.)),
            );
        }
        if !found && query.is_empty() && !self.archived {
            items.info(muted("No projects open").ml(px(10.)).mt(px(4.)));
        }
        if query.is_empty()
            && !self.archived
            && self
                .sample
                .as_ref()
                .is_some_and(|path| !self.projects.iter().any(|p| p.root == *path))
        {
            items.push(
                button("example", "Nocturne", Icon::Moon, Command::Sample, cx)
                    .child(div().flex_1())
                    .child(muted("Sample")),
                false,
            );
        }
        column()
            .track_focus(&self.sidebar_focus)
            .w(width - px(6.))
            .h_full()
            .px(px(12.))
            .flex_shrink_0()
            .bg(fill())
            .child(top)
            .child(
                row()
                    .mt(if short { px(6.) } else { px(21.) })
                    .mb(px(5.))
                    .pl(px(9.))
                    .flex_shrink_0()
                    .child(
                        muted(if self.archived {
                            "Archived"
                        } else {
                            "Projects"
                        })
                        .font_weight(FontWeight::SEMIBOLD),
                    ),
            )
            .child(items.render(list, &self.chat_browser, window, cx))
            .child(
                column()
                    .border_t_1()
                    .border_color(BORDER_ON_TINT)
                    .py(if short { px(3.) } else { px(10.) })
                    .gap(px(4.))
                    .flex_shrink_0()
                    .when(
                        self.projects.iter().any(|p| !p.root.as_os_str().is_empty()),
                        |s| {
                            s.child(button(
                                "archived",
                                if self.archived {
                                    "Show active chats"
                                } else {
                                    "Archived chats"
                                },
                                Icon::Archive,
                                Command::Chats(chats::Command::Archived),
                                cx,
                            ))
                        },
                    )
                    .child(
                        row()
                            .child(
                                button(
                                    "scratch",
                                    "Scratchpad",
                                    Icon::Pen,
                                    Command::Chats(chats::Command::Project(0)),
                                    cx,
                                )
                                .when(self.index == 0, |s| s.aria_label("Scratchpad · selected"))
                                .aria_selected(self.index == 0)
                                .when(self.index == 0, |s| s.bg(here_mark(self.page.is_some())))
                                .when(self.projects[0].dirty(), |s| s.child(dot(STATUS_INFO_FG))),
                            )
                            .child(div().flex_1())
                            .child({
                                let open = Command::Settings(settings::Command::Open);
                                named_button("settings", "", "Settings", Icon::Settings, open, cx)
                                    .on_mouse_down(gpui::MouseButton::Left, |_, w, _| {
                                        w.prevent_default()
                                    })
                                    .aria_toggled(if self.settings_page().is_some() {
                                        Toggled::True
                                    } else {
                                        Toggled::False
                                    })
                                    .when(self.settings_page().is_some(), |s| {
                                        s.bg(SURFACE_SELECTED)
                                    })
                            }),
                    ),
            )
            .into_any_element()
    }
}

/// The name of a button with its keys at the other end. They go to a second line,
/// which nobody sees, before the name is cut.
fn with_keys(name: &'static str, keys: &'static str) -> Div {
    let line = || row().h_full().max_w_full();
    row()
        .flex_1()
        .min_w_0()
        .h(px(28.))
        .flex_wrap()
        .content_start()
        .gap_x(px(8.))
        .overflow_hidden()
        .child(line().child(div().min_w_0().truncate().child(name)))
        .child(line().ml_auto().flex_shrink_0().child(muted(keys)))
}

/// Below a page, the chat to which closing it leads back has only a quiet mark.
fn here_mark(below_a_page: bool) -> gpui::Rgba {
    if below_a_page {
        SURFACE_TINT
    } else {
        SURFACE_SELECTED
    }
}

pub(crate) fn fill() -> gpui::Background {
    linear_gradient(
        166.,
        linear_color_stop(SURFACE_SIDEBAR_START, 0.),
        linear_color_stop(SURFACE_SIDEBAR_END, 0.72),
    )
}

// A row with a second line grows with the text.
pub(crate) fn row_height(two_lines: bool, scale: f32) -> gpui::Pixels {
    px(if two_lines { 51. * scale.max(1.) } else { 32. })
}

// Where a chat works if that isn't the project's own folder, then the words a
// search found in it. The row's accessible name has the branch in full.
fn second_line(branch: Option<&str>, preview: Option<String>) -> Option<Div> {
    let Some(mut text) = preview else {
        return Some(muted(branch?.to_owned()).truncate());
    };
    if let Some(branch) = branch {
        text = format!("{} · {text}", group::short(branch, 16));
    }
    Some(muted(text).truncate().text_color(STATUS_INFO_FG))
}

fn in_branch(label: &str, branch: Option<&str>) -> String {
    match branch {
        Some(branch) => format!("{label} · {branch}"),
        None => label.to_owned(),
    }
}

// The row that turns a page of saved chats, so that focus can stay on it.
pub(crate) fn page_row(label: &str, project: usize) -> String {
    format!("{label}-{project}")
}

// What a collapsed project says for its chats. A chat counts once. The queued
// messages of all others count one by one, with those `held` for saved chats.
fn project_states<'a>(
    chats: impl IntoIterator<Item = &'a project::Chat> + Clone,
    held: usize,
) -> Vec<(String, State)> {
    let mut states = state::tally(chats.clone());
    let others = chats
        .into_iter()
        .filter(|c| !c.archived && state::counts_as(c).is_none());
    let queued = held + others.map(|c| c.follow_ups.len()).sum::<usize>();
    if queued > 0 {
        let state = State::Queued(queued);
        states.push((state.word(), state));
    }
    states
}

pub(crate) fn counted(states: &[(String, State)]) -> String {
    states
        .iter()
        .map(|(label, _)| format!(" · {label}"))
        .collect()
}

// Chats can share a title, so a number tells them apart when read aloud.
pub(crate) fn chat_names(chats: &[project::Chat]) -> Vec<String> {
    let names: Vec<_> = chats.iter().map(project::Chat::label).collect();
    let mut counts = std::collections::HashMap::new();
    let there = names.iter().zip(chats);
    for (title, _) in there.clone().filter(|(_, chat)| !chat.deleted) {
        counts.entry(title).or_insert((0, 0)).0 += 1;
    }
    there
        .map(|(title, chat)| match counts.get_mut(title) {
            Some((total, index)) if *total > 1 && !chat.deleted => {
                *index += 1;
                format!("{title} {index}")
            }
            _ => title.clone(),
        })
        .collect()
}

#[cfg(test)]
#[test]
fn chats_with_the_same_title_get_distinct_names() {
    let chat = |title: &str| project::Chat {
        data: crate::chats::ChatData {
            title: title.into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let chats = [chat(""), chat("Tide"), chat(""), chat("Notes")];
    let names = chat_names(&chats);
    assert_eq!(names, ["New chat 1", "Tide", "New chat 2", "Notes"]);
}

#[cfg(test)]
fn words(states: Vec<State>) -> Vec<String> {
    states.into_iter().map(State::word).collect()
}

#[cfg(test)]
fn labels(states: Vec<(String, State)>) -> Vec<String> {
    states.into_iter().map(|(label, _)| label).collect()
}

#[cfg(test)]
#[test]
fn a_chat_shows_a_new_problem_before_its_draft_and_never_the_queued_words() {
    let mut chat = project::Chat::default();
    assert!(state::all(&chat).is_empty());
    chat.note = "private follow-up".into();
    chat.queue().unwrap();
    assert_eq!(words(state::all(&chat)), ["1 queued"]);
    chat.note = "private draft".into();
    assert_eq!(words(state::all(&chat)), ["Draft", "1 queued"]);
    for (status, word) in [
        ("Incomplete reply", "Failed"),
        ("Finished with errors", "Errors"),
        ("Tool refused", "Blocked"),
        ("Stopped", "Stopped"),
        ("Complete", "Done"),
    ] {
        let mut answer = agent::Answer::default();
        answer.status = status;
        chat.agent.history = vec![answer];
        chat.unread = true;
        assert_eq!(words(state::all(&chat)), [word, "Draft", "1 queued"]);
        // Once it was seen, the user's own work comes first.
        chat.unread = false;
        assert_eq!(words(state::all(&chat)), ["Draft", "1 queued", word]);
    }
    assert_eq!(
        state::spoken(&state::all(&chat)),
        " · draft · 1 queued · done"
    );
}

#[cfg(all(test, unix))]
#[test]
fn a_collapsed_project_counts_reviews_first_then_running_and_queued() {
    let folder = project::fixture();
    // Each stands in for an engine until it is asked to stop.
    let agent = |events: &str| {
        let script = format!("printf %s \"$EVENTS\"; {}", agent::tests::awaiting("stop"));
        let mut cmd = agent::tests::stand_in(&folder, &script);
        cmd.env("EVENTS", events);
        let mut agent = agent::Agent::default();
        agent
            .start(cmd, agent::Mode::Review, String::new(), "check")
            .unwrap();
        agent
    };
    let review = "{\"type\":\"turn.started\",\"session\":\"one\",\"version\":1}\n\
        {\"type\":\"desktop.review\",\"request\":1,\"tool\":\"shell\",\"path\":\"\",\"preview\":\"ls\"}\n";
    let mut chats = [
        project::Chat {
            agent: agent(""),
            ..Default::default()
        },
        project::Chat::default(),
    ];
    assert_eq!(labels(project_states(&chats, 0)), ["1 running"]);
    for text in ["one", "two"] {
        chats[1].note = text.into();
        chats[1].queue().unwrap();
    }
    assert_eq!(labels(project_states(&chats, 0)), ["1 running", "2 queued"]);
    chats[1].agent = agent(review);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while chats[1].agent.pending_review().is_none() {
        assert!(std::time::Instant::now() < end, "no review arrived");
        chats[1].agent.pump();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(
        labels(project_states(&chats, 0)),
        ["1 needs you", "1 running"],
        "a chat that counts already counted again for its queue"
    );
    assert_eq!(
        labels(project_states(&chats, 3)),
        ["1 needs you", "1 running", "3 queued"]
    );
    assert_eq!(words(state::all(&chats[1])), ["Needs you", "2 queued"]);
    chats[1].archived = true;
    assert_eq!(labels(project_states(&chats, 0)), ["1 running"]);
}

#[test]
fn collapsed_projects_separate_unread_failures_from_other_replies() {
    let mut chats: Vec<_> = [
        "Incomplete reply",
        "Finished with errors",
        "Complete",
        "Stopped",
        "Tool refused",
    ]
    .into_iter()
    .map(|status| {
        let mut chat = project::Chat::default();
        let mut answer = agent::Answer::default();
        answer.status = status;
        chat.agent.history.push(answer);
        chat.unread = true;
        chat
    })
    .collect();
    chats[3].archived = true;
    chats[4].unread = false;
    assert_eq!(labels(project_states(&chats, 0)), ["2 failed", "1 new"]);
    chats[0].unread = false;
    chats[1].archived = true;
    assert_eq!(labels(project_states(&chats, 0)), ["1 new"]);
}
