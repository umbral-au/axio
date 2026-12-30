use super::*;
use crate::picker::Place;
use crate::picker::setup::{Act, Change, SetUp};
use crate::state::{self, State};

/// What a row of Activity or Commands says about its chat.
struct Row {
    state: Option<State>,
    detail: String,
    heard: String,
}

// The state is the one that the chat's row in the sidebar shows. What else is
// true comes with the detail.
fn activity(chat: &project::Chat) -> Row {
    let mut states = state::all(chat);
    let turn = chat.agent.activity();
    let mut heard = state::spoken(&states);
    if chat.unread {
        heard.push_str(" · unread");
    }
    if !turn.is_empty() {
        heard.push_str(" · ");
        heard.push_str(&turn);
    }
    states.retain(|state| state.shows());
    let mut detail: Vec<_> = states.iter().skip(1).map(|state| state.word()).collect();
    detail.extend((!turn.is_empty()).then_some(turn));
    Row {
        state: state::shown(&states),
        detail: detail.join(" · "),
        heard,
    }
}

impl Axio {
    /// The keys that work while the field of a list has the keyboard.
    pub(crate) fn picker_keys(picker: &crate::picker::Picker) -> &'static str {
        if let Some(list) = picker.list() {
            list.keys()
        } else if picker.queue {
            "Picker FollowUps"
        } else if picker.inserting_path() || picker.moving_draft {
            "Picker DraftPicker"
        } else {
            "Picker"
        }
    }

    pub(crate) fn picker_title(&self, picker: &crate::picker::Picker) -> String {
        if let Some(list) = picker.list() {
            return list.title(self).into_owned();
        }
        let set_up = self.setting_up.as_ref().filter(|_| picker.setting_up);
        let set_up_title = set_up.map(|s| s.title());
        let title = if let Some(title) = &set_up_title {
            title.as_str()
        } else if let Some(list) = picker.choosing {
            list.title()
        } else if picker.go_to.is_some() {
            "Go to line and column"
        } else if picker.symbols.is_some() {
            "Go to symbol in file"
        } else if picker.creating.is_some() {
            "New file"
        } else if let Some(naming) = &picker.naming {
            match naming {
                files::Naming::Folder(_) => "New folder",
                files::Naming::Move(..) => "Rename or move file",
            }
        } else if picker.changed_lines {
            "Jump to changed line"
        } else if let Some(purpose) = picker.branches {
            purpose.title()
        } else if picker.is_dictionary() {
            "Dictation words"
        } else if picker.terminal_name.is_some() {
            "Rename terminal"
        } else if picker.commit {
            "Commit staged changes"
        } else if picker.task.is_some() {
            "New branch name"
        } else if picker.setup.is_some() {
            "Set up new worktrees"
        } else if picker.removal {
            "Remove Git worktree"
        } else if picker.worktrees {
            "Switch Git worktree"
        } else if picker.recent {
            "Recent projects"
        } else if picker.moving_draft {
            "Move draft to another chat"
        } else if picker.queue {
            "Queued follow-ups"
        } else if picker.shortcuts {
            "Keyboard shortcuts"
        } else if picker.settings {
            "Settings"
        } else if picker.activity.is_some() {
            "Agent activity"
        } else if picker.inserting_path() {
            "Insert file path"
        } else if picker.files {
            "Quick open"
        } else {
            "Commands"
        };
        title.to_owned()
    }

    pub(crate) fn picker_count(&self, picker: &crate::picker::Picker) -> String {
        let own = picker.list().and_then(|list| list.count(picker, self));
        match picker.total {
            _ if picker.creating.is_some() || picker.naming.is_some() || picker.go_to.is_some() => {
                String::new()
            }
            _ if picker.pending_open.is_some() && picker.inserting_path() => {
                "Inserting when ready…".to_owned()
            }
            _ if matches!(
                picker.pending_open,
                Some((_, crate::picker::Pending::Replace))
            ) =>
            {
                "Preview when ready…".to_owned()
            }
            _ if picker.pending_open.is_some() => "Opening when ready…".to_owned(),
            _ if let Some(own) = &own => own.to_string(),
            _ if picker.branches.is_some() && picker.loading.is_some() => {
                "Reading branches…".into()
            }
            _ if picker.is_dictionary() => "Type a name, or what is heard = what to write".into(),
            _ if picker.terminal_name.is_some() => "Up to 24 characters · Clear to reset".into(),
            _ if picker.commit => if self.project().git_writing {
                "Committing…"
            } else if self.git_check.is_some() {
                "Checking staged changes…"
            } else {
                "Local only"
            }
            .into(),
            _ if picker.task.is_some() => if picker.loading.is_some() {
                if self.creating_worktree {
                    "Creating worktree…"
                } else {
                    "Checking worktree…"
                }
            } else {
                ""
            }
            .into(),
            _ if picker.worktrees && picker.loading.is_some() => "Checking worktrees…".into(),
            _ if picker.setup.is_some() && picker.loading.is_some() => "Reading choices…".into(),
            _ if picker.loading.is_some() => "Looking for files…".to_owned(),
            n if n > picker.matches.len() => format!("Showing {} of {n}", picker.matches.len()),
            0 => "No matches".into(),
            n => format!("{} of {n}", picker.selected + 1),
        }
    }

    pub(crate) fn picker_empty(&self, picker: &crate::picker::Picker) -> &'static str {
        if let Some(list) = picker.list() {
            list.nothing(picker, self)
        } else if picker.go_to.is_some() {
            if crate::picker::line_column(&self.field.text()).is_some() {
                "That line or column is outside this file."
            } else {
                "Enter a line or a line and column, such as 42 or 42:8."
            }
        } else if picker.is_dictionary() {
            "Add a name the way you write it, such as Seabreeze. If it is heard as something else, write both: sea breeze = Seabreeze."
        } else if picker.terminal_name.is_some() {
            "Use up to 24 visible characters on one line."
        } else if picker.commit {
            "Enter a one-line commit message. You’ll review the files before committing."
        } else if picker.task.is_some() {
            "Name the new branch. Git will use the same name for a folder beside this project."
        } else if picker.branches.is_some() && picker.entries.is_empty() {
            "No local branches yet. Make a commit first."
        } else if picker.setup.is_some() && self.field.text().trim().is_empty() {
            crate::picker::setup::NOTHING
        } else if picker.setup.is_some() {
            "No ignored file with this name. Type its path in the main folder."
        } else if picker.removal && picker.entries.is_empty() {
            "No worktree to remove. Axio never removes the main folder."
        } else if picker.worktrees && picker.entries.is_empty() {
            "No available worktrees for this repository."
        } else if picker.symbols.is_some() && picker.entries.is_empty() {
            "No declarations or headings found in this file."
        } else if picker.creating.is_some() {
            "Enter a file name or a project path in an existing folder."
        } else if let Some(naming) = &picker.naming {
            match naming {
                files::Naming::Folder(_) => {
                    "Enter a folder name or a path inside an existing folder."
                }
                files::Naming::Move(..) => {
                    "Enter a new name, or a project path in an existing folder."
                }
            }
        } else if picker.moving_draft && picker.entries.is_empty() {
            "Open another idle chat with an empty prompt in this project."
        } else if picker.queue && picker.entries.is_empty() {
            "No queued follow-ups in this chat."
        } else if picker.activity.is_some() && picker.entries.is_empty() {
            "No agent turns in this window yet."
        } else if let Some(filter) = picker.activity
            && self.field.text().trim().is_empty()
        {
            use crate::picker::Filter;
            match filter {
                Filter::Queued => "No chats with queued follow-ups.",
                Filter::All => "No agent turns in this window yet.",
                Filter::Unread => "All replies have been read.",
                Filter::Failed => "No failed or blocked turns.",
                Filter::Running => "No agents are running.",
                Filter::Review => "Nothing needs you.",
            }
        } else if picker.files
            && picker.position.is_some()
            && self.field.text().trim().starts_with(':')
        {
            "Open a file first, or enter a file name before the line number."
        } else if picker.files && picker.entries.is_empty() {
            "No visible project files found."
        } else {
            "Try a shorter search or clear the field."
        }
    }

    pub(super) fn picker_panel(
        &self,
        picker: &crate::picker::Picker,
        cx: &mut Context<Self>,
    ) -> Div {
        if let Some((run, request)) = picker.decline {
            let input = self.field.text();
            let error = self.decline_error(run, request, input.trim());
            let action = self
                .decline_target(run, request)
                .unwrap_or("Request closed");
            return column().flex_1().items_center().p(px(18.)).child(
                column()
                    .w_full()
                    .max_w(px(600.))
                    .gap(px(10.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Decline with note"),
                    )
                    .child(muted(action.to_owned()).truncate())
                    .child(
                        row()
                            .h(px(42.))
                            .px(px(10.))
                            .rounded(px(9.))
                            .border_2()
                            .border_color(FOCUS_RING)
                            .bg(SURFACE_INPUT)
                            .child(
                                div()
                                    .key_context("Picker")
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(32.))
                                    .child(self.field.view.clone()),
                            ),
                    )
                    .child(
                        muted(error.unwrap_or(
                            "Your provider receives this note. It stays in the session history.",
                        ))
                        .when(error.is_some() && !input.is_empty(), |s| {
                            s.text_color(STATUS_WARNING_FG)
                        }),
                    )
                    .child(
                        row()
                            .gap(px(6.))
                            .child(div().flex_1())
                            .child(button(
                                "cancel-note",
                                "Cancel",
                                None,
                                Command::CancelField,
                                cx,
                            ))
                            .when(error.is_none(), |s| {
                                s.child(button_in(
                                    PRIMARY,
                                    "confirm-note",
                                    "Review note…",
                                    None,
                                    Command::Turns(turns::Command::SendDecline(run, request)),
                                    cx,
                                ))
                            }),
                    ),
            );
        }
        if let Some(panel) = &picker.preview {
            return self.project_replace_panel(picker, panel, cx);
        }
        let count = self.picker_count(picker);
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
        for (n, i) in picker.matches.iter().enumerate() {
            let e = &picker.entries[*i];
            let own = picker.list().map(|list| list.look(e));
            let (dir, title) = if let Some(own) = &own {
                (own.folder, own.title)
            } else if let Command::Worktrees(worktrees::Command::Visit(at))
            | Command::Worktrees(worktrees::Command::ReviewRemoval(at)) = &e.command
            {
                (at.row.path.to_str().unwrap_or(""), at.title.as_str())
            } else if let Command::Chats(chats::Command::Resume(entry)) = &e.command
                && picker.recent
            {
                (
                    entry.path.parent().and_then(|p| p.to_str()).unwrap_or(""),
                    entry
                        .path
                        .file_name()
                        .and_then(|p| p.to_str())
                        .unwrap_or(&e.label),
                )
            } else if picker.files {
                e.label.rsplit_once('/').unwrap_or(("", e.label.as_str()))
            } else {
                ("", e.label.as_str())
            };
            let chat = match e.command {
                Command::Chats(chats::Command::Show(i, n)) => Some(&self.projects[i].work.chats[n]),
                Command::Activity(crate::activity::Command::Returned(turn)) => {
                    crate::picker::turn_chat(&self.returned, turn)
                }
                _ => None,
            };
            let activity = chat.map(activity);
            let mut state = None;
            let mut heard = None;
            let hint = if let Some(own) = &own {
                own.hint.to_string()
            } else if let Some(row) = activity {
                state = row.state;
                if state.is_none() && row.detail.is_empty() {
                    e.hint.clone()
                } else {
                    heard = Some(format!("{}{}", e.label, row.heard));
                    row.detail
                }
            } else {
                e.hint.to_owned()
            };
            let selected = picker.selected == n;
            let hint = match picker.position {
                Some((line, 1)) if selected => format!("Line {line}"),
                Some((line, column)) if selected => format!("Line {line}, Col {column}"),
                _ => hint,
            };
            let glyph = match e.command {
                Command::Files(files::Command::Create(..))
                | Command::Files(files::Command::New)
                | Command::Files(files::Command::Open(_))
                | Command::Prompt(prompt::Command::InsertPath)
                | Command::Prompt(prompt::Command::PlacePath(_))
                | Command::Files(files::Command::Focus) => Icon::File,
                Command::Worktrees(worktrees::Command::Switch)
                | Command::Worktrees(worktrees::Command::Visit(_))
                | Command::Worktrees(worktrees::Command::ReviewRemoval(_))
                | Command::Worktrees(worktrees::Command::Branches(_))
                | Command::Worktrees(worktrees::Command::PickBase(_))
                | Command::Worktrees(worktrees::Command::SetUp)
                | Command::Worktrees(worktrees::Command::ShowSetUp)
                | Command::Worktrees(worktrees::Command::ReviewTask(..)) => Icon::Branch,
                Command::Chats(chats::Command::RecentProjects)
                | Command::Files(files::Command::NewFolder)
                | Command::Files(files::Command::CreateFolder(..))
                | Command::Files(files::Command::Toggle)
                | Command::Chats(chats::Command::Pick)
                | Command::Worktrees(worktrees::Command::GetBack)
                | Command::Chats(chats::Command::Resume(_))
                | Command::Chats(chats::Command::RememberProject(_)) => Icon::Folder,
                Command::Chats(chats::Command::ForgetRecent(_))
                | Command::Files(files::Command::Delete)
                | Command::Worktrees(worktrees::Command::Remove)
                | Command::Worktrees(worktrees::Command::RemoveThis)
                | Command::Worktrees(worktrees::Command::ChangeSetUp(
                    Change::Skip(_) | Change::RunNothing | Change::Forget,
                ))
                | Command::Worktrees(worktrees::Command::SetUpAct(Act::Cancel)) => Icon::Close,
                Command::Worktrees(worktrees::Command::ChangeSetUp(Change::Copy(_))) => Icon::File,
                Command::Worktrees(worktrees::Command::ChangeSetUp(Change::Run(_))) => {
                    Icon::Terminal
                }
                Command::Worktrees(worktrees::Command::SetUpAct(Act::Again)) => Icon::Reload,
                Command::Worktrees(worktrees::Command::SetUpAct(Act::Start)) => Icon::Chat,
                Command::Worktrees(worktrees::Command::SetUpAct(_)) => Icon::Check,
                Command::Terminal(terminal::Command::Toggle) => Icon::Terminal,
                Command::Turns(turns::Command::WebSearch) => Icon::Search,
                Command::Models(models::Command::Choose(_))
                | Command::Turns(turns::Command::Access) => Icon::Chat,
                Command::Chats(chats::Command::New) | Command::Chats(chats::Command::NewHere) => {
                    Icon::Note
                }
                Command::Chats(chats::Command::Show(..))
                | Command::Activity(crate::activity::Command::Returned(_))
                | Command::Activity(crate::activity::Command::NextUnread)
                | Command::Prompt(prompt::Command::MoveDraft)
                | Command::Prompt(prompt::Command::MoveDraftTo(_)) => Icon::Chat,
                Command::Activity(crate::activity::Command::List)
                | Command::Activity(crate::activity::Command::Filter(_))
                | Command::Prompt(prompt::Command::DraftRecovery) => Icon::History,
                Command::Settings(settings::Command::Open) => Icon::Settings,
                Command::ResetLayout => Icon::Reload,
                Command::Narrower | Command::Wider => Icon::Sidebar,
                Command::Activity(crate::activity::Command::NextReview)
                | Command::Changes(changes::Command::CompareScope(_)) => Icon::Diff,
                Command::Terminal(terminal::Command::Taller)
                | Command::Terminal(terminal::Command::Shorter) => Icon::Terminal,
                Command::Sidebar => Icon::Sidebar,
                Command::Prompt(prompt::Command::Draft) => Icon::Chat,
                Command::Chats(chats::Command::Latest) => Icon::Down,
                Command::Files(files::Command::GoToLine)
                | Command::Files(files::Command::JumpTo(..))
                | Command::Files(files::Command::GoToSymbol)
                | Command::Files(files::Command::JumpToSymbol(_)) => Icon::Location,
                Command::Files(files::Command::LocationBack) => Icon::Back,
                Command::Files(files::Command::LocationForward) => Icon::Forward,
                Command::Chats(chats::Command::Rename)
                | Command::Files(files::Command::Move)
                | Command::Files(files::Command::MoveTo(..)) => Icon::Pen,
                Command::Changes(changes::Command::Toggle)
                | Command::Changes(changes::Command::Lines)
                | Command::Changes(changes::Command::Open(..)) => Icon::Diff,
                Command::Chats(chats::Command::Archived)
                | Command::Chats(chats::Command::ChatOrganization) => Icon::Archive,
                _ => e.command.of().map_or(Icon::Search, |own| own.icon()),
            };
            let cmd = e.command.clone();
            results = results.child(
                row()
                    .id(("pick", *i))
                    .h(px(37.))
                    .gap(px(9.))
                    .px(px(10.))
                    .flex_shrink_0()
                    .rounded(px(7.))
                    .role(if picker.shortcuts {
                        Role::Label
                    } else {
                        Role::Button
                    })
                    .aria_label(heard.unwrap_or_else(|| format!("{} {}", e.label, hint)))
                    .aria_selected(selected)
                    .when(selected, |s| s.bg(SURFACE_SELECTED))
                    .child(icon(glyph))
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
                                .when(picker.worktrees, |s| s.text_ellipsis_start()),
                        )
                    })
                    .child(div().flex_1())
                    .children(state.map(parts::state_mark))
                    .child(muted(hint).flex_shrink_0())
                    .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
                    .when(!picker.shortcuts, |s| {
                        s.cursor_pointer()
                            .hover(|s| s.bg(SURFACE_HOVER))
                            .when(selected, |s| s.child(muted("↵").text_color(STATUS_INFO_FG)))
                            .on_click(cx.listener(move |app, _, w, cx| {
                                if app.picker.is_some() && app.field.revision() == revision {
                                    app.select_entry(cmd.clone(), w, cx)
                                }
                            }))
                    }),
            );
        }
        let add = |place, to, cx: &mut Context<Self>| match picker.list() {
            Some(list) => list.add(place, to, self, cx),
            None => to,
        };
        let set_up = self.setting_up.as_ref().filter(|_| picker.setting_up);
        let (other, shortcut, cmd) = if picker.files {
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
        column()
            .flex_1()
            .items_center()
            .px(px(18.))
            .pt(px(20.))
            .pb(px(18.))
            .child(
                column()
                    .w_full()
                    .max_w(px(640.))
                    .max_h(px(486.))
                    .gap(px(10.))
                    .child(
                        row()
                            .flex_shrink_0()
                            .gap(px(12.))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(type_size(16.))
                                    .child(self.picker_title(picker)),
                            )
                            .child(muted(count))
                            .child(div().flex_1())
                            .when_some(picker.selected_follow_up(), |s, item| {
                                s.child(
                                    button(
                                        "remove-follow-up",
                                        "Remove…",
                                        None,
                                        Command::Prompt(prompt::Command::RemoveFollowUp(item)),
                                        cx,
                                    )
                                    .child(muted(keys::hint("⇧⌘⌫", "Ctrl+Shift+Del"))),
                                )
                            })
                            .when(
                                self.index != 0
                                    && picker.terminal_name.is_none()
                                    && !picker.is_dictionary()
                                    && !picker.commit
                                    && picker.task.is_none()
                                    && picker.branches.is_none()
                                    && !picker.queue
                                    && !picker.moving_draft
                                    && picker.list().is_none_or(|list| list.leads_on()),
                                |s| {
                                    s.child(
                                        button("mode", other, Icon::Search, cmd, cx)
                                            .child(muted(shortcut)),
                                    )
                                },
                            )
                            .when_some(picker.start_replace(), |s, cmd| {
                                s.child(
                                    button("project-replace", "Replace…", Icon::Pen, cmd, cx)
                                        .child(muted(keys::hint("⌥⌘F", "Ctrl+Alt+F"))),
                                )
                            })
                            .child(
                                button("dismiss-picker", "", Icon::Close, Command::CancelField, cx)
                                    .aria_label("Close picker"),
                            ),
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
                            .child(icon(Icon::Search))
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
                    .when(picker.moving_draft && !picker.entries.is_empty(), |s| {
                        s.child(
                            muted("Empty prompts in this project · Type or select a chat")
                                .truncate(),
                        )
                    })
                    .when(picker.queue, |s| {
                        s.child(muted(if self.project().chat().note.is_empty() {
                            "This chat only · Load a draft to edit it before sending."
                        } else {
                            "Finish or queue the current draft before loading another."
                        }))
                    })
                    .when_some(picker.choosing, |s, list| s.child(muted(list.note())))
                    .when(picker.setup.is_some(), |s| {
                        s.child(muted(crate::picker::setup::NOTE))
                    })
                    .when_some(set_up, |s, set_up| s.child(set_up_steps(set_up)))
                    .when_some(
                        picker
                            .commit_error
                            .as_ref()
                            .filter(|(rev, _)| *rev == self.field.revision()),
                        |s, (_, error)| s.child(muted(error.clone()).text_color(STATUS_WARNING_FG)),
                    )
                    .when_some(picker.task.as_ref(), |s, base| {
                        let error = picker
                            .task_error
                            .as_ref()
                            .filter(|(name, _)| name == &self.field.text());
                        let hint = error.map_or_else(
                            || format!("Start from {}", base.label()),
                            |(_, m)| m.to_string(),
                        );
                        s.child(
                            muted(hint).when(error.is_some(), |s| s.text_color(STATUS_WARNING_FG)),
                        )
                    })
                    .map(|s| add(Place::Note, s, cx))
                    .when_some(picker.activity, |s, active| {
                        use crate::picker::Filter;
                        let mut filters = row().gap(px(4.)).flex_shrink_0().flex_wrap();
                        for (filter, label, glyph) in [
                            (Filter::All, "All", Icon::History),
                            (Filter::Running, "Running", Icon::Chat),
                            (Filter::Review, "Needs you", Icon::Diff),
                            (Filter::Unread, "Unread", Icon::Down),
                            (Filter::Failed, "Failed", Icon::Stop),
                            (Filter::Queued, "Queued", Icon::History),
                        ] {
                            let selected = active == filter;
                            filters = filters.child(
                                button(
                                    label,
                                    label,
                                    glyph,
                                    Command::Activity(crate::activity::Command::Filter(filter)),
                                    cx,
                                )
                                .aria_selected(selected)
                                .when(selected, |s| {
                                    s.bg(SURFACE_ACTIVE).border_color(BORDER_STRONG)
                                }),
                            );
                        }
                        s.child(filters)
                    })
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
                                    .child(muted("↑ ↓  Select"))
                                    .when(!picker.shortcuts, |s| {
                                        s.child(muted(if picker.inserting_path() {
                                            "↵  Insert name only"
                                        } else if picker.go_to.is_some() || picker.symbols.is_some()
                                        {
                                            "↵  Go"
                                        } else if picker.moving_draft {
                                            "↵  Move draft"
                                        } else if picker.queue {
                                            "↵  Load draft"
                                        } else if picker.choosing.is_some()
                                            || picker.setup.is_some()
                                            || picker.setting_up
                                        {
                                            "↵  Choose"
                                        } else if let Some(naming) = &picker.naming {
                                            match naming {
                                                files::Naming::Folder(_) => "↵  Create",
                                                files::Naming::Move(..) => "↵  Review move",
                                            }
                                        } else {
                                            "↵  Open"
                                        }))
                                    })
                                    .child(muted(if picker.shortcuts {
                                        "Esc  Close"
                                    } else {
                                        "Esc  Cancel"
                                    }))
                                    .child(div().flex_1())
                                    .map(|s| add(Place::Foot, s, cx))
                                    .when_some(picker.prioritize(), |s, cmd| {
                                        s.child(
                                            button("make-next", "Make next", Icon::Up, cmd, cx)
                                                .child(muted(keys::hint("⇧↵", "Shift+Enter"))),
                                        )
                                    })
                                    .when(picker.partial, |s| {
                                        s.child(muted("Partial list").text_color(STATUS_WARNING_FG))
                                    }),
                            ),
                    ),
            )
    }
}

/// How far the set-up of a worktree is, and what its command wrote last.
fn set_up_steps(set_up: &SetUp) -> impl IntoElement {
    let steps = set_up.steps().into_iter().enumerate();
    column()
        .id("set-up-steps")
        .flex_shrink_0()
        .max_h(px(260.))
        .overflow_y_scroll()
        .gap(px(4.))
        .children(steps.map(|(n, (what, word))| {
            row()
                .id(("set-up-step", n))
                .role(Role::Label)
                .aria_label(format!("{what}. {word}"))
                .items_start()
                .gap(px(9.))
                .child(div().flex_1().min_w_0().child(what))
                .child(muted(word).flex_shrink_0())
        }))
        .when_some(set_up.problem().map(str::to_owned), |s, why| {
            s.child(muted(why).text_color(STATUS_WARNING_FG))
        })
        .when(!set_up.output().is_empty(), |s| {
            s.child(
                column()
                    .p(px(10.))
                    .rounded(px(7.))
                    .bg(SURFACE_INPUT)
                    .font_family(mono_family())
                    .children(set_up.output().lines().map(|line| muted(line.to_owned()))),
            )
        })
}

impl Axio {
    fn project_replace_panel(
        &self,
        picker: &crate::picker::Picker,
        panel: &crate::picker::search::replace::Panel,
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
                        s.cursor_pointer()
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
                s.child(button("toggle-replacements", toggle, None, all, cx))
            })
            .when(panel.confirming(), |s| {
                s.child(button(
                    "change-replacement",
                    "Back",
                    None,
                    Command::CancelField,
                    cx,
                ))
            })
            .child(submit.on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default()));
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
                        .child(
                            button("close-preview", "", Icon::Close, Command::Close, cx)
                                .aria_label("Cancel replacement"),
                        ),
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

#[cfg(test)]
#[test]
fn a_chat_has_the_same_state_in_activity_as_in_the_sidebar() {
    for (status, unread, draft, detail, heard) in [
        ("Complete", true, false, "0:00", " · done · unread · 0:00"),
        ("Complete", false, false, "0:00", " · done · 0:00"),
        (
            "Incomplete reply",
            true,
            true,
            "Draft · Incomplete reply · 0:00",
            " · failed · draft · unread · Incomplete reply · 0:00",
        ),
        (
            "Tool refused",
            false,
            true,
            "Blocked · 0:00",
            " · draft · blocked · 0:00",
        ),
        (
            "From another version of Axio",
            false,
            false,
            "From another version of Axio · 0:00",
            " · can’t tell · From another version of Axio · 0:00",
        ),
    ] {
        let mut answer = agent::Answer::default();
        answer.status = status;
        let mut chat = project::Chat {
            unread,
            ..Default::default()
        };
        chat.agent.history.push(answer);
        if draft {
            chat.note = "private words".into();
        }
        let row = activity(&chat);
        assert_eq!(row.state, state::shown(&state::all(&chat)));
        assert_eq!((row.detail.as_str(), row.heard.as_str()), (detail, heard));
    }
    let new = activity(&project::Chat::default());
    assert!(new.state.is_none() && new.detail.is_empty() && new.heard.is_empty());
}
