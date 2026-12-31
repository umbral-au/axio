pub mod queue;
mod review;
mod turn;
mod unheard;
use super::*;
#[cfg(all(unix, test))]
pub use crate::process::ignoring_interrupts;
pub use crate::process::{default_interrupt, own_session};
use crate::{
    pictures::Message,
    project::{Buffer, Chat},
};
use changes::{Activity, outdates};
#[cfg(test)]
pub(super) use review::{foreign_again, ready_action};
use std::{collections::BTreeMap, time::Duration};
#[cfg(test)]
use turn::{access, consent_detail, searching};

pub(crate) fn returned_notice(mut messages: impl Iterator<Item = String>) -> Option<String> {
    let first = messages.next()?;
    let count = 1 + messages.count();
    Some(if count == 1 {
        first
    } else {
        format!(
            "{count} messages didn’t arrive. Each is in its conversation. Any newer drafts are unchanged."
        )
    })
}

#[test]
fn one_update_reports_all_the_messages_that_came_back() {
    let notice = |items: &[&str]| returned_notice(items.iter().map(|s| s.to_string()));
    assert_eq!(notice(&[]), None);
    let one = "Harbour didn’t get your message. It’s back in the message box.";
    assert_eq!(notice(&[one]).as_deref(), Some(one));
    assert_eq!(
        notice(&[one, "Reef didn’t get your message."]).as_deref(),
        Some(
            "2 messages didn’t arrive. Each is in its conversation. Any newer drafts are unchanged."
        )
    );
}

pub struct Work {
    pub chats: Vec<Chat>,
    /// The latest look at the models of this project. It may end meanwhile.
    pub look: std::sync::Weak<()>,
    pub terminals: terminal::Terminals,
    pub panel: bool,
    pub expanded: bool,
}
impl Default for Work {
    fn default() -> Self {
        Self {
            chats: vec![Chat::default()],
            look: Default::default(),
            terminals: Default::default(),
            panel: false,
            expanded: false,
        }
    }
}
pub(super) fn pending_edit(root: &Path, buffers: &BTreeMap<String, Buffer>, target: &Path) -> bool {
    let resolved = std::cell::OnceCell::new();
    buffers.iter().any(|(name, buffer)| {
        if !buffer.dirty() && buffer.conflict.is_none() {
            return false;
        }
        let path = root.join(name);
        path == target
            || resolved
                .get_or_init(|| target.canonicalize().ok())
                .as_ref()
                .is_some_and(|file| path.canonicalize().is_ok_and(|actual| &actual == file))
    })
}

/// Whether an action that waits can change a file that has unsaved edits.
/// Another agent only has a text for it, so each file that it names counts.
pub(super) fn meets_edits(
    root: &Path,
    buffers: &BTreeMap<String, Buffer>,
    review: &agent::Review,
) -> bool {
    if !review.changes() {
        return false;
    }
    if review.other.is_none() {
        return pending_edit(root, buffers, &root.join(&review.path));
    }
    let flat = |text: &str| text.replace('\\', "/").to_lowercase();
    let text = flat(&review.preview);
    // A name like this is not written as it is.
    let coded = |c: char| agent::review_text::hidden(c) || c.is_whitespace() && c != ' ';
    // An edit starts with its path, which can lead to the file through a link.
    let first = review.preview.lines().next().unwrap_or_default();
    pending_edit(root, buffers, &root.join(first))
        || buffers.iter().any(|(name, buffer)| {
            (buffer.dirty() || buffer.conflict.is_some())
                && (review.missing().is_some()
                    || name.contains(coded)
                    || text.contains(&flat(name)))
        })
}

impl Project {
    pub fn has_pending_edit(&self, target: &Path) -> bool {
        pending_edit(&self.root, &self.buffers, target)
    }

    pub fn visible_turn(&self) -> Option<u64> {
        if self.chat().agent.running() {
            return self.chat().agent.target();
        }
        let mut active = self.work.chats.iter().filter(|c| c.agent.running());
        let target = active.next()?.agent.target();
        if active.next().is_some() {
            None
        } else {
            target
        }
    }
}

impl Work {
    pub fn active_count(&self) -> usize {
        self.chats.iter().filter(|c| c.agent.running()).count()
    }
    pub fn running(&self) -> bool {
        self.chats.iter().any(|c| c.agent.running())
    }
    pub fn busy(&self) -> bool {
        self.running() || self.terminals.running()
    }
}

pub fn scripted() -> bool {
    std::env::var_os("AXIO_DEV_SCRIPT").is_some_and(|p| !p.is_empty())
}

pub fn executable() -> std::io::Result<PathBuf> {
    let path = std::env::current_exe()?;
    #[cfg(not(target_os = "macos"))]
    {
        Ok(path.with_file_name(if cfg!(windows) { "axio.exe" } else { "axio" }))
    }
    #[cfg(target_os = "macos")]
    {
        let contents = path
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| std::io::Error::other("Missing application bundle"))?;
        Ok(contents.join("Helpers/axio"))
    }
}

impl Axio {
    pub fn work(&self) -> &Work {
        &self.project().work
    }
    pub fn work_mut(&mut self) -> &mut Work {
        &mut self.project_mut().work
    }
    /// Every chat, also those of turns whose project is not open.
    pub fn chats(&self) -> impl Iterator<Item = &Chat> {
        let open = self.projects.iter().flat_map(|p| &p.work.chats);
        open.chain(self.returned.iter().map(|r| &r.chat))
    }
    pub fn chats_mut(&mut self) -> impl Iterator<Item = &mut Chat> {
        let open = self.projects.iter_mut().flat_map(|p| &mut p.work.chats);
        open.chain(self.returned.iter_mut().map(|r| &mut r.chat))
    }
    pub fn watch_work(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.watching {
            return;
        }
        self.watching = true;
        cx.spawn_in(window, async move |this, cx| {
            let mut delay = 16;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(delay))
                    .await;
                let Ok(next) = this.update_in(cx, |app, window, cx| {
                    let active = window.is_window_active();
                    let visible = app.shows_chat(window);
                    let mut redraw = false;
                    let mut partner_changed = false;
                    let mut draining = false;
                    let mut unsaved = false;
                    let mut refresh = false;
                    let mut signal = false;
                    let mut replies = Vec::new();
                    let mut moved = Vec::new();
                    for (i, p) in app.projects.iter_mut().enumerate() {
                        let mut ended = false;
                        let mut assigned = Vec::new();
                        let work = &mut p.work;
                        for (n, chat) in work.chats.iter_mut().enumerate() {
                            let running = chat.agent.running();
                            let before = chat.waiting();
                            #[cfg(axio_appkit)]
                            let waiting = chat.agent.asks().is_some();
                            let writes = chat.agent.writes();
                            let changed = chat.agent.pump();
                            if chat.agent.writes() != writes {
                                p.changes.stale |= outdates(Activity::Wrote);
                                refresh |= i == app.index && p.dock == Some(Dock::Changes);
                            }
                            // Before anything counts or announces a review.
                            let approved = chat.agent.approve_unasked(|review| {
                                meets_edits(&p.open.root, &p.open.buffers, review)
                            });
                            if changed || approved {
                                if chat.remember_pending && chat.agent.session.is_some() {
                                    assigned.push(n);
                                }
                                redraw = true;
                                #[cfg(axio_appkit)]
                                if !waiting && chat.agent.asks().is_some() {
                                    transcript::announce("An agent needs you.");
                                }
                            }
                            if running && !chat.agent.running() {
                                ended = true;
                                chat.turn_ended();
                                replies.push((i, n, before));
                                p.changes.stale |= outdates(Activity::TurnEnded);
                                #[cfg(axio_appkit)]
                                if let Some(answer) = chat.agent.history.last() {
                                    transcript::announce(&transcript::reply_announcement(
                                        chat, answer,
                                    ));
                                }
                            }
                            signal |= attention::needed(active, before, chat.waiting());
                        }
                        let update = work.terminals.pump();
                        draining |= update.active;
                        if i == app.index {
                            partner_changed = update.partner_changed && work.panel;
                            if update.redraw && work.panel {
                                app.grid_link = false;
                                redraw = true;
                            }
                            refresh |= update.refresh;
                        }
                        for n in assigned {
                            let kept = drafts::data_dir()
                                .and_then(|data| p.remember_chat(&data, n, drafts::now()));
                            unsaved |= !matches!(kept, Ok(false));
                        }
                        if ended {
                            refresh |= i == app.index;
                        }
                        if ended || update.refresh {
                            moved.push(i);
                        }
                    }
                    for i in moved {
                        app.refresh_branch(i, cx);
                    }
                    for turn in &mut app.returned {
                        let before = turn.chat.waiting();
                        redraw |= turn.pump();
                        signal |= attention::needed(active, before, turn.chat.waiting());
                    }
                    redraw |= app.heard();
                    redraw |= app.stop_is_over();
                    redraw |= app
                        .asked
                        .as_mut()
                        .is_some_and(|asked| asked.ripens(std::time::Instant::now()));
                    app.read_earlier(window, cx);
                    // Output on the other side does not change the hovered location.
                    if partner_changed
                        && app.find.output.is_none()
                        && app.fits_terminal_pair(window, cx)
                    {
                        redraw = true;
                    }
                    let returned = replies
                        .iter()
                        .filter_map(|&(i, n, _)| app.return_message(i, n, cx));
                    if let Some(said) = returned_notice(returned) {
                        app.tell(said);
                    }
                    let waits = app.send_due(window, cx);
                    for (i, n, before) in replies {
                        let away = !visible || (i, n) != (app.index, app.project().selected);
                        let chat = &mut app.projects[i].work.chats[n];
                        // If the queue goes on, the last reply is the news.
                        chat.unread = away && !chat.moves_on();
                        signal |= attention::needed(active, before, chat.waiting())
                            && chat
                                .agent
                                .history
                                .last()
                                .is_some_and(|answer| answer.status != "Stopped");
                    }
                    if signal && !app.quiet {
                        window.request_attention();
                    }
                    app.watch_agents(window, cx);
                    app.show_arrivals(redraw, window, cx);
                    let busy = waits
                        || app.expects_turns()
                        || app.notifications_gather()
                        || app.projects.iter().any(|p| p.work.busy());
                    app.show_waiting(window, cx);
                    if refresh {
                        app.refresh_visible(window, cx);
                    }
                    if unsaved {
                        app.fail("Some chat settings could not be saved. Check project settings.");
                    }
                    if redraw {
                        if let Some(picker) = &mut app.picker
                            && let Some(filter) = picker.activity_filter()
                            && filter != activity::Filter::All
                        {
                            picker.filter_activity(filter, &app.projects, &app.returned);
                        }
                        cx.notify();
                    }
                    app.watching = busy;
                    if !busy {
                        0
                    } else if redraw || draining {
                        16
                    } else {
                        delay.saturating_mul(2).min(80)
                    }
                }) else {
                    break;
                };
                if next == 0 {
                    break;
                }
                delay = next;
            }
        })
        .detach();
    }
}

pub(super) const PROVIDER: &str = "The provider may receive your prompt, its pictures, your conversation, project instructions and saved files, including hidden files such as .env. Usage may incur charges.\n\nAxio saves the session locally. Tool results go back to the provider.";
pub(super) const ACCESS: &str = "Read only blocks edits and commands. Review actions asks before each file change or shell command, unless you allowed that same command in this chat and web search is off. Work without asking lets the agent change files in this folder and run any command with your account, including ones that reach other folders or the network. Your deny rules still apply. Undo covers its file edits, not its commands.";
const NO_GIT: &str =
    "This folder isn't in Git, so there is no simple way back from what a command changes.";
const WITH_A_KEY: &str = "With an OpenAI or Anthropic API key, a message gets at most 5 searches, each about $0.01 plus tokens. What it finds can count as tokens at each step of that answer, but not in later messages.";
const WITH_A_PLAN: &str = "With a ChatGPT plan, searches use up the plan, and OpenAI doesn't say how much. They read OpenAI's saved copies of pages, which can be out of date. It only works with models that OpenAI's documentation lists for web search.\n\nA message on the plan gets at most 5 searches too, but only Axio counts them. Within one reply it can stop a sixth search only after it has started. The reply then ends unfinished.";

const UNSEARCHES: &str = "Web search is on for this chat. Work without asking switches it off.";
const UNSEARCHED: &str = "Web search is off now, because this chat works without asking.";
const ALLOWING: &str = "It runs now. From then on Axio runs exactly this command without asking when the agent wants it in this chat, until you close the project. It asks again while web search is on. The command can do something else once the files it uses have changed.\n\nIt runs with your account permissions, including access beyond this folder. Output can go to the provider. Your deny rules still apply.";
const MODES: [(&str, agent::Mode); 3] = [
    ("Read only", agent::Mode::ReadOnly),
    ("Review actions", agent::Mode::Review),
    ("Work without asking", agent::Mode::Alone),
];
const REMEMBERED: &str = "Axio remembers this for this chat and new chats in this folder until you close the project. It asks again if you change provider.";

#[test]
fn consent_distinguishes_checkouts_and_explains_hidden_file_access() {
    let one = consent_detail(std::path::Path::new("/work/one/example"));
    let two = consent_detail(std::path::Path::new("/work/two/example"));
    assert_ne!(one, two);
    assert!(one.contains("/work/one/example"));
    assert!(one.contains("hidden files"));
    assert!(one.contains("provider"));
    assert!(one.contains(NO_GIT));
}

#[test]
fn a_folder_in_git_or_below_one_has_a_way_back() {
    let base = crate::project::fixture();
    let inside = base.join("crates/tide");
    std::fs::create_dir_all(&inside).unwrap();
    assert!(consent_detail(&inside).contains(NO_GIT));
    std::fs::create_dir(base.join(".git")).unwrap();
    for folder in [&*base, &inside] {
        assert_eq!(access(folder), ACCESS);
    }
}

#[test]
fn the_question_about_web_search_says_what_this_kind_of_model_costs() {
    let (key, plan) = (
        searching(Some("openai:gpt-tide")),
        searching(Some("chatgpt:gpt-tide")),
    );
    assert!(key.contains("$0.01") && !key.contains("ChatGPT"), "{key}");
    assert!(plan.contains("use up the plan") && !plan.contains("$0.01"));
    assert!(plan.contains("only after it has started"), "{plan}");
    let either = searching(None);
    assert!(either.contains(WITH_A_KEY) && either.contains(WITH_A_PLAN));
}
