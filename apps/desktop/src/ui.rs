#[path = "activity/page.rs"]
pub(crate) mod activity;
pub(crate) mod browse;
pub(crate) use browse::Browser;
mod aim;
mod buttons;
mod card;
mod changes_view;
mod conversation;
mod cover;
mod dock;
mod head;
mod icons;
pub(crate) mod messages;
pub(crate) mod motion;
pub(crate) mod parts;
mod picker;
mod pictures;
mod questions;
mod room;
mod tip;
mod turn;
use super::*;
pub(crate) use crate::chats::names::project_label;
use crate::chats::sidebar;
use buttons::{answers, face, placed, row_action};
pub(crate) use buttons::{
    button, button_in, button_width, leaves_keyboard, named_button, stop_button, words_width,
};
pub(crate) use card::Card;
use cover::gives_way;
pub(crate) use cover::{Ends, list_box, list_height, list_room};
use gpui::{
    AnyElement, Div, FontWeight, MouseDownEvent, PathBuilder, Render, Role, Stateful, Toggled,
    WindowControlArea, canvas, div, rgb,
};
pub(crate) use icons::{Icon, icon};
use messages::Said;
use parts::diff_colors;
pub(crate) use parts::{column, dot, drag, input, mark, mono_family, muted, name, row};
use room::{CHROME, Fit, Heading, PROMPT_CHROME, Rows, chat_layout};
pub(crate) use room::{clamp_height, dock_width, sidebar_width, terminal_height};
pub(crate) use sidebar::{chat_names, page_row};
use terminal::terminal_cell;
pub(crate) use tip::{keys_tip, label_tip, tip};

use page::Page;
pub(crate) use theme::*;

// Nobody reads a question in a window behind another one.
pub(crate) fn in_front(window: &Window) -> bool {
    #[cfg(feature = "navigation-trial")]
    // A trial's window is hidden, so it says which case it plays.
    let front = |_: &Window| runner::front::FRONT.get();
    #[cfg(not(feature = "navigation-trial"))]
    let front = Window::is_window_active;
    front(window)
}

/// Whether a press only brings the window to the front. Windows sends it before
/// it says that the window is there.
pub(crate) fn brings_to_front(press: &MouseDownEvent, window: &Window) -> bool {
    press.first_mouse || !in_front(window)
}

/// Keeps such a press from what is under the pointer, which nobody chose.
pub(crate) fn only_to_front(press: &MouseDownEvent, window: &mut Window, cx: &mut App) {
    if brings_to_front(press, window) {
        cx.stop_propagation();
    }
}

/// Runs `then` when the window comes to the front or goes behind another one.
pub(crate) fn watch_front<V: 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    then: fn(&mut V, &mut Window, &mut Context<V>),
) {
    // A trial plays that too.
    #[cfg(feature = "navigation-trial")]
    let then = runner::front::plays(then, cx);
    cx.observe_window_activation(window, then).detach();
}

const SIDEBAR: &str = "sidebar";
struct ResizeSidebar;

impl Axio {
    /// Whether somebody has to answer something here. No tip covers it, and nothing moves.
    pub(crate) fn awaits_answer(&self, window: &Window) -> bool {
        self.project().chat().agent.asks().is_some()
            || self.replacing().is_some_and(|panel| panel.confirming())
            || self.decision_pending(window)
    }
}

impl Render for Axio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.keep_chat(window, cx);
        self.note_pane(window, cx);
        if !cx.has_active_drag() || !self.project_composer() {
            self.file_offer.take();
        }
        self.send_key
            .keyboard(self.editor.focused(window, cx), self.waits_for_more());
        if self.shows_chat(window) {
            self.project_mut().chat_mut().unread = false;
        }
        // From this frame on nobody sees them.
        let shown = (self.index, self.project().selected);
        group::drop_rights(&mut self.projects, shown);
        keys::look_up(window, cx);
        self.show_waiting(window, cx);
        self.watch_agents(window, cx);
        self.await_click(window, cx);
        self.await_offer(window, cx);
        self.watch_settings(window);
        let scale = self.text_size.factor();
        window.set_rem_size(px(16.) * scale);
        self.sync_transcript();
        let viewport = window.viewport_size();
        let width = sidebar_width(self.layout.sidebar_width, viewport.width);
        let area = viewport.width - if self.layout.sidebar { width } else { px(0.) } - px(46.);
        let space = area + px(30.);
        let dock_size = dock_width(self.layout.dock_width, space);
        let split = self.project().dock.is_some() && dock_size.is_some();
        let chat_visible = self.project().dock.is_none() || split;
        let chat_width = space - dock_size.filter(|_| split).unwrap_or_default();
        let prompt = if self.index == 0 || self.work().expanded {
            (px(0.), px(0.))
        } else {
            self.editor.prompt_height()
        };
        let mut rows = Rows {
            find: self.finds_in().is_some(),
            replace: self.finds_in().is_some() && self.find.replacement.is_some(),
            tools: self.manage && self.index != 0,
            queue: self.index != 0 && !self.work().expanded && self.queue_row(),
            pictures: self.index != 0
                && !self.work().expanded
                && !self.project().chat().pictures.is_empty(),
            problem: self.notice.problem.is_some(),
            notice: !self.notice.text.is_empty(),
            question: px(0.),
            strip: px(0.),
        };
        let composer =
            chat_visible && self.index != 0 && !self.work().expanded && self.page.is_none();
        // First, so that a confirmation in the header takes no room from a
        // question. A question or a plan that shows leaves the header its height.
        let near = composer && self.picker.is_none();
        // The link that was pressed shows a copy, so its text takes no room.
        let linked = self.copied().is_some();
        let heading = if rows.notice && !linked {
            let rest = Rows {
                notice: false,
                ..rows
            };
            let fit = Fit::new(viewport.height, self.work().panel, false, prompt.1, rest);
            let marks = usize::from(self.unsaved()) + usize::from(self.shell_runs());
            self.heading(space, fit.head, marks, window)
        } else {
            None
        };
        let above = rows.in_heading(
            near && self.project().chat().has_messages(),
            self.notice.offers,
            heading.is_some() || linked,
        );
        let card = self.question(chat_width, cx).filter(|(_, height)| {
            let rows = Rows {
                question: *height,
                ..rows
            };
            composer && Fit::takes_question(viewport.height, self.work().panel, prompt.1, rows)
        });
        rows.question = card.as_ref().map_or(px(0.), |(_, height)| *height);
        let asked = self.project().chat().agent.questions();
        let form = asked.filter(|_| composer).and_then(|(_, it)| {
            let space = Fit::question_room(viewport.height, self.work().panel, prompt.1, rows);
            let space = space.min(viewport.height / 2.);
            questions::height(it, turn::question_width(chat_width), space, scale)
        });
        self.show_words(form.is_some(), window, cx);
        self.follow_card(window, cx);
        rows.question = rows.question.max(form.unwrap_or_default());
        let card = card.map(|(card, _)| card);
        // A question needs the room more, and so does the conversation.
        let plan = self
            .plan()
            .filter(|_| composer)
            .and_then(|(other, mut open)| {
                let steps = other.plan_rows().len();
                let mut takes = |open: bool| {
                    rows.strip = turns::plan::strip_height(open.then_some(steps), scale);
                    Fit::takes_question(viewport.height, self.work().panel, prompt.1, rows)
                };
                open = open && takes(true);
                let fits = open || takes(false);
                if !fits {
                    rows.strip = px(0.);
                }
                fits.then_some(open)
            });
        // Nobody reads it under a question of Axio's own either.
        let whole =
            composer && self.picker.is_none() && !window.has_active_prompt() && in_front(window);
        let asked = self.project().chat().agent.pending_review();
        let asked = asked
            .filter(|(_, r)| whole && (r.open || card.is_some()))
            .map(|(turn, r)| {
                let folder = project_label(&self.projects, self.index);
                // Another agent can ask for the same as somebody else.
                let text = format!(
                    "{}\n{folder}\n{}\n{}\n{:?}",
                    r.open, r.path, r.preview, r.other
                );
                (turn, r.request, text)
            });
        let asked = asked.or_else(|| {
            let questions = self.project().chat().agent.questions();
            let (turn, it) = questions.filter(|_| whole && form.is_some())?;
            Some((turn, it.request, format!("{} {}", it.at, it.now().text)))
        });
        question::Shown::note(&mut self.asked, asked, std::time::Instant::now());
        self.show_stop(composer, window, cx);
        let fit = Fit::new(
            viewport.height,
            self.work().panel,
            self.work().expanded,
            prompt.1,
            rows,
        );
        let extra = fit.extra(rows);
        let (editor_height, term_height) = chat_layout(
            viewport.height,
            self.work().panel,
            self.work().expanded,
            (extra, fit.said(rows)),
            prompt,
            self.layout.terminal_height,
        );
        if self.work().panel && self.find.output.is_none() {
            self.resize_terminals(area, term_height, terminal_cell(cx, scale));
        }
        let p = self.project();
        let on = |on: bool| if on { Toggled::True } else { Toggled::False };
        let title = if self.index == 0 {
            "Scratchpad".into()
        } else {
            p.chat().label()
        };
        // Keep the spoken confirmation. Its visible label lives on the link.
        let copied = self.copied().filter(|_| above);
        self.transcript.copied(copied);
        let heading = heading.filter(|_| above);
        let mut head = self.head(fit.head, cx).child(
            drag()
                .pl(px(6.))
                .gap(px(7.))
                // New chats all have the same title.
                .when(
                    self.index != 0
                        && heading.is_none_or(|it| it.project)
                        && area >= px(580.) * scale,
                    |s| {
                        let project = project_label(&self.projects, self.index);
                        s.child(muted(project).flex_shrink_0().max_w(px(200.)).truncate())
                            .child(muted("/"))
                    },
                )
                .when(heading.is_none_or(|it| it.title), |s| {
                    s.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                })
                .when(copied.is_some(), |s| {
                    s.child(
                        div()
                            .id("notice-text")
                            .role(Role::Status)
                            .aria_label(self.notice.text.clone())
                            .absolute()
                            .size(px(0.)),
                    )
                })
                .when_some(heading, |s, it| {
                    s.child(
                        self.status()
                            .flex_shrink_0()
                            .max_w(it.width)
                            .max_h(fit.head - px(Heading::MARGIN))
                            .px(px(Heading::PAD.0))
                            .py(px(Heading::PAD.1))
                            .line_height(type_size(Heading::LINE))
                            .rounded(px(7.)),
                    )
                }),
        );
        if self.index != 0 {
            head = head
                .child({
                    let open = Command::Chats(chats::Command::Manage);
                    named_button("manage", "", "Chat options", Icon::More, open, cx)
                        .aria_expanded(self.manage)
                        .aria_toggled(on(self.manage))
                        .when(self.manage, |s| s.bg(SURFACE_SELECTED))
                })
                .when(p.work.expanded, |s| {
                    let back = Command::Prompt(prompt::Command::Draft);
                    s.child(named_button(
                        "chat",
                        "",
                        "Return to chat",
                        Icon::Chat,
                        back,
                        cx,
                    ))
                })
                .when(
                    p.chat().agent.running() && (!chat_visible || p.work.expanded),
                    |s| {
                        let control = stop_button(DANGER, "stop-head", "Stop", cx);
                        let stop = Command::Turns(turns::Command::Stop);
                        s.child(keys_tip(control, "Stop", &stop, cx))
                    },
                )
                .child({
                    let toggle = Command::Files(files::Command::Toggle);
                    let files = button("files", "Files", Icon::Folder, toggle.clone(), cx);
                    let open = matches!(p.dock, Some(Dock::Files | Dock::Editor));
                    tip(files, "Files", &toggle, cx)
                        .aria_toggled(on(open))
                        .when(open, |s| s.bg(SURFACE_SELECTED))
                        .when(self.unsaved(), |s| s.child(dot(STATUS_INFO_FG)))
                })
                .child({
                    let toggle = Command::Changes(changes::Command::Toggle);
                    let changes = button("changes", "Changes", Icon::Diff, toggle.clone(), cx);
                    let open = p.dock == Some(Dock::Changes);
                    tip(changes, "Changes", &toggle, cx)
                        .aria_toggled(on(open))
                        .when(open, |s| s.bg(SURFACE_SELECTED))
                });
            let toggle = Command::Terminal(terminal::Command::Toggle);
            let shell = button("terminal", "Terminal", Icon::Terminal, toggle.clone(), cx);
            head = head.child(
                tip(shell, "Terminal", &toggle, cx)
                    .aria_toggled(on(p.work.panel))
                    .when(p.work.panel, |s| s.bg(SURFACE_SELECTED))
                    .when(self.shell_runs(), |s| s.child(dot(STATUS_SUCCESS_FG))),
            );
        }
        let tools = row()
            .flex_shrink_0()
            .h(fit.tools)
            .px(px(12.))
            .gap(px(3.))
            .bg(SURFACE_RAISED)
            .child(button(
                "pin",
                if p.chat().pinned { "Unpin" } else { "Pin" },
                Icon::Pin,
                Command::Chats(chats::Command::Pin),
                cx,
            ))
            .child(button(
                "rename",
                "Rename",
                Icon::Pen,
                Command::Chats(chats::Command::Rename),
                cx,
            ))
            .when(area >= px(580.) * scale && self.can_move_draft(), |s| {
                let to = Command::Prompt(prompt::Command::MoveDraft);
                let draft = button("move-draft", "Move draft…", Icon::Chat, to.clone(), cx);
                s.child(tip(draft, "Move draft to another chat", &to, cx))
            })
            .when(!p.chat().agent.running(), |s| {
                s.child(button(
                    "archive",
                    "Archive",
                    Icon::Archive,
                    Command::Chats(chats::Command::Archive),
                    cx,
                ))
            })
            .when(
                area >= px(500.) * scale
                    && !p.chat().agent.running()
                    && p.chat().agent.session.is_some(),
                |s| {
                    let delete = Command::Chats(chats::Command::Delete);
                    let chat = button("delete-chat", "Delete…", Icon::Trash, delete.clone(), cx);
                    s.child(tip(chat, "Delete chat for good", &delete, cx))
                },
            )
            .child(div().flex_1())
            .when(p.chat().agent.session.is_some(), |s| {
                let copy = Command::Chats(chats::Command::CopySession);
                let id = button("copy-id", "Copy session ID", Icon::Copy, copy.clone(), cx);
                s.child(leaves_keyboard(tip(id, "Copy session ID", &copy, cx)))
            })
            .when(p.chat().agent.session.is_none(), |s| {
                let own = muted("This window").truncate();
                #[cfg(feature = "navigation-trial")]
                let own = own.on_children_prepainted(runner::watch("no-session".into()));
                let own = own.id("no-session").aria_label("This window");
                s.child(label_tip(own, "No session ID before the first turn", cx))
            });
        // Beside the composer a message takes its height from the conversation.
        // The buttons stay where they are, also for a second press.
        let mut said = Some(self.messages(&fit, near, rows.notice, cx));
        // Stretch the columns to the row and clip them. Centring let a tall
        // transcript grow past both edges, over the header and the terminal.
        let content = div()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .overflow_hidden()
            .when(chat_visible, |s| {
                s.child(if self.index == 0 {
                    self.draft(window, cx)
                } else {
                    let room = viewport.height
                        - px(CHROME + PROMPT_CHROME)
                        - extra
                        - term_height
                        - editor_height;
                    self.conversation(
                        editor_height,
                        size(chat_width, room),
                        (fit.margin, fit.pictures),
                        (card.as_ref(), form, said.take_if(|_| near), plan),
                        window,
                        cx,
                    )
                })
            })
            .when(split, |s| s.child(dock::divider(cx)))
            .when(p.dock.is_some(), |s| {
                s.child(self.dock(dock_size, space, window, cx))
            });
        let mut grid = None;
        let open = self.page.as_ref();
        if let Some(open) = open {
            head = self.page_head(open, fit.head, window, cx);
        }
        let body = open.map(|open| match &open.page {
            Page::Activity => self.activity_page(open, window, cx),
            Page::Settings(state) => self.settings_view(open, state, space, window, cx),
        });
        let list = self
            .picker
            .as_ref()
            .map(|it| self.picker_panel(it, space, window, cx));
        let page = column()
            .flex_1()
            .h_full()
            .bg(SURFACE_PANEL)
            .overflow_hidden()
            .rounded(px(12.))
            .border_1()
            .border_color(BORDER_SUBTLE)
            .when(open.is_some(), |s| s.key_context("Page"))
            .child(head)
            .children(self.find_bar(area, fit.row, cx))
            .children(self.replace_bar(fit.row, cx))
            .when(self.manage && self.index != 0, |s| s.child(tools))
            .when(!self.covered() && !p.work.expanded, |d| d.child(content))
            .children(match (body, list) {
                (Some(body), Some(list)) => Some(self.cover(body, list, cx).into_any_element()),
                (body, list) => body.or(list.map(IntoElement::into_any_element)),
            })
            // Above the terminal, because the shell keeps Tab once it has focus.
            .children(said.as_mut().and_then(|said| said.problem.take()))
            .when(!self.covered() && p.work.panel, |d| {
                d.child(self.terminal_panel(term_height, area, window, cx, &mut grid))
            })
            .children(said.and_then(|said| said.notice));
        #[cfg(feature = "window-trial")]
        let page = page.on_children_prepainted(window_trial::interaction::measure_page);
        macro_rules! handle {
            ($action:ty,$cmd:expr) => {
                cx.listener(|app, _: &$action, window, cx| app.act($cmd, window, cx))
            };
        }
        let still = self.awaits_answer(window);
        let slide = move |list: Div, at: f32| list.left(-width * (1. - at));
        areas::hear(question::followed(row()), cx)
            .size_full()
            .capture_any_mouse_up(cx.listener(|app, _, _, _| app.keep_dragged()))
            // The hand may have left the window with the edge.
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|app, _, _, _| app.keep_dragged()),
            )
            .key_context("Axio")
            .capture_any_mouse_down(|event, _, cx| turns::stop::any_mouse_down(event, cx))
            // The editor can own keyboard focus while the pointer is over the grid.
            .when_some(grid, |s, frame: std::rc::Rc<terminal::Frame>| {
                s.on_modifiers_changed(cx.listener(
                    move |app, e: &gpui::ModifiersChangedEvent, window, cx| {
                        if e.modifiers != gpui::Modifiers::secondary_key(cx) {
                            app.grid_press = None;
                        }
                        frame.hover(app, window.mouse_position(), e.modifiers, cx);
                    },
                ))
            })
            .bg(SURFACE_CANVAS)
            .text_color(TEXT_PRIMARY)
            .text_size(type_size(13.))
            .track_focus(&self.focus)
            .map(|view| {
                #[cfg(axio_appkit)]
                let view = view
                    .on_action(|_: &Undo, _, cx| editor::history(false, cx))
                    .on_action(|_: &Redo, _, cx| editor::history(true, cx));
                view
            })
            .on_action(handle!(
                ShowTerminal,
                Command::Terminal(terminal::Command::Toggle)
            ))
            .on_action(cx.listener(|app, _: &AddOutput, window, cx| {
                app.act(
                    Command::Terminal(terminal::Command::AddOutput(app.output_target(cx))),
                    window,
                    cx,
                );
            }))
            .on_action(cx.listener(|app, _: &OpenOutput, window, cx| {
                app.act(
                    Command::Terminal(terminal::Command::OpenOutput(app.output_target(cx))),
                    window,
                    cx,
                );
            }))
            .on_action(handle!(
                TallerTerminal,
                Command::Terminal(terminal::Command::Taller)
            ))
            .on_action(handle!(
                ShorterTerminal,
                Command::Terminal(terminal::Command::Shorter)
            ))
            .on_action(handle!(
                ResetTerminal,
                Command::Terminal(terminal::Command::Reset)
            ))
            .on_action(handle!(ShowFiles, Command::Files(files::Command::Toggle)))
            .on_action(handle!(
                ShowChanges,
                Command::Changes(changes::Command::Toggle)
            ))
            .on_action(handle!(FindChat, Command::Chats(chats::Command::Search)))
            .on_action(handle!(JumpLatest, Command::Chats(chats::Command::Latest)))
            .on_action(cx.listener(|app, _: &SubmitField, window, cx| {
                if app.input == Some(Field::Rename) {
                    app.act(Command::Chats(chats::Command::ApplyTitle), window, cx);
                } else if app.input == Some(Field::Search) && !app.archived {
                    let query = app.field.text();
                    if query.trim().is_empty() {
                        return;
                    }
                    let shown = (app.index, app.project().selected);
                    let first = group::homes(&app.projects).find_map(|home| {
                        let rows = group::rows(&app.projects, home, &query, false, shown);
                        rows.first().copied()
                    });
                    if let Some((i, n)) = first {
                        app.act(Command::Chats(chats::Command::Show(i, n)), window, cx);
                    } else if app.index != 0 {
                        let query = query.trim().to_lowercase();
                        let home = group::home(&app.projects, app.index);
                        let saved = group::saved(&app.projects, home, &query, false, app.index);
                        if let Some(&(i, row)) = saved.first() {
                            app.act(
                                Command::Chats(chats::Command::Restore(i, row.id.clone())),
                                window,
                                cx,
                            );
                        } else {
                            app.act(Command::Chats(chats::Command::SearchSaved), window, cx);
                        }
                    }
                }
            }))
            .on_action(handle!(
                QuickOpen,
                Command::Files(files::Command::QuickOpen)
            ))
            .on_action(handle!(
                SwitchWorktree,
                Command::Worktrees(worktrees::Command::Switch)
            ))
            .on_action(handle!(
                InsertPath,
                Command::Prompt(prompt::Command::InsertPath)
            ))
            .on_action(handle!(Commands, Command::Commands))
            .on_action(handle!(
                Settings,
                Command::Settings(settings::Command::Open)
            ))
            .on_action(handle!(Shortcuts, Command::Shortcuts))
            .on_action(handle!(NewFile, Command::Files(files::Command::New)))
            .on_action(handle!(
                NewFolder,
                Command::Files(files::Command::NewFolder)
            ))
            .on_action(handle!(MoveFile, Command::Files(files::Command::Move)))
            .on_action(handle!(DeleteFile, Command::Files(files::Command::Delete)))
            .on_action(handle!(
                NextReview,
                Command::Activity(crate::activity::Command::NextReview)
            ))
            .on_action(handle!(
                NextUnread,
                Command::Activity(crate::activity::Command::NextUnread)
            ))
            .on_action(cx.listener(|app, _: &PickPrevious, window, cx| {
                app.update_picker(-1, window, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|app, _: &PickNext, window, cx| {
                app.update_picker(1, window, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|app, _: &PickPageUp, window, cx| {
                app.page_picker(false, window, cx);
            }))
            .on_action(cx.listener(|app, _: &PickPageDown, window, cx| {
                app.page_picker(true, window, cx);
            }))
            .on_action(cx.listener(|app, _: &NextQuestion, window, cx| {
                // Sending takes a press of its own.
                let asked = app.project().chat().agent.questions();
                if let Some((run, it)) = asked.filter(|(_, it)| !it.last())
                    && app.answer_for == Some((run, it.request, it.at))
                    && app.answer.focused(window, cx)
                    && app.has_read(run, it.request)
                {
                    let next =
                        Command::Turns(turns::Command::TurnQuestion(run, it.request, it.at, true));
                    app.act(next, window, cx);
                }
            }))
            .on_action(cx.listener(|app, _: &PickSelected, window, cx| {
                app.once(prompt::send_key::Once::Choose, window, cx);
            }))
            .on_action(cx.listener(|app, _: &PrioritizeFollowUp, window, cx| {
                app.once(prompt::send_key::Once::MakeNext, window, cx);
            }))
            .on_action(cx.listener(|app, _: &RemoveFollowUp, window, cx| {
                app.update_picker(0, window, cx);
                if let Some(item) = app
                    .picker
                    .as_ref()
                    .and_then(crate::picker::Picker::selected_follow_up)
                {
                    app.act(
                        Command::Prompt(prompt::Command::RemoveFollowUp(item)),
                        window,
                        cx,
                    );
                }
            }))
            .on_action(handle!(StartChat, Command::Chats(chats::Command::New)))
            .on_action(handle!(CancelField, Command::CancelField))
            .map(|view| Self::hear_ask(view, cx))
            .on_action(handle!(StopAgent, Command::Turns(turns::Command::Stop)))
            .on_action(handle!(Open, Command::Chats(chats::Command::Pick)))
            .on_action(handle!(Save, Command::Files(files::Command::Save)))
            .on_action(handle!(SaveAll, Command::Files(files::Command::SaveAll)))
            .on_action(handle!(
                CloseOtherSaved,
                Command::Files(files::Command::CloseOtherSaved)
            ))
            .on_action(handle!(CopyTo, Command::Files(files::Command::CopyTo)))
            .on_action(handle!(
                ActivityList,
                Command::Activity(crate::activity::Command::List)
            ))
            .on_action(handle!(
                DraftRecovery,
                Command::Prompt(prompt::Command::DraftRecovery)
            ))
            .on_action(handle!(
                CloseProject,
                Command::Chats(chats::Command::CloseProject)
            ))
            .on_action(handle!(
                RemoveProject,
                Command::Chats(chats::Command::RemoveProject)
            ))
            .on_action(handle!(
                SaveDraft,
                Command::Prompt(prompt::Command::SaveDraft)
            ))
            .on_action(handle!(
                RecoverDraft,
                Command::Prompt(prompt::Command::RecoverDraft)
            ))
            .on_action(handle!(Recover, Command::Prompt(prompt::Command::Recover)))
            .on_action(handle!(GoToLine, Command::Files(files::Command::GoToLine)))
            .on_action(handle!(
                GoToSymbol,
                Command::Files(files::Command::GoToSymbol)
            ))
            .on_action(handle!(
                LocationBack,
                Command::Files(files::Command::LocationBack)
            ))
            .on_action(handle!(
                LocationForward,
                Command::Files(files::Command::LocationForward)
            ))
            .on_action(handle!(NextFile, Command::Files(files::Command::Next)))
            .on_action(handle!(
                PreviousFile,
                Command::Files(files::Command::Previous)
            ))
            .on_action(handle!(CloseFile, Command::Files(files::Command::Close)))
            .on_action(handle!(ReopenFile, Command::Files(files::Command::Reopen)))
            .on_action(handle!(Review, Command::Files(files::Command::Review)))
            .on_action(handle!(Reload, Command::Files(files::Command::Reload)))
            .on_action(handle!(FocusChat, Command::Prompt(prompt::Command::Draft)))
            .on_action(handle!(FocusFile, Command::Files(files::Command::Focus)))
            .on_action(
                cx.listener(|app, _: &FocusNext, window, cx| app.step_with_tab(true, window, cx)),
            )
            .on_action(cx.listener(|app, _: &FocusPrevious, window, cx| {
                app.step_with_tab(false, window, cx)
            }))
            .on_action(
                cx.listener(|app, _: &NextRegion, window, cx| app.change_region(true, window, cx)),
            )
            .on_action(cx.listener(|app, _: &PreviousRegion, window, cx| {
                app.change_region(false, window, cx)
            }))
            .on_action(handle!(Sidebar, Command::Sidebar))
            .on_action(handle!(Close, Command::Close))
            .on_action(handle!(CloseWindow, Command::CloseWindow))
            .on_action(handle!(Quit, Command::CloseWindow))
            .on_action(handle!(LargerText, Command::LargerText))
            .on_action(handle!(SmallerText, Command::SmallerText))
            .on_action(handle!(DefaultText, Command::DefaultText))
            .on_action(handle!(Narrower, Command::Narrower))
            .on_action(handle!(Wider, Command::Wider))
            .when(self.layout.sidebar, |s| {
                let list = self.navigation(width, viewport.height < px(600.), window, cx);
                let list = div().relative().h_full().flex_shrink_0().child(list);
                s.child(motion::glide(SIDEBAR, true, still, list, slide))
                    .child(
                        div()
                            .id("sidebar-divider")
                            .w(px(6.))
                            .h_full()
                            .flex_shrink_0()
                            .cursor_col_resize()
                            .hover(|s| s.bg(SURFACE_GRIP))
                            .on_drag(ResizeSidebar, |_, _, _, cx| cx.new(|_| gpui::EmptyView))
                            .on_drag_move::<ResizeSidebar>(cx.listener(
                                |app, ev: &gpui::DragMoveEvent<ResizeSidebar>, window, cx| {
                                    app.layout.sidebar_width = sidebar_width(
                                        ev.event.position.x + px(3.),
                                        window.viewport_size().width,
                                    );
                                    app.choices.dragged = Some("sidebar");
                                    cx.notify();
                                },
                            )),
                    )
            })
            .child(
                row()
                    .h_full()
                    .min_w_0()
                    .flex_1()
                    .py(px(7.))
                    .pr(px(7.))
                    .when(!self.layout.sidebar, |s| s.pl(px(7.)))
                    .child(page),
            )
            // The page has the whole width at once, and only this slides away over it.
            .when(!self.layout.sidebar, |s| {
                let gone = div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .w(width)
                    .bg(sidebar::fill())
                    // A press on it is not for what it still covers.
                    .occlude();
                #[cfg(feature = "navigation-trial")]
                let gone = gone
                    .child(div().size_full())
                    .on_children_prepainted(runner::watch("sidebar-gone".into()));
                s.child(motion::glide(SIDEBAR, false, still, gone, slide))
            })
    }
}
