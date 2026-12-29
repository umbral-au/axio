use super::*;

impl Axio {
    pub(super) fn navigation(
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
        let commands = button(
            "commands",
            keys::hint("⇧⌘P", "Ctrl+Shift+P"),
            Icon::Search,
            Command::Commands,
            cx,
        )
        .text_size(type_size(12.))
        .text_color(TEXT_SECONDARY)
        .bg(SURFACE_TINT)
        .aria_label(keys::hint(
            "Commands · Command Shift P",
            "Commands · Control Shift P",
        ));
        let mut top = column().gap(px(2.)).flex_shrink_0();
        let mut bar = row().h(px(48.)).flex_shrink_0().child(drag());
        let hide =
            button("hide", "", Icon::Sidebar, Command::Sidebar, cx).aria_label("Hide sidebar");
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
                button("new", "New chat", Icon::Note, Command::NewChat, cx)
                    .bg(SURFACE_TINT)
                    .child(div().flex_1())
                    .child(muted(keys::hint("⌘N", "Ctrl+N"))),
            );
        }
        top = top.child(
            button(
                "open",
                if self.index == 0 && !self.project().chat().note.is_empty() {
                    "Move draft…"
                } else {
                    "Open project"
                },
                Icon::Folder,
                Command::Pick,
                cx,
            )
            .child(div().flex_1())
            .child(muted(keys::hint("⌘O", "Ctrl+O"))),
        );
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
                            .justify_end()
                            .child(button(
                                "cancel",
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
                                    if self.project().loading {
                                        s.child(muted("Reading…"))
                                    } else {
                                        s.child(
                                            button(
                                                "search-saved",
                                                "Search saved",
                                                Icon::History,
                                                Command::SearchSaved,
                                                cx,
                                            )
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
                                    Command::ApplyTitle,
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
                && !self.project().loading
            {
                top = top.child(
                    button(
                        "search-messages",
                        "Include saved replies",
                        Icon::Chat,
                        Command::SearchMessages,
                        cx,
                    )
                    .text_size(type_size(12.))
                    .text_color(TEXT_SECONDARY)
                    .aria_label("Search saved questions and replies in this project"),
                );
            }
        } else if self.projects.iter().any(|p| !p.root.as_os_str().is_empty()) {
            top = top.child(
                button("find", "Search chats", Icon::Search, Command::Search, cx)
                    .child(div().flex_1())
                    .child(muted(keys::hint("⌘K", "Ctrl+K"))),
            );
        }
        if self.index != 0 && self.input.is_none() {
            top = top.child(
                button(
                    "quick-open",
                    "Quick open",
                    Icon::File,
                    Command::QuickOpen,
                    cx,
                )
                .child(div().flex_1())
                .child(muted(keys::hint("⌘P", "Ctrl+P"))),
            );
        }
        let count = |of: fn(&project::Chat) -> bool| self.chats().filter(|c| of(c)).count();
        let waiting = count(|c| !c.archived && c.agent.pending_review().is_some());
        let running = count(|c| c.agent.running());
        let unread = count(|c| c.unread && !c.archived);
        let open = self.projects.iter().any(|p| !p.root.as_os_str().is_empty());
        if self.input.is_none() && (open || !self.returned.is_empty()) {
            top = top.child(
                button(
                    "activity",
                    "Activity",
                    Icon::History,
                    Command::ActivityList,
                    cx,
                )
                .child(div().flex_1())
                .when(unread > 0, |s| s.child(dot(STATUS_INFO_FG)))
                .child(if waiting > 0 {
                    muted(format!("{waiting} to review")).text_color(STATUS_WARNING_FG)
                } else if running > 0 {
                    muted(format!("{running} running")).text_color(STATUS_SUCCESS_FG)
                } else if unread > 0 {
                    muted(format!("{unread} new")).text_color(STATUS_INFO_FG)
                } else {
                    muted(keys::hint("⇧⌘A", "Ctrl+Shift+A"))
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
            let saved = group::saved(&self.projects, home, &query, self.archived, self.index);
            let pages: Vec<_> = members
                .iter()
                .filter(|_| here && !self.archived)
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
            let mut states = if collapsed {
                project_states(member().flat_map(|p| &p.work.chats))
            } else {
                Vec::new()
            };
            let waiting: usize = member().map(|p| p.waiting_follow_ups(None)).sum();
            if collapsed && waiting > 0 {
                states.push((format!("{waiting} waiting"), STATUS_INFO_FG));
            }
            items.push(
                button(
                    format!("project-{home}"),
                    project_label(&self.projects, home),
                    if collapsed { Icon::Folder } else { Icon::Down },
                    // On screen already, whichever chat of it: fold or unfold.
                    Command::Project(if here { self.index } else { home }),
                    cx,
                )
                .aria_label(format!(
                    "{} · {}{}",
                    project_label(&self.projects, home),
                    if collapsed { "collapsed" } else { "expanded" },
                    spoken(&states)
                ))
                .aria_expanded(!collapsed)
                .mt(px(3.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(div().flex_1())
                .when_some(states.into_iter().next(), |r, (label, color)| {
                    r.child(muted(label).text_color(color).flex_shrink_0())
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
            if here && !self.archived && query.is_empty() && (p.recoverable || p.drafts.is_some()) {
                // Each folder has recovery copies of its own.
                let label = in_branch(
                    p.drafts.as_ref().map_or("Recover workspace…", |r| r.label),
                    group::branch(&self.projects, self.index),
                );
                items.push(
                    button(
                        "project-recovery",
                        label.clone(),
                        Icon::History,
                        Command::DraftRecovery,
                        cx,
                    )
                    .ml(px(12.))
                    .aria_label(format!("Draft recovery · {label} · Manage")),
                    false,
                );
            }
            if here && !self.archived && query.is_empty() && p.queues_found {
                items.push(
                    button(
                        "project-queues",
                        "Recover follow-ups…",
                        Icon::History,
                        Command::FollowUpRecovery,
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
                let mut states = chat_states(c);
                // Archived chats only say whether they finished.
                states.retain(|(label, _)| !self.archived || label == "Done");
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
                    spoken(&states),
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
                    .when(selected, |s| s.bg(SURFACE_SELECTED))
                    .when(c.unread, |r| r.child(dot(STATUS_INFO_FG)))
                    .when(c.pinned, |r| r.child(icon(Icon::Pin)))
                    .when(!c.pinned, |r| r.child(icon(Icon::Chat)))
                    .child(
                        column()
                            .flex_1()
                            .child(div().min_w_0().truncate().child(title))
                            .children(second_line(branch, preview)),
                    )
                    .on_click(cx.listener(move |a, _, w, cx| a.act(Command::Chat(i, n), w, cx)));
                if first_match {
                    first_match = false;
                    r = r.child(muted("↵").text_color(STATUS_INFO_FG));
                }
                if self.archived {
                    r = r.child(muted("Restore"));
                } else if let Some((label, color)) = states.into_iter().next() {
                    r = if label == "Done" {
                        r.child(icon(Icon::Check))
                    } else {
                        r.child(muted(label).text_color(color).flex_shrink_0())
                    };
                }
                items.push(r, selected);
            }
            if !self.archived || load_archives || !saved.is_empty() {
                if here && query.is_empty() {
                    let label = if member().any(|p| p.loading) {
                        "Reading saved chats…"
                    } else if member().all(|p| p.catalog.is_none()) {
                        "Load saved chats"
                    } else {
                        "Refresh history"
                    };
                    items.push(
                        button("history", label, Icon::History, Command::LoadSaved, cx)
                            .ml(px(10.))
                            .text_color(TEXT_SECONDARY)
                            .text_size(type_size(12.)),
                        false,
                    );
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
                            let page = Command::SavedPage(i, direction);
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
                    let ended = left
                        .and_then(|left| left.state)
                        .filter(|_| chat.state == "ready" && waiting == 0);
                    let state = match chat.state {
                        "ready" if waiting > 0 => format!("{waiting} queued"),
                        "ready" if let Some(label) = ended => label.into(),
                        "ready" => format!("{} turns", chat.turns),
                        "in_use" => "In use".into(),
                        "damaged" => "Damaged".into(),
                        _ => "Newer format".into(),
                    };
                    let label = p.saved_label(chat).to_owned();
                    let excerpt = p.saved_match(&chat.id, &query).map(saved::Match::summary);
                    let mut heard = format!(
                        "{}{} · {state}",
                        if self.archived {
                            "Restore "
                        } else if p.is_pinned(chat) {
                            "Pinned · "
                        } else {
                            ""
                        },
                        in_branch(&label, branch)
                    );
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
                            Command::Restore(i, chat.id.clone()),
                            cx,
                        )
                        .aria_label(heard)
                        .ml(px(10.))
                        .when(unread, |r| r.child(dot(STATUS_INFO_FG)))
                        .map(|r| match second_line(branch, excerpt) {
                            None => r.child(div().flex_1()),
                            Some(line) => r.h(row_height(true, scale)).child(
                                column()
                                    .flex_1()
                                    .child(div().min_w_0().truncate().child(label))
                                    .child(line),
                            ),
                        })
                        .child(match ended {
                            _ if self.archived && chat.state == "ready" && waiting == 0 => {
                                muted("Restore").flex_shrink_0().into_any_element()
                            }
                            Some("Done") => icon(Icon::Check).into_any_element(),
                            Some(label) => muted(state)
                                .text_color(ended_color(label))
                                .flex_shrink_0()
                                .into_any_element(),
                            None => muted(state).flex_shrink_0().into_any_element(),
                        }),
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
            .bg(linear_gradient(
                166.,
                linear_color_stop(SURFACE_SIDEBAR_START, 0.),
                linear_color_stop(SURFACE_SIDEBAR_END, 0.72),
            ))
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
                                Command::Archived,
                                cx,
                            ))
                        },
                    )
                    .child(
                        row()
                            .child(
                                button("scratch", "Scratchpad", Icon::Pen, Command::Project(0), cx)
                                    .when(self.index == 0, |s| {
                                        s.aria_label("Scratchpad · selected")
                                    })
                                    .aria_selected(self.index == 0)
                                    .when(self.index == 0, |s| s.bg(SURFACE_SELECTED))
                                    .when(self.projects[0].dirty(), |s| {
                                        s.child(dot(STATUS_INFO_FG))
                                    }),
                            )
                            .child(div().flex_1())
                            .child(
                                button("settings", "", Icon::Settings, Command::Settings, cx)
                                    .aria_label(keys::hint(
                                        "Settings · Command comma",
                                        "Settings · Control comma",
                                    )),
                            ),
                    ),
            )
            .into_any_element()
    }
}

// A row with a second line grows with the text.
fn row_height(two_lines: bool, scale: f32) -> gpui::Pixels {
    px(if two_lines { 51. * scale.max(1.) } else { 32. })
}

// Where a chat works if that isn't the project's own folder, then the words a
// search found in it. The row's accessible name has the branch in full.
fn second_line(branch: Option<&str>, preview: Option<String>) -> Option<Div> {
    let Some(mut text) = preview else {
        return Some(muted(branch?.to_owned()).truncate());
    };
    if let Some(branch) = branch {
        let mut short: String = branch.chars().take(16).collect();
        if short.len() < branch.len() {
            short.push('…');
        }
        text = format!("{short} · {text}");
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

// What a chat's row says about it, most urgent first. The row has room for
// one at the narrowest width, and its accessible name lists them all. Drafts
// and follow-ups are private, so neither shows any of its text.
fn ended_color(label: &str) -> gpui::Rgba {
    match label {
        "Done" => STATUS_SUCCESS_FG,
        "Stopped" | "Declined" => TEXT_MUTED,
        "Errors" | "Blocked" => STATUS_WARNING_FG,
        _ => STATUS_DANGER_FG,
    }
}

fn chat_states(chat: &project::Chat) -> Vec<(String, gpui::Rgba)> {
    let mut states = Vec::new();
    let mut ended = None;
    if chat.agent.pending_review().is_some() {
        states.push(("Review".into(), STATUS_WARNING_FG));
    } else if chat.agent.running() {
        states.push(("Running".into(), STATUS_SUCCESS_FG));
    } else if let Some(answer) = chat.agent.history.last() {
        let label = answer.label();
        let state = (label.into(), ended_color(label));
        // An ending that needs nothing gives way to a draft or a queue.
        if matches!(label, "Done" | "Stopped" | "Declined") {
            ended = Some(state);
        } else {
            states.push(state);
        }
    }
    if chat.has_draft() {
        states.push(("Draft".into(), STATUS_INFO_FG));
    }
    if !chat.follow_ups.is_empty() {
        states.push((format!("{} queued", chat.follow_ups.len()), STATUS_INFO_FG));
    }
    states.extend(ended);
    states
}

// The same for a collapsed project. A chat waiting for review is still
// running, but counts once.
fn project_states<'a>(
    chats: impl IntoIterator<Item = &'a project::Chat>,
) -> Vec<(String, gpui::Rgba)> {
    let (mut waiting, mut running, mut queued) = (0, 0, 0);
    let (mut failed, mut unread) = (0, 0);
    for chat in chats.into_iter().filter(|c| !c.archived) {
        if chat.agent.pending_review().is_some() {
            waiting += 1;
        } else if chat.agent.running() {
            running += 1;
        } else if chat.unread {
            if chat.failed() {
                failed += 1;
            } else {
                unread += 1;
            }
        }
        queued += chat.follow_ups.len();
    }
    [
        (waiting, "to review", STATUS_WARNING_FG),
        (failed, "failed", STATUS_DANGER_FG),
        (unread, "new", STATUS_INFO_FG),
        (running, "running", STATUS_SUCCESS_FG),
        (queued, "queued", STATUS_INFO_FG),
    ]
    .into_iter()
    .filter(|(count, ..)| *count > 0)
    .map(|(count, what, color)| (format!("{count} {what}"), color))
    .collect()
}

fn spoken(states: &[(String, gpui::Rgba)]) -> String {
    states
        .iter()
        .map(|(label, _)| match label.as_str() {
            "Done" => " · completed".into(),
            label => format!(" · {}", label.to_lowercase()),
        })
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
        title: title.into(),
        ..Default::default()
    };
    let chats = [chat(""), chat("Tide"), chat(""), chat("Notes")];
    let names = chat_names(&chats);
    assert_eq!(names, ["New chat 1", "Tide", "New chat 2", "Notes"]);
}

#[cfg(test)]
fn labels(states: Vec<(String, gpui::Rgba)>) -> Vec<String> {
    states.into_iter().map(|(label, _)| label).collect()
}

#[cfg(test)]
#[test]
fn a_chat_shows_a_problem_before_its_draft_and_never_the_queued_words() {
    let mut chat = project::Chat::default();
    assert!(chat_states(&chat).is_empty());
    chat.note = "private follow-up".into();
    chat.queue().unwrap();
    assert_eq!(labels(chat_states(&chat)), ["1 queued"]);
    chat.note = "private draft".into();
    assert_eq!(labels(chat_states(&chat)), ["Draft", "1 queued"]);
    for (status, shown) in [
        ("Incomplete reply", ["Failed", "Draft", "1 queued"]),
        ("Finished with errors", ["Errors", "Draft", "1 queued"]),
        ("Tool refused", ["Blocked", "Draft", "1 queued"]),
        ("Stopped", ["Draft", "1 queued", "Stopped"]),
        ("Complete", ["Draft", "1 queued", "Done"]),
    ] {
        let mut answer = agent::Answer::default();
        answer.status = status;
        chat.agent.history = vec![answer];
        assert_eq!(labels(chat_states(&chat)), shown);
    }
    assert_eq!(
        spoken(&chat_states(&chat)),
        " · draft · 1 queued · completed"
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
    assert_eq!(labels(project_states(&chats)), ["1 running"]);
    for text in ["one", "two"] {
        chats[1].note = text.into();
        chats[1].queue().unwrap();
    }
    assert_eq!(labels(project_states(&chats)), ["1 running", "2 queued"]);
    chats[1].agent = agent(review);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while chats[1].agent.pending_review().is_none() {
        assert!(std::time::Instant::now() < end, "no review arrived");
        chats[1].agent.pump();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(
        labels(project_states(&chats)),
        ["1 to review", "1 running", "2 queued"]
    );
    assert_eq!(labels(chat_states(&chats[1])), ["Review", "2 queued"]);
    chats[1].archived = true;
    assert_eq!(labels(project_states(&chats)), ["1 running"]);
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
    assert_eq!(labels(project_states(&chats)), ["2 failed", "1 new"]);
    chats[0].unread = false;
    chats[1].archived = true;
    assert_eq!(labels(project_states(&chats)), ["1 new"]);
}
