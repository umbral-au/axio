//! Removing a worktree asks once if all work in it is saved elsewhere, and
//! twice if some is not. While something still uses the folder, or Axio can't
//! tell, there is nothing to agree to.
use super::switch::{self as worktrees, Destination};
use crate::*;
use changes::worktrees::lost::{self, Way};
use changes::worktrees::remove::{self, Kind, MISSING, Plan, Reason, Verdict};
use changes::worktrees::trash::Trash;
use changes::worktrees::{Worktree, list, own_data, same, within};
use std::collections::BTreeSet;
use std::sync::Arc;

const CHATS: &str = "Its saved chats stay in Axio’s data folder, but a chat opens only in the folder it belongs to.";
const CLOSES: &str = "The project closes in this window first.";
const REOPEN: &str = "The project is closed. Use Switch worktree to open it again.";
const SPACE: &str = "Emptying the Trash frees the space.";
const COPIED: &str = "Copied. Run it in a terminal, and then refresh Changes.";
const NOTHING_THERE: &str = "Nothing is at this place now. Keep Git’s record if you moved the folder, or if it is on a disk that isn’t connected. Without it Git no longer knows the folder.";

/// One question. Without a `yes` it only tells.
struct Question {
    title: String,
    detail: String,
    no: &'static str,
    yes: Option<&'static str>,
    /// Every name, where the detail has only the first ones.
    all: Option<(&'static str, String)>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Answer {
    Yes,
    All,
}

impl Question {
    /// Every button apart from the one that does nothing.
    fn answers(&self) -> Vec<(&'static str, Answer)> {
        let yes = self.yes.map(|label| (label, Answer::Yes));
        let all = self.all.as_ref().map(|(label, _)| (*label, Answer::All));
        yes.into_iter().chain(all).collect()
    }

    /// The only place that asks. Nothing means no.
    fn ask(
        &self,
        window: &mut Window,
        cx: &mut Context<Axio>,
    ) -> impl Future<Output = Option<Answer>> + use<> {
        let answers = self.answers();
        decision::ask_or(self.no, &self.title, &self.detail, answers, window, cx)
    }
}

fn every(reasons: &[Reason]) -> Option<(&'static str, String)> {
    let label = match reasons.iter().all(|r| r.names.len() == r.count) {
        true => "Show all names",
        false => "Show more names",
    };
    let all: Vec<_> = reasons.iter().map(Reason::all).collect();
    let cut = reasons.iter().any(Reason::cut);
    cut.then(|| (label, all.join("\n\n")))
}

fn next_step(kind: Kind) -> &'static str {
    match kind {
        Kind::Turn => "Wait for it to finish, or stop it.",
        Kind::Terminal => "Close the terminal.",
        Kind::Edit => "Save the file or undo its edits.",
        Kind::Message => "Send it, move it to another chat or clear it.",
        Kind::Program => "Close it, or let it leave the folder.",
        Kind::Lock => "Run git worktree unlock in a terminal if you no longer need the lock.",
        Kind::Busy => "Let Git finish, then try again.",
        Kind::Worktree => "Remove what is inside first.",
        Kind::Submodule => {
            "Git keeps its history in the record of the worktree, and that doesn’t go to the Trash. Save the work in it, then use git worktree remove --force in a terminal."
        }
        _ => "",
    }
}

/// How a folder becomes a worktree again. The only answer copies the command.
fn way_back(folder: &Path, way: &Way) -> Question {
    let command = way.command.as_ref();
    let command = command.map_or(String::new(), |command| format!("\n\n{command}"));
    Question {
        title: lost::TITLE.into(),
        detail: format!("{}\n\n{}{command}", folder.display(), way.text),
        no: if way.command.is_some() {
            "Not now"
        } else {
            "Done"
        },
        yes: way.command.as_ref().map(|_| "Copy command"),
        all: None,
    }
}

fn lines<'a>(reasons: impl IntoIterator<Item = &'a Reason>) -> String {
    let lines: Vec<_> = reasons.into_iter().map(Reason::line).collect();
    lines.join("\n")
}

/// Says why Axio keeps the worktree or its record, whatever the user would
/// answer.
fn kept(what: &str, folder: &Path, reasons: &[Reason]) -> Question {
    let (ahead, lost): (Vec<_>, Vec<_>) = reasons.iter().partition(|r| r.kind.blocks());
    let mut detail = folder.display().to_string();
    for reason in ahead {
        detail.push_str(&format!(
            "\n\n{}.\n{}",
            reason.line(),
            next_step(reason.kind)
        ));
    }
    if !lost.is_empty() {
        let lost = lines(lost);
        detail.push_str(&format!(
            "\n\nIt also holds work that is only there:\n{lost}"
        ));
    }
    Question {
        title: format!("Axio keeps this {what} for now"),
        detail,
        no: "Done",
        yes: None,
        all: every(reasons),
    }
}

/// What to ask before the plan is carried out. Each needs its own yes.
fn questions(plan: &Plan, open: bool) -> Vec<Question> {
    let folder = plan.row.path.display();
    let name = worktrees::title(&plan.row);
    let gone = plan.row.gone;
    let mut notes = plan.notes.clone();
    notes.push(CHATS.into());
    if open {
        notes.push(CLOSES.into());
    }
    if !gone {
        notes.push(SPACE.into());
    }
    let notes = notes.join("\n");
    match &plan.verdict {
        Verdict::Saved if gone => vec![Question {
            title: format!("Remove Git’s record of {name}?"),
            detail: format!("{folder}\n\n{NOTHING_THERE}\n\n{notes}"),
            no: "Cancel",
            yes: Some("Remove record"),
            all: None,
        }],
        Verdict::Saved => {
            let last = plan.row.path.file_name().unwrap_or_default();
            vec![Question {
                title: format!("Move the folder {} to the Trash?", last.to_string_lossy()),
                detail: format!(
                    "{folder}\n\nAxio found no work that is only in this folder.\n{notes}"
                ),
                no: "Cancel",
                yes: Some("Move to Trash"),
                all: None,
            }]
        }
        Verdict::Unsaved(reasons) if reasons.iter().any(|r| r.kind.blocks()) => {
            let what = if gone { "record" } else { "worktree" };
            vec![kept(what, &plan.row.path, reasons)]
        }
        Verdict::Unsaved(reasons) if gone => {
            let lost = lines(reasons);
            vec![
                Question {
                    title: format!("Git’s record of {name} holds work that isn’t saved"),
                    detail: format!("{folder}\n\n{NOTHING_THERE}\n\n{lost}\n\n{notes}"),
                    no: "Keep record",
                    yes: Some("Remove record…"),
                    all: every(reasons),
                },
                Question {
                    title: "Delete this work for good?".into(),
                    detail: format!(
                        "These go with Git’s record of {name}:\n\n{lost}\n\nYou can’t undo this. Axio looks once more before it removes the record, and stops if anything changed."
                    ),
                    no: "Cancel",
                    yes: Some("Remove record"),
                    all: every(reasons),
                },
            ]
        }
        Verdict::Unsaved(reasons) => {
            let (lost, moved): (Vec<_>, Vec<_>) = reasons.iter().partition(|r| r.kind.recorded());
            let mut goes = Vec::new();
            if !moved.is_empty() {
                goes.push(format!(
                    "These go to the Trash with {name} and stay there until you empty it:\n\n{}",
                    lines(moved)
                ));
            }
            if !lost.is_empty() {
                goes.push(format!(
                    "These don’t go to the Trash. They are gone for good:\n\n{}",
                    lines(lost.iter().copied())
                ));
            }
            vec![
                Question {
                    title: format!("{name} has work that isn’t saved"),
                    detail: format!(
                        "{folder}\n\n{}\n\nKeep the folder to commit this work or copy it elsewhere first.\n\n{notes}",
                        lines(reasons)
                    ),
                    no: "Keep folder",
                    yes: Some("Move to Trash…"),
                    all: every(reasons),
                },
                Question {
                    title: if lost.is_empty() {
                        "Move this work to the Trash?".into()
                    } else {
                        format!("Lose a part of the work in {name} for good?")
                    },
                    detail: format!(
                        "{}\n\nAxio looks once more before it moves the folder, and stops if anything changed.",
                        goes.join("\n\n")
                    ),
                    no: "Cancel",
                    yes: Some("Move to Trash"),
                    all: every(reasons),
                },
            ]
        }
        Verdict::Unknown(why) if gone => vec![Question {
            title: format!("Axio can’t tell whether {name} is saved"),
            detail: format!(
                "{folder}\n\n{why}\nNothing was removed. To remove Git’s record yourself, run this in a terminal:\n\n{}\n\nGit deletes it for good and doesn’t ask about work in it.",
                plan.command()
            ),
            no: "Keep record",
            yes: None,
            all: None,
        }],
        Verdict::Unknown(why) => vec![Question {
            title: format!("Axio can’t tell whether {name} is saved"),
            detail: format!(
                "{folder}\n\n{why}\nNothing was removed. Check the folder yourself. To remove it, run this in a terminal:\n\n{}\n\nGit deletes it for good and doesn’t ask about ignored files.",
                plan.command()
            ),
            no: "Keep folder",
            yes: None,
            all: None,
        }],
    }
}

/// What to say after it worked.
fn removed(plan: &Plan) -> String {
    let mut done = match plan.row.gone {
        true => "Removed Git’s record of the worktree.".to_owned(),
        false => format!(
            "Moved the worktree to the Trash ({}). {SPACE}",
            remove::size(plan.bytes)
        ),
    };
    if !plan.row.branch.is_empty() {
        let name = worktrees::title(&plan.row);
        done.push_str(&format!(" The branch {name} stays."));
    }
    done
}

/// What this window still does with the folder.
pub(super) fn uses(
    projects: &[Project],
    away: &[meanwhile::Returned],
    folder: &Path,
) -> Vec<Reason> {
    let (mut turns, mut terminals) = (Vec::new(), Vec::new());
    let (mut edits, mut messages) = (Vec::new(), Vec::new());
    for project in projects.iter().filter(|p| !p.root.as_os_str().is_empty()) {
        // The main folder can hold the worktree, and have its files open.
        let open = project.buffers.iter();
        edits.extend(
            open.filter(|(name, b)| b.dirty() && within(&project.root.join(name), folder))
                .map(|(name, _)| name.clone()),
        );
        if !within(&project.root, folder) {
            continue;
        }
        for chat in &project.work.chats {
            let running = chat.agent.running();
            if running {
                turns.push(chat.label());
            }
            // The prompt of a running turn is on its way, not waiting.
            let unsent = !running && chat.agent.pending_prompt().is_some();
            if unsent || chat.has_draft() || !chat.follow_ups.is_empty() {
                messages.push(chat.label());
            }
        }
        let tabs = &project.work.terminals;
        let shells = tabs.list().filter(|(_, _, running)| *running);
        terminals.extend(
            shells.map(|(_, id, _)| tabs.label(id).unwrap_or(tabs.shell_name(id)).to_owned()),
        );
    }
    turns.extend(
        away.iter()
            .filter(|turn| turn.chat.agent.running() && within(&turn.root, folder))
            .map(|turn| turn.chat.label()),
    );
    let mut reasons = vec![
        Reason::new(Kind::Turn, turns),
        Reason::new(Kind::Terminal, terminals),
        Reason::new(Kind::Edit, edits),
        Reason::new(Kind::Message, messages),
    ];
    reasons.retain(|r| r.count > 0);
    reasons
}

/// The open projects in a folder. A repository there can have open worktrees
/// elsewhere, and those are not among them.
fn inside(projects: &[Project], folder: &Path) -> Vec<usize> {
    let open = |i: &usize| {
        let root = &projects[*i].root;
        !root.as_os_str().is_empty() && within(root, folder)
    };
    (0..projects.len()).filter(open).collect()
}

impl Axio {
    pub fn review_removal(
        &mut self,
        at: Arc<Destination>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.decision_pending(window)
            || self.project().root != at.root
            || !self
                .picker
                .as_ref()
                .is_some_and(|p| p.loading.is_none() && p.shows(&at, &self.field.text()))
        {
            return;
        }
        self.dismiss_picker(window, cx);
        self.check_removal(Some(at.row.clone()), window, cx);
    }

    /// Reads the chosen worktree, or else the one on screen, and then asks.
    pub fn check_removal(
        &mut self,
        row: Option<Worktree>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.decision_pending(window) {
            return;
        }
        if let Some(why) = MISSING.or(self.worktree_busy()) {
            self.tell(why);
            return;
        }
        self.capture();
        let root = self.project().root.clone();
        let folder = row.as_ref().map_or(&root, |row| &row.path).clone();
        let used = uses(&self.projects, &self.returned, &folder);
        if !used.is_empty() {
            self.put(vec![kept("worktree", &folder, &used)], None, window, cx);
            return;
        }
        let name = folder.file_name().unwrap_or_default();
        self.tell(format!("Checking {}…", name.to_string_lossy()));
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        self.git_check = Some(token);
        let from = root.clone();
        let check = cx.background_executor().spawn(async move {
            let row = match row {
                Some(row) => row,
                None => {
                    let mut rows = list(&from)?.rows.into_iter();
                    let here = rows.find(|row| same(&row.path, &from));
                    here.ok_or("Git does not list this folder as a worktree.")?
                }
            };
            remove::prepare(&from, &row, &own_data)
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = check.await;
            let _ = this.update_in(cx, |app, w, cx| {
                // Any other command cancels the check.
                if owner.upgrade().is_none() {
                    return;
                }
                app.git_check = None;
                app.notice.settle();
                cx.notify();
                if app.project().root != root || app.decision_pending(w) {
                    return;
                }
                app.capture();
                match result {
                    Err(message) => app.fail(message),
                    Ok(plan) => {
                        let used = uses(&app.projects, &app.returned, &folder);
                        if used.is_empty() {
                            let open = app.projects.iter().any(|p| within(&p.root, &folder));
                            app.put(questions(&plan, open), Some(plan), w, cx);
                        } else {
                            app.put(vec![kept("worktree", &folder, &used)], None, w, cx);
                        }
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Says what is missing in a folder whose worktree Git has forgotten, and
    /// how to get it back. Axio runs none of it.
    pub fn show_way_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.project().root.clone();
        let folder = root.clone();
        let look = cx.background_executor();
        let look = look.spawn(async move { lost::way_back(&folder) });
        cx.spawn_in(window, async move |this, cx| {
            let way = look.await;
            let asked = this.update_in(cx, |app, w, cx| {
                let way = way?;
                cx.notify();
                if app.project().root != root || app.decision_pending(w) {
                    // Commands still has it, and Changes says so.
                    return None;
                }
                app.confirming = true;
                Some((way_back(&root, &way).ask(w, cx), way.command))
            });
            let Ok(Some((asked, command))) = asked else {
                return;
            };
            let copy = asked.await == Some(Answer::Yes);
            let _ = this.update_in(cx, |app, _, cx| {
                app.confirming = false;
                if let Some(command) = command.filter(|_| copy) {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(command));
                    app.tell(COPIED);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks one question after the other. Only a yes to each goes on.
    fn put(
        &mut self,
        questions: Vec<Question>,
        plan: Option<Plan>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let mut agreed = true;
            'asking: for question in questions {
                loop {
                    let asked = this.update_in(cx, |_, w, cx| question.ask(w, cx));
                    let Ok(asked) = asked else { return };
                    match asked.await {
                        Some(Answer::Yes) => break,
                        Some(Answer::All) => {}
                        None => {
                            agreed = false;
                            break 'asking;
                        }
                    }
                    // Reading the list answers nothing, so the question comes back.
                    let list = Question {
                        title: question.title.clone(),
                        detail: question.all.clone().unwrap_or_default().1,
                        no: "Back",
                        yes: None,
                        all: None,
                    };
                    let Ok(read) = this.update_in(cx, |_, w, cx| list.ask(w, cx)) else {
                        return;
                    };
                    read.await;
                }
            }
            let _ = this.update_in(cx, |app, w, cx| {
                app.confirming = false;
                if agreed && let Some(plan) = plan {
                    app.remove_worktree(plan, w, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_worktree(&mut self, plan: Plan, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(why) = self.worktree_busy() {
            self.tell(why);
            return;
        }
        self.capture();
        let folder = plan.row.path.clone();
        let used = uses(&self.projects, &self.returned, &folder);
        if !used.is_empty() {
            self.put(vec![kept("worktree", &folder, &used)], None, window, cx);
            return;
        }
        let Some(closed) = self.leave_worktree(&folder, plan.main(), window, cx) else {
            return;
        };
        let name = worktrees::title(&plan.row);
        let done = removed(&plan);
        // Holds off quitting until all of it is done, as for a new worktree.
        self.creating_worktree = true;
        self.tell(format!("Removing {name}…"));
        cx.spawn_in(window, async move |this, cx| {
            let lose = matches!(plan.verdict, Verdict::Unsaved(_));
            let trash = Trash::of_the_user();
            let (result, gone) = cx
                .background_executor()
                .spawn(async move {
                    let result = remove::remove(&plan, lose, &own_data, &|folder, which| {
                        trash.take(folder, which)
                    });
                    // The folder can be in the Trash without its record.
                    (result, !plan.row.path.exists())
                })
                .await;
            let _ = this.update_in(cx, |app, _, cx| {
                app.creating_worktree = false;
                if gone {
                    app.forget_set_up(&folder);
                    let now = drafts::now();
                    if let Ok(rows) = drafts::data_dir()
                        .and_then(|data| drafts::recent::forget(&data, &folder, now))
                    {
                        app.recent = rows;
                    }
                }
                match result {
                    Ok(()) => app.tell(done),
                    Err(message) if closed && !gone => app.fail(format!("{message} {REOPEN}")),
                    Err(message) => app.fail(message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Closes what is open in the folder. Returns whether anything was, or
    /// `None` if a project had to stay open.
    fn leave_worktree(
        &mut self,
        folder: &Path,
        main: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let open = |p: &Project| !p.root.as_os_str().is_empty();
        let which = inside(&self.projects, folder);
        let Some(&first) = which.first() else {
            return Some(false);
        };
        let here = std::mem::replace(&mut self.index, first);
        self.leave_project(&which, None, &BTreeSet::new(), window, cx);
        let stuck = open(&self.projects[first]);
        // Closing works on the selected project. The one on screen has to be
        // the selected one again, or its text would be kept for another.
        let main = self.projects.iter().position(|p| same(&p.root, main));
        if open(&self.projects[here]) {
            self.index = here;
        } else if let Some(main) = main {
            self.index = main;
        }
        self.display(window, cx);
        (!stuck).then_some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reason(kind: Kind, names: &[&str]) -> Reason {
        Reason::new(kind, names.iter().map(|name| (*name).to_owned()))
    }

    fn buttons(question: &Question) -> Vec<&'static str> {
        let answers = question.answers().into_iter();
        std::iter::once(question.no)
            .chain(answers.map(|(label, _)| label))
            .collect()
    }

    #[test]
    fn a_saved_worktree_needs_one_yes() {
        let asked = questions(&Plan::sample(Verdict::Saved), false);
        assert_eq!(asked.len(), 1);
        assert_eq!(buttons(&asked[0]), ["Cancel", "Move to Trash"]);
        assert_eq!(asked[0].title, "Move the folder tide's fix to the Trash?");
        for part in ["/work/tide's fix", "The branch fix stays.", CHATS, SPACE] {
            assert!(asked[0].detail.contains(part), "{part}");
        }
        assert!(!asked[0].detail.contains(CLOSES));
        // Files that a build or an install makes again are not committed.
        assert!(!asked[0].detail.contains("committed"));
        let open = questions(&Plan::sample(Verdict::Saved), true);
        assert!(open[0].detail.contains(CLOSES));
    }

    #[test]
    fn work_that_is_only_here_needs_a_second_yes_that_lists_it() {
        let lost = vec![
            reason(
                Kind::New,
                &[
                    "a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt", "g.txt", "h.txt",
                ],
            ),
            reason(Kind::Commits, &["1a2b3c4 count the waves"]),
        ];
        let asked = questions(&Plan::sample(Verdict::Unsaved(lost)), false);
        assert_eq!(asked.len(), 2);
        assert_ne!(asked[0].yes, asked[1].yes);
        assert_ne!(asked[0].title, asked[1].title);
        for question in &asked {
            assert!(question.yes.is_some());
            for part in [
                "8 new files",
                "a.txt, b.txt, c.txt, d.txt, e.txt, f.txt and 2 more",
                "1 commit",
                "1a2b3c4 count the waves",
            ] {
                assert!(question.detail.contains(part), "{part}");
            }
        }
    }

    #[test]
    fn a_folder_that_came_back_offers_only_to_copy_the_steps() {
        let mut way = Way {
            text: "All its files are here.".into(),
            command: Some("git worktree add".into()),
        };
        let one = way_back(Path::new("/work/tide"), &way);
        assert_eq!(
            one.detail,
            "/work/tide\n\nAll its files are here.\n\ngit worktree add"
        );
        assert_eq!(buttons(&one), ["Not now", "Copy command"]);
        way.command = None;
        let one = way_back(Path::new("/work/tide"), &way);
        assert_eq!(buttons(&one), ["Done"]);
    }

    #[test]
    fn the_space_is_not_free_until_the_trash_is_empty() {
        let mut plan = Plan::sample(Verdict::Saved);
        plan.bytes = 1_234_567_890;
        assert_eq!(
            removed(&plan),
            "Moved the worktree to the Trash (1.2 GB). Emptying the Trash frees the space. The branch fix stays."
        );
        plan.row.gone = true;
        assert_eq!(
            removed(&plan),
            "Removed Git’s record of the worktree. The branch fix stays."
        );
    }

    // Git's record is deleted, so what only that holds never reaches the Trash.
    #[test]
    fn what_does_not_go_to_the_trash_is_said() {
        let lost = vec![
            reason(Kind::New, &["tide.txt"]),
            reason(Kind::Staged, &["reef.txt"]),
            reason(Kind::Commits, &["1a2b3c4 count the waves"]),
            reason(Kind::Settings, &["user.email"]),
            reason(Kind::Operation, &["rebase"]),
        ];
        let asked = questions(&Plan::sample(Verdict::Unsaved(lost)), false);
        assert_eq!(asked[1].title, "Lose a part of the work in fix for good?");
        let (moved, gone) = asked[1].detail.split_once("gone for good").unwrap();
        assert!(moved.contains("tide.txt") && !gone.contains("tide.txt"));
        for part in ["reef.txt", "count the waves", "user.email", "rebase"] {
            assert!(gone.contains(part) && !moved.contains(part), "{part}");
        }
        let files = vec![reason(Kind::New, &["tide.txt"])];
        let asked = questions(&Plan::sample(Verdict::Unsaved(files)), false);
        assert_eq!(asked[1].title, "Move this work to the Trash?");
        assert!(!asked[1].detail.contains("for good"));
        assert_eq!(buttons(&asked[1]), ["Cancel", "Move to Trash"]);
    }

    #[test]
    fn a_folder_that_is_gone_offers_only_its_record() {
        let sample = |verdict| {
            let mut plan = Plan::sample(verdict);
            plan.row.gone = true;
            questions(&plan, false)
        };
        let asked = sample(Verdict::Saved);
        assert_eq!(asked.len(), 1);
        assert_eq!(buttons(&asked[0]), ["Cancel", "Remove record"]);
        for part in [
            "/work/tide's fix",
            "isn’t connected",
            "The branch fix stays.",
        ] {
            assert!(asked[0].detail.contains(part), "{part}");
        }
        assert!(!asked[0].detail.contains("Trash"));
        let commits = vec![reason(Kind::Commits, &["1a2b3c4 count the waves"])];
        let asked = sample(Verdict::Unsaved(commits));
        assert_eq!(asked.len(), 2);
        for question in &asked {
            assert!(question.detail.contains("count the waves"));
            assert!(!question.detail.contains("Trash"));
        }
        assert!(asked[1].detail.contains("You can’t undo this."));
        let locked = sample(Verdict::Unsaved(vec![reason(Kind::Lock, &[])]));
        assert_eq!((locked.len(), locked[0].yes), (1, None));
    }

    #[test]
    fn a_list_that_leaves_names_out_does_not_promise_all_of_them() {
        let many = (0..1007).map(|n| format!("{n}.txt"));
        let lost = [
            Reason::new(Kind::New, many),
            reason(Kind::Changed, &["wave.txt"]),
        ];
        let (label, all) = every(&lost).unwrap();
        assert_eq!(label, "Show more names");
        let names = all.lines().filter(|line| line.ends_with(".txt"));
        assert_eq!(names.count(), 1001);
        assert!(all.contains("\nand 7 more"));
        assert_eq!(every(&lost[1..]), None);
    }

    #[test]
    fn every_name_can_be_read_before_either_answer() {
        let names: Vec<_> = (0..15).map(|n| format!("{n}.local")).collect();
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let lost = vec![
            reason(Kind::Ignored, &names),
            reason(Kind::Changed, &["wave.txt"]),
        ];
        let asked = questions(&Plan::sample(Verdict::Unsaved(lost)), false);
        for (question, wanted) in asked.iter().zip([
            ["Keep folder", "Move to Trash…", "Show all names"],
            ["Cancel", "Move to Trash", "Show all names"],
        ]) {
            assert_eq!(buttons(question), wanted);
            assert!(!question.detail.contains("14.local"));
            let all = &question.all.as_ref().unwrap().1;
            for name in names.iter().chain(&["wave.txt"]) {
                assert!(all.lines().any(|line| line == *name), "{name} in {all}");
            }
            let stands = question.answers().into_iter().map(|(_, stands)| stands);
            assert!(stands.eq([Answer::Yes, Answer::All]));
        }
        // It never takes the place of a yes.
        let used = kept(
            "worktree",
            Path::new("/work/tide"),
            &[reason(Kind::Edit, &names)],
        );
        assert_eq!(used.answers(), [("Show all names", Answer::All)]);
        let few = vec![reason(Kind::Changed, &["wave.txt"])];
        let asked = questions(&Plan::sample(Verdict::Unsaved(few)), false);
        assert_eq!(asked[0].answers().len(), 1);
    }

    #[test]
    fn what_blocks_offers_nothing_to_agree_to() {
        for kind in [
            Kind::Turn,
            Kind::Terminal,
            Kind::Edit,
            Kind::Message,
            Kind::Program,
            Kind::Lock,
            Kind::Busy,
            Kind::Worktree,
            Kind::Submodule,
        ] {
            assert!(!next_step(kind).is_empty());
            let found = vec![
                reason(kind, &["tide"]),
                reason(Kind::Changed, &["wave.txt"]),
            ];
            let asked = questions(&Plan::sample(Verdict::Unsaved(found)), false);
            assert_eq!(asked.len(), 1, "{kind:?}");
            assert_eq!(asked[0].yes, None, "{kind:?}");
            assert!(asked[0].detail.contains(next_step(kind)));
            assert!(asked[0].detail.contains("1 changed file: wave.txt"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn what_axio_cannot_tell_is_left_to_a_terminal() {
        let asked = questions(&Plan::sample(Verdict::Unknown("It took too long.")), true);
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].yes, None);
        for part in [
            "It took too long.",
            "Nothing was removed.",
            r"git -C '/work/main' worktree remove '/work/tide'\''s fix'",
        ] {
            assert!(asked[0].detail.contains(part), "{part}");
        }
    }

    #[test]
    fn a_record_that_axio_cannot_read_is_kept_too() {
        let mut plan = Plan::sample(Verdict::Unknown("It took too long."));
        plan.row.gone = true;
        let asked = questions(&plan, false);
        assert_eq!((asked.len(), buttons(&asked[0])), (1, vec!["Keep record"]));
        assert!(asked[0].detail.contains("worktree remove"));
        assert!(!asked[0].detail.contains("folder yourself"));
    }

    #[test]
    fn the_window_knows_what_it_does_in_the_folder() {
        use crate::agent::{Mode, tests};
        let folder = project::fixture();
        let kinds = |projects: &[Project], away: &[meanwhile::Returned], at: &Path| {
            let found = uses(projects, away, at);
            let found = found.into_iter().map(|r| (r.kind, r.count));
            found.collect::<Vec<_>>()
        };
        let mut projects = vec![Project::default(), Project::open(&folder).unwrap()];
        let root = projects[1].root.clone();
        assert_eq!(kinds(&projects, &[], &root), []);

        projects[1].select("README.md").unwrap();
        let buffer = projects[1].buffers.get_mut("README.md").unwrap();
        buffer.text.push_str(" again");
        assert_eq!(kinds(&projects, &[], &root), [(Kind::Edit, 1)]);
        // A worktree inside the project has only its own files.
        assert_eq!(kinds(&projects, &[], &root.join("src")), []);
        projects[1].select("src/clock.rs").unwrap();
        let buffer = projects[1].buffers.get_mut("src/clock.rs").unwrap();
        buffer.text.push_str(" again");
        assert_eq!(kinds(&projects, &[], &root.join("src")), [(Kind::Edit, 1)]);
        projects[1].buffers.clear();

        projects[1].chat_mut().note = "Not sent".into();
        assert_eq!(kinds(&projects, &[], &root), [(Kind::Message, 1)]);
        assert_eq!(kinds(&projects, &[], &root.join("src")), []);
        projects[1].chat_mut().queue().unwrap();
        assert!(projects[1].chat().note.is_empty());
        assert_eq!(kinds(&projects, &[], &root), [(Kind::Message, 1)]);
        projects[1].chat_mut().follow_ups.clear();

        let events = tests::whole_turn("bay", "Low.");
        let (dir, engine) = tests::left_behind(&folder, Some(Mode::ReadOnly), None, &events[..1]);
        let mut chat = project::Chat::default();
        chat.agent.attach(&dir).unwrap();
        let mut away = [meanwhile::Returned {
            root: root.clone(),
            linked: None,
            chat,
        }];
        assert_eq!(kinds(&projects, &away, &root), [(Kind::Turn, 1)]);
        away[0].root = root.with_extension("other");
        assert_eq!(kinds(&projects, &away, &root), []);
        let [turn] = away;
        projects[1].work.chats[0] = turn.chat;
        assert_eq!(kinds(&projects, &[], &root), [(Kind::Turn, 1)]);
        engine.unlock().unwrap();
    }

    #[test]
    fn only_what_is_in_the_folder_closes_with_it() {
        let tide = Path::new("/work/tide");
        let project = |root: PathBuf, linked| Project {
            open: crate::project::OpenProject {
                root,
                linked,
                ..Default::default()
            },

            ..Project::default()
        };
        // A repository in the worktree has worktrees of its own, one of them
        // elsewhere.
        let linked = || Some(group::tests::linked("/work/tide/tarn", "ebb"));
        let projects = [
            Project::default(),
            project(tide.into(), None),
            project(tide.join("tarn"), None),
            project(tide.join("reef"), linked()),
            project("/work/shoal".into(), linked()),
        ];
        assert_eq!(inside(&projects, tide), [1, 2, 3]);
        assert_eq!(inside(&projects, &tide.join("reef")), [3]);
    }
}
