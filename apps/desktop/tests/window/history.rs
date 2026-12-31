// Exercise the actual asynchronous history reader in an isolated window.
// The Python fixture supplies a bundled CLI, project and private data folder.
use super::access::until;
use super::{AnyWindowHandle, AsyncApp, Axio, Command, WindowHandle};
use crate::find;
use crate::saved::{Direction::Older, Part};
use crate::{chats, files, prompt, turns, worktrees};
use std::sync::Arc;
use std::time::{Duration, Instant};

async fn load(handle: WindowHandle<Axio>, cx: &mut AsyncApp, command: Command) {
    handle
        .update(cx, |app, w, cx| {
            app.act(command, w, cx);
            assert!(app.project().history.loading);
        })
        .unwrap();
    wait_loaded(handle, cx).await;
}

pub(super) async fn wait_loaded(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let deadline = Instant::now() + Duration::from_secs(25);
    while handle
        .read_with(cx, |app, _| {
            app.projects
                .iter()
                .any(|p| p.history.loading || p.history.listing())
                || app.find.pages.busy()
        })
        .unwrap()
    {
        assert!(Instant::now() < deadline, "saved chat read timed out");
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
}

pub async fn resume_all(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            let second = app.recent[0].path.with_file_name("second-project");
            let entries = crate::drafts::recent::remember(
                &crate::drafts::data_dir().unwrap(),
                &second,
                Some("second"),
                crate::drafts::now(),
            )
            .unwrap();
            app.act(Command::Chats(chats::Command::ResumeAll(entries)), w, cx);
            assert_eq!(app.index, 2);
            assert_eq!(app.project().root, second);
            assert!(app.projects[1].history.loading && app.projects[2].history.loading);
            app.editor.raw.borrow_mut().insert("still typing");
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.index, 2);
            assert!(
                app.projects[1..=2]
                    .iter()
                    .all(|p| p.history.catalog.is_some())
            );
            assert_eq!(app.editor.text(), "still typing");
            assert!(app.project().chat().agent.session.is_none());
            assert!(
                app.work()
                    .chats
                    .iter()
                    .any(|c| c.agent.session.as_deref() == Some("second"))
            );
            app.act(Command::Chats(chats::Command::Project(1)), w, cx);
            assert_eq!(
                app.project().chat().agent.session.as_deref(),
                Some("day-00")
            );
            assert_eq!(app.project().chat().prompts(), ["island 00"]);
            app.act(Command::Chats(chats::Command::Project(2)), w, cx);
            assert_eq!(app.editor.text(), "still typing");
            app.act(
                Command::Chats(chats::Command::ForgetRecent(app.recent[0].clone())),
                w,
                cx,
            );
            assert_eq!(app.recent.len(), 1);
        })
        .unwrap();
    three_projects(handle, cx).await;
    keep_place(handle, cx).await;
    eprintln!("Resume all passed.");
}

// Three projects each have more than five saved chats. Expand only the third.
async fn three_projects(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            let third = app.project().root.with_file_name("third-project");
            app.capture();
            assert!(app.open(&third, w, cx));
            app.display(w, cx);
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    let (before, sixth) = handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.index, 3);
            for p in &app.projects[1..] {
                assert!(!p.history.full && p.visible_saved("", false).len() > 5);
            }
            let count = app.chat_browser.scroll.children_count();
            assert!(count < 30, "too many rows before Show more: {count}");
            w.focus(&app.chat_browser.focus, cx);
            w.focus_next(cx);
            (count, app.project().visible_saved("", false)[5].id.clone())
        })
        .unwrap();
    for _ in 0..6 {
        super::list_key(handle, cx, "down");
    }
    super::list_key(handle, cx, "enter");
    handle
        .update(cx, |app, w, cx| {
            assert!(!app.projects[1].history.full && !app.projects[2].history.full);
            assert!(app.projects[3].history.full);
            assert_eq!(app.chat_browser.scroll.children_count(), before + 2);
            assert!(app.chat_browser.focus.contains_focused(w, cx));
            assert_eq!(app.project().selected, 0);
        })
        .unwrap();
    super::list_key(handle, cx, "enter");
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.project().chat().agent.session.as_ref(), Some(&sixth));
            app.act(Command::Chats(chats::Command::Project(2)), w, cx);
            assert!(app.projects[3].history.full);
            assert_eq!(app.editor.text(), "still typing");
        })
        .unwrap();
}

// Let the first project answer again while reading further down the second.
async fn keep_place(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use super::interaction::draw;
    handle
        .update(cx, |app, _, _| {
            app.projects[1].history.catalog = None;
            app.projects[1].history.full = true;
            app.projects[2]
                .work
                .chats
                .extend((0..60).map(|_| crate::project::Chat::default()));
        })
        .unwrap();
    draw(handle, cx);
    handle
        .update(cx, |app, w, cx| {
            w.focus(&app.chat_browser.focus, cx);
            w.focus_next(cx);
        })
        .unwrap();
    draw(handle, cx);
    handle
        .update(cx, |app, _, _| {
            app.chat_browser.scroll.scroll_to_top_of_item(12)
        })
        .unwrap();
    draw(handle, cx);
    let (focus, top, rows) = handle
        .update(cx, |app, w, cx| {
            let scroll = &app.chat_browser.scroll;
            let here = (
                w.focused(cx).unwrap(),
                scroll.top_item(),
                scroll.children_count(),
            );
            assert_eq!(here.1, 12);
            app.list_chats(1, cx);
            here
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    let (before, count) = handle
        .update(cx, |app, w, cx| {
            let scroll = &app.chat_browser.scroll;
            assert!(scroll.children_count() > rows);
            assert_eq!(scroll.top_item(), top + (scroll.children_count() - rows));
            assert!(focus.is_focused(w));
            assert_eq!(app.editor.text(), "still typing");
            let here = (scroll.top_item(), scroll.children_count());
            app.act(Command::Chats(chats::Command::Project(1)), w, cx);
            here
        })
        .unwrap();
    draw(handle, cx);
    handle
        .read_with(cx, |app, _| {
            let scroll = &app.chat_browser.scroll;
            // Refresh history appears above the visible part of the second project.
            assert_eq!(scroll.children_count(), count + 1);
            assert_eq!(scroll.top_item(), before + 1);
        })
        .unwrap();
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    if std::env::args_os().nth(4).as_deref() == Some(std::ffi::OsStr::new("--restart")) {
        verify_restart(handle, cx).await;
        return;
    }
    let index = handle
        .update(cx, |app, _, _| {
            assert!(app.project().history.listing() || app.project().history.catalog.is_some());
            assert!(app.editor.insert(app.editor.draft_stamp(), "unsent text"));
            app.index
        })
        .unwrap();
    super::interaction::draw(handle, cx);
    let focus = handle
        .update(cx, |app, w, cx| {
            w.focus(&app.chat_browser.focus, cx);
            w.focus_next(cx);
            w.focused(cx).unwrap()
        })
        .unwrap();
    let key = |cx: &mut AsyncApp, name| super::list_key(handle, cx, name);
    wait_loaded(handle, cx).await;
    handle
        .read_with(cx, |app, _| {
            let p = app.project();
            let rows = p.visible_saved("", false);
            assert_eq!(rows.len(), 50);
            assert_eq!(rows[0].id, "day-52");
            assert_eq!(rows[49].id, "day-03");
            assert_eq!(app.editor.text(), "unsent text");
            assert_eq!(p.selected, 0);
            assert!(p.chat().agent.session.is_none());
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            assert!(focus.is_focused(w));
            assert!(
                app.chat_browser.focus.contains_focused(w, cx),
                "loading the first page lost keyboard focus"
            );
        })
        .unwrap();
    // Five rows and Show more. The page controls only arrive afterwards.
    for _ in 0..6 {
        key(cx, "down");
    }
    key(cx, "enter");
    handle
        .read_with(cx, |app, _| {
            assert!(app.project().history.full);
            assert_eq!(app.editor.text(), "unsent text");
        })
        .unwrap();
    // From the sixth result to Older chats.
    for _ in 0..6 {
        key(cx, "up");
    }
    key(cx, "enter");
    wait_loaded(handle, cx).await;
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.project().chat().note, "unsent text");
            let page = app.project().history.catalog.as_ref().unwrap();
            assert_eq!(page.offset, 50);
            assert_eq!(page.rows.len(), 3);
            assert_eq!(page.rows[2].id, "day-00");
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            assert!(
                app.chat_browser.focus.contains_focused(w, cx),
                "page change lost keyboard focus"
            );
        })
        .unwrap();
    key(cx, "up"); // First result to Newer chats
    key(cx, "enter");
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.project().history.catalog.as_ref().unwrap().offset, 0);
            app.act(Command::Chats(chats::Command::Search), w, cx);
            app.field.set("island", (4, "Search chats"), 6, "", cx);
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::SearchSaved), w, cx);
            assert!(app.project().history.loading);
            app.field.set("different", (4, "Search chats"), 9, "", cx);
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, _, cx| {
            assert!(app.project().history.saved_matches.is_none());
            assert_eq!(app.field.text(), "different");
            app.field.set("island", (4, "Search chats"), 6, "", cx);
        })
        .unwrap();
    load(handle, cx, Command::Chats(chats::Command::SearchSaved)).await;
    load(
        handle,
        cx,
        Command::Chats(chats::Command::SavedPage(index, Older)),
    )
    .await;
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.field.text(), "island");
            assert_eq!(app.project().visible_saved("island", false).len(), 3);
            assert_eq!(app.project().history.catalog.as_ref().unwrap().offset, 0);
        })
        .unwrap();
    load(
        handle,
        cx,
        Command::Chats(chats::Command::Restore(index, "day-00".into())),
    )
    .await;
    handle
        .update(cx, |app, w, cx| {
            let p = app.project();
            assert_eq!(p.chat().agent.session.as_deref(), Some("day-00"));
            assert!(!p.work.running());
            assert_eq!(p.work.chats[0].note, "unsent text");
            assert_eq!(p.chat().prompts(), ["island 00"]);
            crate::drafts::recent::remember(
                &crate::drafts::data_dir().unwrap(),
                &p.root,
                p.chat().agent.session.as_deref(),
                crate::drafts::now(),
            )
            .unwrap();
            assert!(p.chat().prompt_preview("spoofed").is_none());
            assert_eq!(app.find.count, "1 of 1");
            app.act(Command::Find(find::Command::Close), w, cx);
            let parts = (0..205)
                .flat_map(|i| {
                    [
                        Part::Question(format!("Tide {i} ☃")),
                        Part::Reply(if i == 0 {
                            "Reply quoting Tide 3 ☃".into()
                        } else {
                            format!("Answer {i}")
                        }),
                    ]
                })
                .collect();
            app.project_mut().chat_mut().transcript = Some(parts);
            app.sync_transcript();
            assert_eq!(app.project().chat().saved_start(), 210);
            assert!(
                app.transcript
                    .raw
                    .borrow()
                    .text
                    .contains("Show earlier messages")
            );
            assert!(!app.transcript.raw.borrow().text.contains("Tide 5 ☃"));
            app.follow("axio:earlier/210", w, cx);
            assert_eq!(app.project().chat().saved_start(), 10);
            assert!(app.transcript.raw.borrow().text.contains("Tide 5 ☃"));
            assert_eq!(app.transcript.raw.borrow().scroll, 0);
            app.follow("axio:earlier/210", w, cx);
            assert_eq!(app.project().chat().saved_start(), 10);
            app.find_saved_prompt("Tide 3 ☃", w, cx);
            assert_eq!(app.find.count, "2 of 2");
            let view = app.transcript.raw.borrow();
            assert_eq!(&view.text[view.range()], "Tide 3 ☃");
            assert_eq!(view.range().start, view.text.rfind("Tide 3 ☃").unwrap());
            assert!(!view.text.contains("Show earlier messages"));
            assert_eq!(view.text.matches("Tide 5 ☃").count(), 1);
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Find(find::Command::Close), w, cx);
            app.act(Command::Chats(chats::Command::Rename), w, cx);
            app.field.set("Lagoon 山", (5, "Chat name"), 8, "", cx);
            app.act(Command::Chats(chats::Command::ApplyTitle), w, cx);
            assert_eq!(app.project().chat().label(), "Lagoon 山");
            app.act(Command::Chats(chats::Command::Pin), w, cx);
        })
        .unwrap();
    load(
        handle,
        cx,
        Command::Chats(chats::Command::Restore(index, "day-52".into())),
    )
    .await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(
                app.project().chat().agent.session.as_deref(),
                Some("day-52")
            );
            app.act(Command::Chats(chats::Command::Archive), w, cx);
            assert!(app.project().work.chats.iter().any(|c| c.archived));
        })
        .unwrap();
    search_replies(handle, cx, index).await;
    leave_model_check(handle, cx).await;
    eprintln!(
        "History trial passed. Browsed and searched 53 saved sessions, restored an older chat and revealed an early question in 410 fixture parts."
    );
}

// Replies join a saved search only when it asks for them, and a result opens
// at its own message rather than the newest page.
async fn search_replies(handle: WindowHandle<Axio>, cx: &mut AsyncApp, index: usize) {
    let search = |cx: &mut AsyncApp, text: &str| {
        handle
            .update(cx, |app, w, cx| {
                app.act(Command::Chats(chats::Command::Search), w, cx);
                app.field.set(text, (4, "Search chats"), text.len(), "", cx);
                assert!(!app.project().history.reply_search);
            })
            .unwrap();
    };
    search(cx, "Far tide");
    load(handle, cx, Command::Chats(chats::Command::SearchSaved)).await;
    handle
        .read_with(cx, |app, _| {
            let p = app.project();
            assert!(p.saved_page("far tide").unwrap().rows.is_empty());
            assert!(p.visible_saved("far tide", false).is_empty());
        })
        .unwrap();
    load(handle, cx, Command::Chats(chats::Command::SearchMessages)).await;
    handle
        .read_with(cx, |app, _| {
            let p = app.project();
            let rows = p.visible_saved("far tide", false);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id, "day-51");
            let shown = p.saved_match("day-51", "far tide").unwrap().summary();
            assert!(shown.starts_with("Reply: ") && shown.contains("Far tide"));
            assert!(p.saved_match("day-51", "far tid").is_none());
        })
        .unwrap();
    load(
        handle,
        cx,
        Command::Chats(chats::Command::Restore(index, "day-51".into())),
    )
    .await;
    let selected = handle
        .update(cx, |app, w, cx| {
            let p = app.project();
            assert_eq!(p.chat().agent.session.as_deref(), Some("day-51"));
            assert!(
                p.history.saved_matches.is_none(),
                "an excerpt outlived its search"
            );
            assert_eq!(app.find_pages().unwrap().page, 2);
            assert_eq!(app.find.count, "1 of 1");
            let text = app.transcript.raw.borrow();
            assert_eq!(&text.text[text.range()], "Far tide");
            drop(text);
            let selected = app.project().selected;
            app.act(Command::Find(find::Command::Close), w, cx);
            selected
        })
        .unwrap();
    // The same chat, now open, still goes to the page with its match.
    search(cx, "near tide");
    load(handle, cx, Command::Chats(chats::Command::SearchMessages)).await;
    handle
        .update(cx, |app, w, cx| {
            let p = app.project();
            assert_eq!(p.matching("near tide", false), [selected]);
            let shown = p.message_match(p.chat(), "near tide").unwrap().summary();
            assert!(shown.starts_with("Reply: "));
            app.act(Command::Chats(chats::Command::Show(index, selected)), w, cx);
            assert!(app.project().history.loading);
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.find_pages().unwrap().page, 1);
            let text = app.transcript.raw.borrow();
            assert_eq!(&text.text[text.range()], "Near tide");
            drop(text);
            app.act(Command::Find(find::Command::Close), w, cx);
        })
        .unwrap();
    search(cx, "far tide");
    load(handle, cx, Command::Chats(chats::Command::SearchMessages)).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(app.project().history.saved_matches.is_some());
            app.act(Command::Files(files::Command::Toggle), w, cx);
            assert!(app.input.is_none());
            assert!(
                app.project().history.saved_matches.is_none(),
                "closed searches must release excerpts"
            );
            app.act(Command::HideDock, w, cx);
        })
        .unwrap();
    // Cancelling withdraws the request, even if the same text is typed again.
    search(cx, "far tide");
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::SearchMessages), w, cx);
            assert!(app.project().history.loading);
            app.act(Command::CancelField, w, cx);
            assert!(
                !app.project().history.loading,
                "cancel must allow another search immediately"
            );
        })
        .unwrap();
    search(cx, "far tide");
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(app.project().history.saved_matches.is_none());
            assert!(app.project().matching("far tide", false).is_empty());
            app.act(Command::CancelField, w, cx);
        })
        .unwrap();
    eprintln!("Reply search passed.");
}

async fn wait_notice(handle: WindowHandle<Axio>, cx: &mut AsyncApp, start: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !handle
        .read_with(cx, |app, _| app.notice.text.starts_with(start))
        .unwrap()
    {
        assert!(Instant::now() < deadline, "no notice said: {start}");
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
}

async fn wait_queue(handle: WindowHandle<Axio>, cx: &mut AsyncApp, state: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while handle
        .read_with(cx, |app, _| app.project().chat().queue_state() != state)
        .unwrap()
    {
        assert!(Instant::now() < deadline, "the queue never said: {state}");
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
}

// A queued message gets the same check. One taken back meanwhile stays, and
// one that cannot go returns to a paused queue with the reason.
async fn check_queued(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            let agent = &mut app.project_mut().chat_mut().agent;
            agent.access = Some(crate::agent::Mode::ReadOnly);
            agent.consent = Some("openai".into());
            app.act(Command::Prompt(prompt::Command::QueueFollowUp), w, cx);
            assert!(app.editor.text().is_empty());
            app.act(Command::Prompt(prompt::Command::SendQueued), w, cx);
            // The check can end between two polls, so start it and act here.
            app.send_due(w, cx);
            assert_eq!(app.project().chat().queue_state(), "Sending…");
            app.act(Command::Prompt(prompt::Command::NextFollowUp), w, cx);
        })
        .unwrap();
    wait_queue(handle, cx, "Waits for your edit").await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.editor.text(), "lagoon draft two");
            assert!(app.notice.problem.is_none() && !app.work().running());
            app.act(Command::Prompt(prompt::Command::QueueFollowUp), w, cx);
        })
        .unwrap();
    wait_queue(handle, cx, "Paused").await;
    handle
        .update(cx, |app, w, cx| {
            let problem = app.notice.problem.clone().unwrap_or_default();
            assert!(problem.contains("was not sent."), "{problem}");
            assert!(!app.work().running() && !app.confirming);
            assert_eq!(app.project().chat().follow_ups.len(), 1);
            app.act(Command::Dismiss, w, cx);
            app.act(Command::Prompt(prompt::Command::NextFollowUp), w, cx);
            assert_eq!(app.editor.text(), "lagoon draft two");
            let agent = &mut app.project_mut().chat_mut().agent;
            (agent.access, agent.consent) = (None, None);
        })
        .unwrap();
}

// Send asks the bundled CLI for its models first. The fixture names no
// model, so a check that finishes in its own chat asks for one and sends nothing.
async fn leave_model_check(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let data = crate::drafts::data_dir().unwrap();
    let root = data.parent().unwrap();
    let scratch = root.join("model-check");
    std::fs::create_dir(&scratch).unwrap();
    let script = scratch.join("review.json");
    std::fs::write(
        &script,
        r#"{"replies":[[{"tool_call":{"id":"read","name":"read_file","arguments":{"path":"wave.txt"}}},{"tool_call":{"id":"edit","name":"edit_file","arguments":{"path":"wave.txt","old_text":"x","new_text":"island"}}}],[{"text":"Finished."}]]}"#,
    )
    .unwrap();
    let (home, away) = handle
        .update(cx, |app, w, cx| {
            app.act(Command::Dismiss, w, cx);
            app.act(Command::Chats(chats::Command::New), w, cx);
            app.editor.raw.borrow_mut().insert("reef draft");
            let home = (app.index, app.project().selected);
            let mut other = crate::Project::open(&root.join("other")).unwrap();
            let exe = crate::work::executable().unwrap();
            let mut cmd =
                crate::agent::command(&exe, &other.root, None, crate::agent::Mode::Review);
            cmd.env("AXIO_DIR", &scratch).env("AXIO_DEV_SCRIPT", script);
            let agent = &mut other.chat_mut().agent;
            agent
                .start(
                    cmd,
                    crate::agent::Mode::Review,
                    String::new(),
                    "Check the proposed edit",
                )
                .unwrap();
            super::pump_until(agent, |a| a.pending_review().is_some());
            let (run, review) = agent.pending_review().unwrap();
            let request = review.request;
            app.projects.push(other);
            let away = (app.projects.len() - 1, 0);

            app.act(Command::Turns(turns::Command::Ask), w, cx);
            app.act(Command::Chats(chats::Command::Show(away.0, away.1)), w, cx);
            app.act(
                Command::Turns(turns::Command::DecideAction(run, request, false)),
                w,
                cx,
            );
            let agent = &mut app.project_mut().chat_mut().agent;
            assert!(
                agent.pending_review().is_none(),
                "a model check in another chat blocked Decline"
            );
            super::pump_until(agent, |a| !a.running());
            assert_eq!(agent.history.last().unwrap().status, "Tool refused");
            assert!(!app.confirming, "a model check must not block Stop");
            (home, away)
        })
        .unwrap();
    wait_notice(handle, cx, "Nothing sent.").await;
    let next = handle
        .update(cx, |app, w, cx| {
            assert_eq!((app.index, app.project().selected), away);
            assert!(!app.confirming && app.notice.problem.is_none());
            assert!(!app.notice.text.contains("reef"));
            assert!(app.project().chat().note.is_empty());

            // A send from another chat replaces this one and says so.
            app.act(Command::Chats(chats::Command::Show(home.0, home.1)), w, cx);
            assert_eq!(app.editor.text(), "reef draft");
            app.act(Command::Turns(turns::Command::Ask), w, cx);
            assert_eq!(app.notice.text, "Checking the model…");
            app.act(Command::Chats(chats::Command::New), w, cx);
            app.editor.raw.borrow_mut().insert("lagoon draft");
            app.act(Command::Turns(turns::Command::Ask), w, cx);
            assert!(app.notice.text.starts_with("Checking the model…"));
            assert!(app.notice.text.contains("earlier send was cancelled"));
            assert!(!app.notice.text.contains("reef"));
            app.editor.raw.borrow_mut().insert(" two");
            (app.index, app.project().selected)
        })
        .unwrap();
    wait_notice(handle, cx, "Draft kept. It changed").await;
    send_anew(handle, cx).await;
    return_sends(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!((app.index, app.project().selected), next);
            assert_eq!(app.editor.text(), "lagoon draft two");
            assert_eq!(app.projects[home.0].work.chats[home.1].note, "reef draft");
            assert!(!app.confirming && app.notice.problem.is_none());
            app.act(Command::Turns(turns::Command::Ask), w, cx);
            // Stands for a native prompt that opened during the check.
            app.confirming = true;
        })
        .unwrap();
    wait_notice(handle, cx, "Nothing sent. Another prompt").await;
    handle
        .update(cx, |app, w, cx| {
            assert!(
                app.confirming,
                "a model check released another prompt's hold"
            );
            app.confirming = false;
            app.act(Command::Turns(turns::Command::Ask), w, cx);
        })
        .unwrap();
    let what = "the models, from the open chat's check";
    until(handle, cx, what, |app| app.picker.is_some()).await;
    let count = handle
        .update(cx, |app, w, cx| {
            assert!(app.notice.text.starts_with("Choose a model for this chat."));
            assert!(app.notice.problem.is_none() && !app.confirming);
            app.act(Command::Dismiss, w, cx);
            assert!(app.picker.is_some(), "the message took the models with it");
            app.dismiss_picker(w, cx);
            assert_eq!(app.editor.text(), "lagoon draft two");
            app.act(Command::Worktrees(worktrees::Command::Send), w, cx);
            assert!(app.checking.is_some());
            app.projects.len()
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while handle
        .read_with(cx, |app, _| app.notice.problem.is_none())
        .unwrap()
    {
        assert!(
            Instant::now() < deadline,
            "the worktree check did not report"
        );
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    handle
        .read_with(cx, |app, _| {
            let problem = app.notice.problem.as_ref().unwrap();
            assert!(problem.ends_with("Your prompt is still in this chat."));
            assert_eq!(app.projects.len(), count);
            assert_eq!(app.editor.text(), "lagoon draft two");
            assert!(!app.creating_worktree);
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            assert!(app.notice.text.is_empty() && !app.confirming);
            assert!(!app.projects.iter().any(|p| p.work.running()));
            app.act(Command::Dismiss, w, cx);
            app.projects.pop();
        })
        .unwrap();
    check_queued(handle, cx).await;
    eprintln!(
        "Model check passed. Declined in another chat during a check and explained each send that was dropped."
    );
}

// A second send ends the first, also if it is refused itself, and a send ends
// when what the chat may do changes.
async fn send_anew(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Turns(turns::Command::Ask), w, cx);
            let first = Arc::downgrade(app.checking.as_ref().unwrap());
            app.act(Command::Turns(turns::Command::Ask), w, cx);
            let same = Arc::downgrade(app.checking.as_ref().unwrap());
            assert!(first.ptr_eq(&same), "a key held down sent twice");

            let place = app.project_mut().chat_mut().pictures.reserve(1).unwrap();
            app.act(Command::Turns(turns::Command::Ask), w, cx);
            assert!(app.checking.is_none());
            let problem = app.notice.problem.take().unwrap();
            assert!(problem.contains("still being added"), "{problem}");
            assert!(problem.contains("earlier send was cancelled"), "{problem}");
            let tray = &mut app.project_mut().chat_mut().pictures;
            let at = tray.holds(&place[0]).unwrap();
            tray.settle(at, None);

            app.act(Command::Turns(turns::Command::Ask), w, cx);
            let agent = &mut app.project_mut().chat_mut().agent;
            let _ = agent.agree(crate::agent::Mode::Alone);
        })
        .unwrap();
    wait_notice(
        handle,
        cx,
        "Nothing sent. What this chat may do changed during the model check.",
    )
    .await;
    handle
        .update(cx, |app, _, _| {
            let agent = &mut app.project_mut().chat_mut().agent;
            agent.forget_rights();
            assert!(!agent.running() && agent.history.is_empty());
            assert!(!app.confirming && app.picker.is_none());
        })
        .unwrap();
}

fn checking(handle: WindowHandle<Axio>, cx: &AsyncApp) -> bool {
    handle
        .read_with(cx, |app, _| app.checking.is_some())
        .unwrap()
}

// Return sends like the other key, but only as a press of its own, and not
// right after the keyboard came to the box.
async fn return_sends(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    use super::list_key;
    let settled = Duration::from_millis(800);
    let open = Command::Settings(crate::settings::Command::Open);
    handle
        .update(cx, |app, w, cx| app.act(open, w, cx))
        .unwrap();
    list_key(handle, cx, "escape");
    let text = handle
        .update(cx, |app, w, cx| {
            assert!(app.picker.is_none() && app.editor.focused(w, cx));
            app.editor.text()
        })
        .unwrap();
    list_key(handle, cx, "enter");
    assert!(!checking(handle, cx), "a list that closed sent the draft");
    cx.background_executor().timer(settled).await;

    // Another chat comes into the box, which has the keyboard already.
    let here = handle
        .update(cx, |app, w, cx| {
            let here = (app.index, app.project().selected);
            app.act(Command::Chats(chats::Command::New), w, cx);
            here
        })
        .unwrap();
    // The new chat has no draft yet, and these letters were for the last one.
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    handle
        .update(cx, |app, _, cx| {
            assert!(app.editor.text().is_empty());
            assert!(app.editor.insert(app.editor.draft_stamp(), "ok"));
            app.capture();
            cx.notify();
        })
        .unwrap();
    list_key(handle, cx, "enter");
    assert!(
        !checking(handle, cx),
        "a chat that just came up sent a message"
    );
    handle
        .update(cx, |app, _, cx| {
            let why = &app.notice.text;
            assert!(why.starts_with("Nothing sent."), "{why:?}");
            assert_eq!(app.editor.text(), "ok");
            app.editor.set("", (3, "Agent prompt"), 0, "no draft", cx);
            app.capture();
        })
        .unwrap();
    cx.background_executor().timer(settled).await;
    let back = Command::Chats(chats::Command::Show(here.0, here.1));
    handle
        .update(cx, |app, w, cx| app.act(back, w, cx))
        .unwrap();
    list_key(handle, cx, "enter");
    assert!(!checking(handle, cx), "a draft just shown was sent");
    cx.background_executor().timer(settled).await;
    handle
        .update(cx, |app, _, _| app.confirming = true)
        .unwrap();
    list_key(handle, cx, "enter");
    assert!(!checking(handle, cx), "Return sent behind a question");
    handle
        .update(cx, |app, _, _| app.confirming = false)
        .unwrap();

    // The window can come back without having been drawn in the background.
    handle
        .update(cx, |app, w, cx| app.back_from_another_app(w, cx))
        .unwrap();
    list_key(handle, cx, "enter");
    assert!(!checking(handle, cx), "Return sent as the window came back");
    cx.background_executor().timer(settled).await;

    // A file that is still being looked at belongs to the message.
    handle
        .update(cx, |app, _, _| app.path_drop = Some(gpui::Task::ready(())))
        .unwrap();
    list_key(handle, cx, "enter");
    assert!(!checking(handle, cx), "Return sent without the file");
    handle
        .update(cx, |app, w, cx| {
            let ask = || Command::Turns(turns::Command::Ask);
            assert_eq!(app.notice.text, "Still adding the file.");
            assert!(app.path_drop.take().is_some(), "Return dropped the file");
            app.act(ask(), w, cx);
            let queue = Command::Prompt(prompt::Command::QueueFollowUp);
            let reuse = Command::Prompt(prompt::Command::ReusePrompt(1, true));
            let away = Command::Worktrees(worktrees::Command::Send);
            for cmd in [ask(), queue, reuse, away] {
                app.notice.settle();
                app.path_drop = Some(gpui::Task::ready(()));
                app.act(cmd, w, cx);
                assert_eq!(app.notice.text, "Still adding the file.");
                assert!(app.path_drop.is_some(), "the file was dropped");
                assert!(app.checking.is_some(), "it cancelled the send before");
                assert_eq!(app.editor.text(), text);
            }
            // Anything else still ends the look-up.
            app.act(Command::Sidebar, w, cx);
            assert!(app.path_drop.is_none());
            app.act(Command::Sidebar, w, cx);
            app.focus_editor(w, cx);
            app.checking = None;
        })
        .unwrap();
    cx.background_executor().timer(settled).await;

    // Nobody has read the name of a file that just came.
    handle
        .update(cx, |app, w, cx| {
            let file = app.project().root.join("shell.txt");
            std::fs::write(&file, "shell").unwrap();
            app.drop_paths(vec![file], w, cx);
            assert!(app.path_drop.is_some(), "the drop was refused");
        })
        .unwrap();
    until(handle, cx, "the drop", |app| app.path_drop.is_none()).await;
    handle
        .read_with(cx, |app, _| {
            assert!(
                app.editor.text().contains("shell.txt"),
                "{:?}",
                app.notice.text
            );
        })
        .unwrap();
    list_key(handle, cx, "enter");
    assert!(!checking(handle, cx), "a name that just came was sent");
    handle
        .update(cx, |app, _, cx| {
            let field = (3, "Agent prompt");
            app.editor
                .set(&text, field, text.len(), "before the drop", cx);
            app.capture();
            assert_eq!(app.editor.text(), text);
        })
        .unwrap();
    cx.background_executor().timer(settled).await;

    // The native text keeps these to itself.
    #[cfg(not(axio_appkit))]
    {
        use crate::runner::{down, up};
        let holds = |cx: &mut AsyncApp, wanted: &str| {
            handle
                .read_with(cx, |app, _| assert_eq!(app.editor.text(), wanted))
                .unwrap();
        };
        handle
            .update(cx, |app, _, _| {
                let end = app.editor.text().len();
                app.editor.raw.borrow_mut().marked = Some(end - 1..end);
            })
            .unwrap();
        // As a system hands it over: it has no text for Return.
        down(handle, cx, "enter", false);
        up(handle, cx, "enter");
        assert!(!checking(handle, cx), "a word being composed was sent");
        holds(cx, &text);
        handle
            .update(cx, |app, _, _| app.editor.raw.borrow_mut().marked = None)
            .unwrap();
        for key in ["shift-enter", "alt-enter"] {
            list_key(handle, cx, key);
            holds(cx, &format!("{text}\n"));
            assert!(!checking(handle, cx), "{key} sent the draft");
            list_key(handle, cx, "backspace");
        }

        let set = || Command::Settings(crate::settings::Command::ReturnKey);
        handle
            .update(cx, |app, w, cx| app.act(set(), w, cx))
            .unwrap();
        wait_loaded(handle, cx).await;
        list_key(handle, cx, "enter");
        holds(cx, &format!("{text}\n"));
        assert!(!checking(handle, cx), "Return sent against the setting");
        list_key(handle, cx, "backspace");
        handle
            .update(cx, |app, w, cx| app.act(set(), w, cx))
            .unwrap();
        wait_loaded(handle, cx).await;

        list_key(handle, cx, crate::keys::hint("cmd-a", "ctrl-a"));
        list_key(handle, cx, "backspace");
        handle.update(cx, |app, _, _| app.notice.settle()).unwrap();
        list_key(handle, cx, "enter");
        handle
            .read_with(cx, |app, _| {
                assert!(app.checking.is_none() && app.editor.text().is_empty());
                assert!(app.notice.text.is_empty() && app.notice.problem.is_none());
            })
            .unwrap();
        list_key(handle, cx, crate::keys::hint("cmd-z", "ctrl-z"));
        holds(cx, &text);
        // Undo selects again what was selected.
        list_key(handle, cx, "end");
        cx.background_executor().timer(settled).await;

        // The system commits an accent, then hands over the Return that ended
        // it.
        let accent = |cx: &mut AsyncApp, commit: bool| {
            use gpui::EntityInputHandler;
            handle
                .update(cx, |app, w, cx| {
                    app.editor.view.update(cx, |view, cx| {
                        if commit {
                            view.replace_text_in_range(None, "´", w, cx);
                        } else {
                            view.replace_and_mark_text_in_range(None, "´", None, w, cx);
                        }
                    })
                })
                .unwrap();
        };
        accent(cx, false);
        accent(cx, true);
        list_key(handle, cx, "enter");
        assert!(!checking(handle, cx), "the end of a word sent the draft");
        holds(cx, &format!("{text}´"));
        list_key(handle, cx, "backspace");
        holds(cx, &text);
        let apart = Duration::from_millis(150);
        cx.background_executor().timer(apart).await;

        // Held since another app had the keyboard, so only its mark tells.
        down(handle, cx, "enter", true);
        assert!(!checking(handle, cx), "a held Return sent the draft");
        up(handle, cx, "enter");
        cx.background_executor().timer(apart).await;

        // X11 does not mark the presses of a key that is held down.
        down(handle, cx, "enter", false);
        assert!(checking(handle, cx));
        handle.update(cx, |app, _, _| app.checking = None).unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(150))
            .await;
        let x11 = cx.update(|cx| cx.compositor_name()) == "X11";
        for marked in [Some(true), x11.then_some(false)].into_iter().flatten() {
            down(handle, cx, "enter", marked);
            assert!(!checking(handle, cx), "a held Return sent the draft");
        }
        up(handle, cx, "enter");
        cx.background_executor()
            .timer(Duration::from_millis(150))
            .await;
    }

    list_key(handle, cx, "enter");
    handle
        .update(cx, |app, _, _| {
            assert!(app.checking.is_some(), "Return did not send the draft");
            assert_eq!(app.editor.text(), text);
            let agent = &mut app.project_mut().chat_mut().agent;
            let _ = agent.agree(crate::agent::Mode::Alone);
        })
        .unwrap();
    wait_notice(handle, cx, "Nothing sent. What this chat may do changed").await;
    handle
        .update(cx, |app, _, _| {
            app.project_mut().chat_mut().agent.forget_rights();
        })
        .unwrap();
}

async fn verify_restart(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    wait_loaded(handle, cx).await;
    let index = handle
        .read_with(cx, |app, _| {
            let p = app.project();
            assert!(p.history.catalog.is_some());
            assert!(p.chat().note.is_empty() && p.drafts.is_none());
            let keys = p.organized_keys();
            assert_eq!(keys.len(), 2);
            assert!(p.organized.iter().all(|row| keys.contains(&row.key)));
            app.index
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            let p = app.project();
            let rows = p.visible_saved("", false);
            assert_eq!(rows.len(), 50);
            assert_eq!(rows[0].id, "day-00");
            assert_eq!(p.saved_label(rows[0]), "Lagoon 山");
            assert!(!rows.iter().any(|row| row.id == "day-52"));
            app.act(Command::Chats(chats::Command::Search), w, cx);
            app.field.set("lagoon", (4, "Search chats"), 6, "", cx);
        })
        .unwrap();
    load(handle, cx, Command::Chats(chats::Command::SearchSaved)).await;
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.project().visible_saved("lagoon", false).len(), 1)
        })
        .unwrap();
    load(
        handle,
        cx,
        Command::Chats(chats::Command::Restore(index, "day-00".into())),
    )
    .await;
    handle
        .update(cx, |app, w, cx| {
            let chat = app.project().chat();
            assert!(chat.pinned);
            assert_eq!(chat.label(), "Lagoon 山");
            assert_eq!(chat.prompts(), ["island 00"]);
            app.act(Command::Chats(chats::Command::Rename), w, cx);
            app.field.set("", (5, "Chat name"), 0, "", cx);
            app.act(Command::Chats(chats::Command::ApplyTitle), w, cx);
            assert_eq!(app.project().chat().label(), "island 00");
            assert!(app.project().chat().pinned);
            assert_eq!(app.project().organized_keys().len(), 2);
            app.act(Command::Chats(chats::Command::Pin), w, cx);
            assert_eq!(app.project().organized_keys().len(), 1);
            app.act(Command::Chats(chats::Command::Archived), w, cx);
            app.act(
                Command::Chats(chats::Command::Restore(index, "day-52".into())),
                w,
                cx,
            );
            assert!(app.project().history.loading);
            app.act(Command::Chats(chats::Command::Archived), w, cx);
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(
                app.project().chat().agent.session.as_deref(),
                Some("day-00")
            );
            assert!(app.project().has_archives());
            app.act(Command::Chats(chats::Command::Archived), w, cx);
        })
        .unwrap();
    load(
        handle,
        cx,
        Command::Chats(chats::Command::Restore(index, "day-52".into())),
    )
    .await;
    handle
        .update(cx, |app, _, _| {
            assert!(!app.archived && !app.project().chat().archived);
            assert_eq!(app.project().chat().prompts(), ["island 52"]);
            assert!(app.project().organized_keys().is_empty());
            app.project_mut()
                .forget_organization(&crate::drafts::data_dir().unwrap())
                .unwrap();
            assert!(app.project().organization.is_none());
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.act(
                Command::Chats(chats::Command::Restore(index, "day-50".into())),
                w,
                cx,
            );
            assert!(app.project().history.loading);
            app.act(Command::Find(find::Command::Show), w, cx);
            assert!(app.find.surface.is_some());
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            let p = app.project();
            assert_eq!(
                p.chat().agent.session.as_deref(),
                Some("day-52"),
                "a saved chat stole Find"
            );
            assert!(
                p.work
                    .chats
                    .iter()
                    .any(|chat| chat.agent.session.as_deref() == Some("day-50"))
            );
            assert!(app.find.field.focused(w, cx));
            app.act(Command::Find(find::Command::Close), w, cx);
        })
        .unwrap();
    new_during_read(handle, cx, index).await;
    browse_pages(handle, cx, index).await;
    eprintln!(
        "Organization trial passed. Restored a pinned chat beyond page one by its local name, unarchived a second chat and removed local settings."
    );
}

async fn new_during_read(handle: WindowHandle<Axio>, cx: &mut AsyncApp, index: usize) {
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Chats(chats::Command::New), w, cx)
        })
        .unwrap();
    for id in ["day-49", "day-48"] {
        let fresh = handle
            .update(cx, |app, w, cx| {
                let before = app.project().selected;
                app.act(
                    Command::Chats(chats::Command::Restore(index, id.into())),
                    w,
                    cx,
                );
                assert!(app.project().history.loading);
                app.act(Command::Chats(chats::Command::New), w, cx);
                assert_eq!(app.project().selected, before);
                app.project().chat().added
            })
            .unwrap();
        wait_loaded(handle, cx).await;
        handle
            .read_with(cx, |app, _| {
                let p = app.project();
                assert!(p.chat().added == fresh, "a late read replaced New chat");
                assert!(
                    p.work
                        .chats
                        .iter()
                        .any(|chat| chat.agent.session.as_deref() == Some(id))
                );
            })
            .unwrap();
    }
}

fn link(app: &Axio, name: &str) -> String {
    crate::transcript::blocks(app.project().chat(), false)
        .into_iter()
        .flat_map(|block| block.runs)
        .find(|run| run.text == name)
        .and_then(|run| run.href)
        .unwrap_or_else(|| panic!("Missing {name} link"))
}

async fn browse_pages(handle: WindowHandle<Axio>, cx: &mut AsyncApp, index: usize) {
    load(
        handle,
        cx,
        Command::Chats(chats::Command::Restore(index, "day-51".into())),
    )
    .await;
    find_all(handle, cx).await;
    let snapshot = handle
        .update(cx, |app, w, cx| {
            // Mimic an older snapshot without rewriting the underlying session.
            let chat = app.project_mut().chat_mut();
            let original = chat.saved_cursor.clone().unwrap();
            chat.saved_cursor.as_mut().unwrap().snapshot = "outdated".into();
            chat.saved_recall.clear();
            chat.transcript = Some(vec![Part::Question("old version".into())]);
            chat.follow_ups.push_back(crate::project::FollowUp::new(
                "in queue",
                crate::drafts::now(),
            ));
            app.act(Command::Commands, w, cx);
            app.field.set(
                "Refresh saved chat",
                (12, "Find text in project"),
                18,
                "",
                cx,
            );
            app.update_picker(0, w, cx);
            let picker = app.picker.as_ref().unwrap();
            assert!(
                picker
                    .matches
                    .iter()
                    .any(|i| picker.entries[*i].label == "Refresh saved chat")
            );
            app.choose(w, cx);
            assert!(app.project().history.loading);
            original
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.editor.text(), "my pending edits");
            let chat = app.project_mut().chat_mut();
            assert_eq!(chat.saved_cursor.as_ref(), Some(&snapshot));
            assert_eq!(
                chat.saved_recall.last().map(String::as_str),
                Some("New question")
            );
            assert_eq!(&*chat.follow_ups.pop_front().unwrap().text, "in queue");
        })
        .unwrap();
    let (earlier, selected) = handle
        .update(cx, |app, w, cx| {
            let text = app.transcript.raw.borrow().text.clone();
            assert!(text.contains("Last reply") && !text.contains("Old question 山"));
            let href = link(app, "Show earlier messages");
            assert_eq!(app.editor.text(), "my pending edits");
            app.follow(&href, w, cx);
            assert!(app.project().history.loading);
            (href, app.project().selected)
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(app.transcript.raw.borrow().text.contains("Deep blue."));
            assert_eq!(app.editor.text(), "my pending edits");
            app.follow(&earlier, w, cx);
            assert!(
                !app.project().history.loading,
                "old links cannot navigate the new page"
            );
            let next = link(app, "Show newer messages");
            app.follow(&next, w, cx);
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(app.transcript.raw.borrow().text.contains("Last reply"));
            app.act(Command::Chats(chats::Command::Search), w, cx);
            app.field
                .set("Old question 山", (4, "Search chats"), 14, "", cx);
        })
        .unwrap();
    load(handle, cx, Command::Chats(chats::Command::SearchSaved)).await;
    handle
        .update(cx, |app, w, cx| {
            assert!(
                app.project()
                    .matching("old question 山", false)
                    .contains(&selected)
            );
            app.act(Command::Chats(chats::Command::Show(index, selected)), w, cx);
            assert!(app.project().history.loading);
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(app.find.count, "1 of 1");
            let text = app.transcript.raw.borrow();
            assert_eq!(&text.text[text.range()], "Old question 山");
            drop(text);
            app.act(Command::Find(find::Command::Close), w, cx);
            assert_eq!(app.editor.text(), "my pending edits");
            let latest = link(app, "Jump to latest");
            app.follow(&latest, w, cx);
            assert!(app.project().history.loading);
            app.act(Command::Chats(chats::Command::New), w, cx);
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_ne!(app.project().selected, selected);
            app.act(Command::Chats(chats::Command::Show(index, selected)), w, cx);
            app.sync_transcript();
            assert!(app.transcript.raw.borrow().text.contains("Old question 山"));
            assert_eq!(app.editor.text(), "my pending edits");
            app.act(Command::Chats(chats::Command::Latest), w, cx);
            assert!(app.project().history.loading);
            use gpui::Focusable;
            w.focus(&app.transcript.view.focus_handle(cx), cx);
            let mut text = app.transcript.raw.borrow_mut();
            let at = text.text.find("Old question 山").unwrap();
            text.select(at, at + "Old question".len());
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            let text = app.transcript.raw.borrow();
            assert_eq!(
                &text.text[text.range()],
                "Old question",
                "a late page cleared a new selection"
            );
            drop(text);
            // An explicit second jump can leave the selection that predates it.
            app.act(Command::Chats(chats::Command::Latest), w, cx);
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    handle
        .read_with(cx, |app, _| {
            assert!(app.transcript.raw.borrow().text.contains("Last reply"));
            assert_eq!(app.editor.text(), "my pending edits");
        })
        .unwrap();
    handle
        .update(cx, |app, w, cx| {
            let previous = link(app, "Show earlier messages");
            app.follow(&previous, w, cx);
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            app.act(Command::Prompt(prompt::Command::Draft), w, cx)
        })
        .unwrap();
    let key = |cx: &mut AsyncApp, key| super::list_key(handle, cx, key);
    let draft = |cx: &AsyncApp| handle.read_with(cx, |app, _| app.editor.text()).unwrap();
    key(cx, crate::keys::hint("cmd-z", "ctrl-z"));
    assert_eq!(draft(cx), "");
    key(cx, "up");
    assert_eq!(draft(cx), "New question");
    key(cx, "up");
    assert_eq!(draft(cx), "Old question 山");
    key(cx, "down");
    key(cx, "down");
    assert_eq!(draft(cx), "");
    eprintln!(
        "Transcript pages passed. Read earlier and newer messages, found an older question, preserved a draft and rejected stale navigation."
    );
}

async fn find_all(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            assert!(
                app.editor
                    .insert(app.editor.draft_stamp(), "my pending edits")
            );
            app.act(Command::Find(find::Command::Show), w, cx);
            app.find
                .field
                .set("cafe\u{301} tide", (6, "Find"), 0, "", cx);
            app.update_find(0);
            assert_eq!(app.find.count, "Enter to search all");
            app.act(Command::Find(find::Command::Next), w, cx);
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, _, cx| {
            let view = app.transcript.raw.borrow();
            assert_eq!(
                &view.text[view.range()],
                "Café tide",
                "Find must reach visible reply text on earlier pages"
            );
            drop(view);
            assert_eq!(app.find.count, "1 of 1");
            app.find.field.set("tide", (6, "Find"), 4, "", cx);
            app.update_find(0);
            assert_eq!(app.find.count, "1 of 2");
        })
        .unwrap();
    AnyWindowHandle::from(handle)
        .update(cx, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    let key = |cx: &mut AsyncApp, key| super::list_key(handle, cx, key);
    for (step, page, count, near) in [
        ("enter", 1, "2 of 3", "Near "),
        ("enter", 2, "3 of 3", "Far "),
        ("enter", 1, "1 of 3", "Café "),
        ("shift-enter", 2, "3 of 3", "Far "),
        ("shift-enter", 1, "2 of 3", "Near "),
    ] {
        key(cx, step);
        wait_loaded(handle, cx).await;
        handle
            .update(cx, |app, w, cx| {
                assert!(app.find.field.focused(w, cx), "Find lost keyboard focus");
                assert_eq!(app.find.count, count);
                assert_eq!(app.find_pages().unwrap().page, page);
                let d = app.transcript.raw.borrow();
                assert_eq!(&d.text[d.range()], "tide");
                assert!(d.text[..d.range().start].ends_with(near));
                assert_eq!(app.editor.text(), "my pending edits");
            })
            .unwrap();
    }
    // The text field can change just before its asynchronous edit signal.
    handle
        .update(cx, |app, w, cx| {
            app.find.field.set("Last reply", (6, "Find"), 0, "", cx);
            app.act(Command::Find(find::Command::Next), w, cx);
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(
                app.find.count, "1 of 1",
                "a changed query cannot borrow cached counts"
            );
            let d = app.transcript.raw.borrow();
            assert_eq!(&d.text[d.range()], "Last reply");
            drop(d);
            let mut turn = crate::agent::Answer::default();
            turn.text = "Fresh tide".into();
            turn.status = "Complete";
            app.project_mut().chat_mut().agent.history.push(turn);
            app.sync_transcript();
            app.find.field.set("tide", (6, "Find"), 4, "", cx);
            app.update_find(0);
            app.act(Command::Find(find::Command::Next), w, cx);
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    for (step, count, near) in [
        ("shift-enter", "4 of 4", "Fresh "),
        ("enter", "1 of 4", "Café "),
    ] {
        key(cx, step);
        wait_loaded(handle, cx).await;
        handle
            .read_with(cx, |app, _| {
                assert_eq!(app.find.count, count);
                let d = app.transcript.raw.borrow();
                assert!(d.text[..d.range().start].ends_with(near));
            })
            .unwrap();
    }
    let position = handle
        .update(cx, |app, w, cx| {
            app.project_mut().chat_mut().agent.history.pop();
            app.sync_transcript();
            app.find.field.set("Far tide", (6, "Find"), 0, "", cx);
            app.update_find(0);
            app.act(Command::Find(find::Command::Next), w, cx);
            assert!(app.find.pages.busy());
            app.find.field.set("invisible", (6, "Find"), 0, "", cx);
            app.update_find(0);
            assert!(!app.find.pages.busy());
            app.act(Command::Find(find::Command::Next), w, cx);
            let d = app.transcript.raw.borrow();
            (d.scroll, d.range())
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    handle
        .update(cx, |app, w, cx| {
            assert_eq!(
                app.find.count, "No matches",
                "a hidden URL must not change the page"
            );
            assert_eq!(app.find_pages().unwrap().page, 1);
            let d = app.transcript.raw.borrow();
            assert_eq!((d.scroll, d.range()), position);
            drop(d);
            app.find.field.set("Far tide", (6, "Find"), 0, "", cx);
            app.update_find(0);
            app.act(Command::Find(find::Command::Next), w, cx);
            assert!(app.find.pages.busy());
            app.act(Command::Find(find::Command::Close), w, cx);
            assert!(!app.find.pages.busy());

            app.act(Command::Chats(chats::Command::Latest), w, cx);
        })
        .unwrap();
    wait_loaded(handle, cx).await;
    eprintln!(
        "Conversation Find passed. Searched older replies, wrapped in both directions and cancelled a pending search."
    );
}
