use super::*;
use crate::drafts::tests::{store, stored};
use crate::project::{FollowUp, MAX_FOLLOW_UPS, fixture};
use crate::saved::Saved;

fn row(id: &str) -> Saved {
    Saved {
        id: id.into(),
        key: fingerprint(id.as_bytes()),
        title: "saved title".into(),
        turns: 1,
        state: "ready",
        modified: String::new(),
        agent: None,
    }
}

fn queue(p: &mut Project, text: &str) {
    p.chat_mut().note = text.into();
    p.chat_mut().queue().unwrap();
}

fn texts(chat: &Chat) -> Vec<&str> {
    chat.follow_ups.iter().map(|f| &*f.text).collect()
}

fn copies(path: &Path) -> Vec<Vec<String>> {
    let doc: Value = serde_json::from_str(&stored(path)).unwrap();
    let list = |v: &Value| v.as_array().unwrap().clone();
    list(&doc["queues"])
        .iter()
        .map(|q| {
            list(&q["items"])
                .iter()
                .map(|i| i["text"].as_str().unwrap().to_owned())
                .collect()
        })
        .collect()
}

#[test]
fn removal_targets_one_queue_snapshot_without_touching_the_draft() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    for text in ["same", "keep", "same"] {
        queue(&mut p, text);
    }
    let item = p.chat().queued(0);
    p.chat_mut().note = "in progress 🌊".into();
    p.chat_mut().cursor = 3;
    let other = Chat::default().queued(0);
    assert!(p.remove_follow_up(&other).is_err());
    p.remove_follow_up(&item).unwrap();
    assert!(p.remove_follow_up(&item).is_err());
    assert_eq!(texts(p.chat()), ["keep", "same"]);
    assert_eq!(p.chat().note, "in progress 🌊");
    assert_eq!(p.chat().cursor, 3);
    assert!(p.queues.is_none());
}

#[test]
fn removal_updates_recovery_and_keeps_the_queue_on_write_failure() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, now()).unwrap();
    queue(&mut p, "keep");
    queue(&mut p, "remove");
    p.save_queues(now()).unwrap();
    let path = FILE.path(&data, &p.root);
    p.remove_follow_up(&p.chat().queued(1)).unwrap();
    assert_eq!(copies(&path), [["keep"]]);
    let item = p.chat().queued(0);
    // Put the original file back, including its modification time.
    let old = path.with_extension("original");
    fs::rename(&path, &old).unwrap();
    let changed = store(&path, "changed outside");
    assert!(p.remove_follow_up(&item).is_err());
    assert_eq!(texts(p.chat()), ["keep"]);
    assert_eq!(fs::read(&path).unwrap(), changed);
    fs::remove_file(&path).unwrap();
    fs::rename(&old, &path).unwrap();
    p.remove_follow_up(&item).unwrap();
    assert!(!path.exists());
    assert!(p.chat().follow_ups.is_empty());
}

#[test]
fn closing_the_project_flushes_both_stores_without_restoring_the_queue_on_open() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, None).unwrap();
    p.enable_queues(&data, false, now()).unwrap();
    queue(&mut p, "next after restart");
    p.chat_mut().note = "keep the current draft".into();
    p.close_preserving_data().unwrap();
    let mut p = Project::open(&root).unwrap();
    p.check_queues(&data, now());
    assert!(p.queues_found);
    assert!(p.chat().follow_ups.is_empty());
    assert!(stored(&DRAFT_FILE.path(&data, &p.root)).contains("keep the current draft"));
    assert_eq!(p.enable_queues(&data, true, now()).unwrap(), (1, 0));
    assert!(p.chat().follow_ups.is_empty());
    assert!(
        p.work
            .chats
            .iter()
            .any(|c| texts(c) == ["next after restart"])
    );
}

#[test]
fn draft_recovery_never_keeps_a_queue() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, Some(Panes::default()))
        .unwrap();
    queue(&mut p, "queued only");
    p.chat_mut().note = "a draft".into();
    p.flush_recovery(false).unwrap();
    p.save_queues(now()).unwrap();
    assert!(p.queues.is_none() && p.queue_recovery() == "Off");
    assert!(p.loses_follow_ups());
    assert!(!data.join("desktop/queues").exists());
    assert!(!stored(&DRAFT_FILE.path(&data, &p.root)).contains("queued only"));
}

#[test]
fn a_queue_returns_to_its_own_chat_in_order_after_process_loss() {
    if let Some(dir) = std::env::var_os("AXIO_TEST_QUEUE_CHILD") {
        let dir = Path::new(&dir);
        let mut p = Project::open(&dir.join("project")).unwrap();
        p.enable_queues(&dir.join("data"), false, now()).unwrap();
        p.chat_mut().agent.session = Some("private-alpha".into());
        for text in ["same", "🪸 middle", "same", "last"] {
            queue(&mut p, text);
        }
        let last = p.chat().queued(3);
        assert!(p.chat_mut().make_next(&last));
        p.chat_mut().note = "composer".into();
        p.new_chat();
        queue(&mut p, "never sent");
        assert_eq!(p.save_queues(now()).unwrap(), 0);
        std::process::exit(0);
    }
    let home = fixture();
    let (root, data) = (home.join("project"), home.join("data"));
    fs::create_dir(&root).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "drafts::queues::tests::a_queue_returns_to_its_own_chat_in_order_after_process_loss",
        ])
        .env("AXIO_TEST_QUEUE_CHILD", &*home)
        .status()
        .unwrap();
    assert!(status.success());

    let mut p = Project::open(&root).unwrap();
    p.chat_mut().note = "unrelated".into();
    let path = FILE.path(&data, &p.root);
    let raw = stored(&path);
    assert!(!raw.contains("private-alpha") && !raw.contains("composer"));
    #[cfg(unix)]
    {
        assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
        let folder = path.parent().unwrap().metadata().unwrap();
        assert_eq!(folder.mode() & 0o777, 0o700);
    }

    // Opening the folder only reports the copies. Turning recovery on without
    // choosing them is refused.
    p.check_queues(&data, now());
    assert!(p.queues_found && p.queue_recovery() == "Copies found");
    assert_eq!(
        p.waiting_follow_ups(Some(&fingerprint(b"private-alpha"))),
        0
    );
    assert!(p.enable_queues(&data, false, now()).is_err());
    assert!(p.work.chats.len() == 1 && p.chat().follow_ups.is_empty());
    let early = p.restore(row("private-beta"), vec![]);
    assert!(p.work.chats[early].follow_ups.is_empty());

    assert_eq!(p.enable_queues(&data, true, now()).unwrap(), (1, 4));
    assert_eq!(
        p.waiting_follow_ups(Some(&fingerprint(b"private-alpha"))),
        4
    );
    assert_eq!(p.waiting_follow_ups(Some(&fingerprint(b"private-beta"))), 0);
    assert_eq!(p.queue_summary(), "On · 4 waiting");
    assert_eq!((p.selected, p.chat().note.as_str()), (0, "unrelated"));
    assert!(p.chat().follow_ups.is_empty());
    assert!(p.work.chats[early].follow_ups.is_empty());
    let separate = p.work.chats.last().unwrap();
    assert_eq!(texts(separate), ["never sent"]);
    assert!(separate.agent.session.is_none());
    assert_eq!(separate.label(), "Recovered follow-ups");
    p.save_queues(now()).unwrap();
    assert!(stored(&path).contains("🪸 middle"));

    let other = p.restore(row("private-gamma"), vec![]);
    assert!(p.work.chats[other].follow_ups.is_empty());
    let own = p.restore(row("private-alpha"), vec![]);
    assert_eq!(
        p.waiting_follow_ups(Some(&fingerprint(b"private-alpha"))),
        0
    );
    assert_eq!(p.queue_summary(), "On");
    assert_eq!(
        texts(&p.work.chats[own]),
        ["last", "same", "🪸 middle", "same"]
    );
    assert!(p.work.chats.iter().all(|c| c.agent.history.is_empty()));
    assert!(p.work.chats[own].note.is_empty() && !p.work.busy());
    assert_eq!(p.save_queues(now()).unwrap(), 0);
    assert!(!p.loses_follow_ups());
}

#[test]
fn every_queue_change_replaces_the_copy_and_the_last_one_removes_it() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    queue(&mut p, "before opting in");
    assert_eq!(p.enable_queues(&data, false, now()).unwrap(), (0, 0));
    queue(&mut p, "second");
    p.save_queues(now()).unwrap();
    let path = FILE.path(&data, &p.root);
    assert_eq!(copies(&path), [["before opting in", "second"]]);
    let second = p.chat().queued(1);
    assert!(p.chat_mut().make_next(&second));
    p.save_queues(now()).unwrap();
    assert_eq!(copies(&path), [["second", "before opting in"]]);
    p.chat_mut().recall_next().unwrap();
    p.save_queues(now()).unwrap();
    assert_eq!(copies(&path), [["before opting in"]]);
    p.chat_mut().note = "second, edited".into();
    p.chat_mut().queue().unwrap();
    p.save_queues(now()).unwrap();
    assert_eq!(copies(&path), [["second, edited", "before opting in"]]);
    for _ in 0..2 {
        p.chat_mut().recall_next().unwrap();
        p.chat_mut().note.clear();
    }
    p.save_queues(now()).unwrap();
    assert!(!path.exists());
    assert_eq!(p.queue_recovery(), "On");
    queue(&mut p, "again");
    p.save_queues(now()).unwrap();
    assert_eq!(copies(&path), [["again"]]);
}

#[test]
fn recovery_puts_older_items_first_or_changes_nothing() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, now()).unwrap();
    p.chat_mut().agent.session = Some("one".into());
    for n in 0..5 {
        queue(&mut p, &format!("old {n}"));
    }
    p.new_chat();
    queue(&mut p, "no session");
    p.save_queues(now()).unwrap();
    drop(p);
    let path = FILE.path(&data, &root.canonicalize().unwrap());
    let before = fs::read(&path).unwrap();

    let mut q = Project::open(&root).unwrap();
    let own = q.restore(row("one"), vec![]);
    q.choose_chat(own);
    for n in 0..4 {
        queue(&mut q, &format!("new {n}"));
    }
    assert!(q.enable_queues(&data, true, now()).is_err());
    assert!(q.queues.is_none() && q.work.chats.len() == 2);
    assert_eq!(texts(q.chat()), ["new 0", "new 1", "new 2", "new 3"]);
    assert_eq!(fs::read(&path).unwrap(), before);

    q.chat_mut().recall_next().unwrap();
    q.chat_mut().note.clear();
    let stale = q.chat().queued(0);
    assert_eq!(q.enable_queues(&data, true, now()).unwrap(), (6, 0));
    assert_eq!(
        texts(q.chat()),
        [
            "old 0", "old 1", "old 2", "old 3", "old 4", "new 1", "new 2", "new 3"
        ]
    );
    // A list opened before recovery now names different rows.
    assert!(q.chat_mut().load_queued(&stale).is_err());
}

#[test]
fn each_item_expires_seven_days_after_it_was_queued() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, 100).unwrap();
    p.chat_mut().follow_ups = [FollowUp::new("older", 100), FollowUp::new("newer", 200)].into();
    assert_eq!(p.save_queues(200).unwrap(), 0);
    let path = FILE.path(&data, &p.root);
    // Neither moving an item nor learning the chat's ID renews it.
    let newer = p.chat().queued(1);
    p.chat_mut().make_next(&newer);
    p.chat_mut().agent.session = Some("late".into());
    assert_eq!(p.save_queues(99 + TTL).unwrap(), 0);
    assert_eq!(copies(&path), [["newer", "older"]]);
    assert!(stored(&path).contains(&fingerprint(b"late")));
    for time in [100 + TTL, 101 + TTL] {
        assert_eq!(p.save_queues(time).unwrap(), 1);
        assert_eq!(copies(&path), [["newer"]]);
    }
    assert_eq!(texts(p.chat()), ["newer", "older"]);
    assert!(p.loses_follow_ups() && p.queue_recovery() == "Some not saved");
    drop(p);

    let mut q = Project::open(&root).unwrap();
    assert_eq!(q.enable_queues(&data, true, 199 + TTL).unwrap(), (0, 1));
    // The saved chat can open long after recovery.
    let mut chat = Chat::default();
    q.attach_queue(&mut chat, &fingerprint(b"late"), 200 + TTL);
    assert!(chat.follow_ups.is_empty());
    q.save_queues(200 + TTL).unwrap();
    assert!(!path.exists());
}

#[test]
fn a_clock_that_moves_back_leaves_a_readable_copy_and_no_repeated_writes() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, 1000).unwrap();
    p.chat_mut().follow_ups = [FollowUp::new("ahead", 1000)].into();
    p.save_queues(500).unwrap();
    let path = FILE.path(&data, &p.root);
    let before = stored(&path);
    p.save_queues(501).unwrap();
    assert_eq!(stored(&path), before);
    drop(p);
    let mut q = Project::open(&root).unwrap();
    assert_eq!(q.enable_queues(&data, true, 500).unwrap(), (1, 0));
}

#[test]
fn opening_a_folder_prunes_expired_copies() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, 10).unwrap();
    p.chat_mut().follow_ups = [FollowUp::new("old", 10)].into();
    p.save_queues(10).unwrap();
    drop(p);
    let mut q = Project::open(&root).unwrap();
    q.check_queues(&data, 9 + TTL);
    assert!(q.queues_found);
    q.check_queues(&data, 10 + TTL);
    assert!(!q.queues_found && !FILE.available(&data, &q.root));
}

#[test]
fn skipped_items_stay_open_and_are_counted() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, now()).unwrap();
    for text in ["first", "password=synthetic", "third"] {
        queue(&mut p, text);
    }
    assert_eq!(p.save_queues(now()).unwrap(), 1);
    let path = FILE.path(&data, &p.root);
    assert_eq!(copies(&path), [["first", "third"]]);
    assert_eq!(texts(p.chat()), ["first", "password=synthetic", "third"]);
    assert!(p.loses_follow_ups() && p.queue_recovery() == "Some not saved");
    let secret = p.chat().queued(1);
    p.chat_mut().load_queued(&secret).unwrap();
    assert_eq!(p.save_queues(now()).unwrap(), 0);
    assert!(!p.loses_follow_ups() && p.queue_recovery() == "On");
}

#[test]
fn a_waiting_chat_cannot_supply_the_copy_for_an_identical_unsent_message() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, now()).unwrap();
    let twin = FollowUp::new("same words", now());
    for n in 0..MAX_COUNT {
        if n.is_multiple_of(MAX_FOLLOW_UPS) {
            if n != 0 {
                p.new_chat();
            }
            p.chat_mut().agent.session = Some(format!("waiting-{n}"));
        }
        p.chat_mut().follow_ups.push_back(twin.clone());
    }
    assert_eq!(p.save_queues(now()).unwrap(), 0);
    drop(p);

    let mut p = Project::open(&root).unwrap();
    assert_eq!(p.enable_queues(&data, true, now()).unwrap(), (0, MAX_COUNT));
    p.chat_mut().agent.session = Some("open".into());
    p.chat_mut().follow_ups.push_back(twin);
    assert_eq!(p.save_queues(now()).unwrap(), 1);
    assert!(
        !p.next_is_copied(0),
        "a failed launch would discard the only copy of the open chat's message"
    );
    assert_eq!(p.waiting_follow_ups(None), MAX_COUNT);
}

#[test]
fn a_full_store_keeps_the_items_already_saved() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, 1000).unwrap();
    let note = "n ".repeat(32 * 1024);
    // An earlier chat must not push out what a later one already saved.
    p.new_chat();
    for i in 0..MAX_BYTES / note.len() {
        if p.chat().follow_ups.len() == MAX_FOLLOW_UPS {
            p.new_chat();
        }
        let item = FollowUp::new(&note, i as u64 + 1);
        p.chat_mut().follow_ups.push_back(item);
    }
    assert_eq!(p.save_queues(1000).unwrap(), 0);
    let path = FILE.path(&data, &p.root);
    let before = stored(&path);
    p.choose_chat(0);
    // One is newer than every copy. The other was queued first, never saved.
    p.chat_mut().follow_ups = [FollowUp::new("late", 1000), FollowUp::new("early", 0)].into();
    assert_eq!(p.save_queues(1000).unwrap(), 2);
    assert!(stored(&path) == before);

    for chat in &mut p.work.chats {
        chat.follow_ups.clear();
    }
    for n in 0..MAX_COUNT + 1 {
        if p.chat().follow_ups.len() == MAX_FOLLOW_UPS {
            p.new_chat();
        }
        let item = FollowUp::new(&format!("item {n}"), n as u64);
        p.chat_mut().follow_ups.push_back(item);
    }
    assert_eq!(p.save_queues(1000).unwrap(), 1);
    assert!(!stored(&path).contains("item 128"));
    drop(p);
    let mut q = Project::open(&root).unwrap();
    let (restored, _) = q.enable_queues(&data, true, 1000).unwrap();
    assert_eq!(restored, MAX_COUNT);
}

#[test]
fn waiting_queues_can_open_in_separate_chats() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, now()).unwrap();
    p.chat_mut().agent.session = Some("deleted".into());
    queue(&mut p, "first");
    queue(&mut p, "second");
    p.save_queues(now()).unwrap();
    drop(p);
    let mut q = Project::open(&root).unwrap();
    assert_eq!(q.enable_queues(&data, true, now()).unwrap(), (0, 2));
    q.save_queues(now()).unwrap();
    assert_eq!(q.separate_queues(now()), 2);
    assert_eq!(q.separate_queues(now()), 0);
    assert!(q.selected == 0 && q.chat().follow_ups.is_empty());
    assert_eq!(texts(&q.work.chats[1]), ["first", "second"]);
    q.save_queues(now()).unwrap();
    let path = FILE.path(&data, &q.root);
    assert_eq!(copies(&path), [["first", "second"]]);
    assert!(!stored(&path).contains(&fingerprint(b"deleted")));
}

#[test]
fn one_window_owns_the_copy_and_never_overwrites_one_it_cannot_read() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, 50).unwrap();
    let mut other = Project::open(&root).unwrap();
    assert!(other.enable_queues(&data, false, 50).is_err());
    p.chat_mut().follow_ups = [FollowUp::new("mine", 50)].into();
    p.save_queues(50).unwrap();
    assert!(other.forget_queues(&data).is_err());
    let path = FILE.path(&data, &p.root);
    let good = stored(&path);
    fs::write(&path, "changed elsewhere").unwrap();
    // Even an unchanged queue must not claim a copy it no longer has.
    assert!(p.save_queues(51).is_err());
    assert!(p.loses_follow_ups() && p.queue_recovery() == "Not saving");
    assert_eq!(fs::read(&path).unwrap(), b"changed elsewhere");
    drop(p);

    let key = fingerprint(b"chat");
    let id = fingerprint(root.canonicalize().unwrap().as_os_str().as_encoded_bytes());
    let doc = |queues: Value| json!({"version":1,"project":id,"queues":queues}).to_string();
    let item = json!({"text":"x","queued":1});
    for bad in [
        "not json".to_owned(),
        good.replace("\"queued\":50", "\"queued\":999"),
        doc(json!([{"chat":"private-id","items":[item]}])),
        doc(json!([{"chat":null,"items":[]}])),
        doc(json!([{"chat":null,"items":vec![item.clone(); MAX_FOLLOW_UPS + 1]}])),
        doc(json!([{"chat":key,"items":[item]},{"chat":key,"items":[item]}])),
        doc(json!([{"chat":null,"items":[{"text":" ","queued":1}]}])),
        doc(json!([{"chat":null,"items":[{"text":"n".repeat(65537),"queued":1}]}])),
    ] {
        let bytes = store(&path, &bad);
        for recover in [false, true] {
            assert!(other.enable_queues(&data, recover, 60).is_err());
        }
        other.check_queues(&data, 60);
        assert!(other.queues_found && other.queues.is_none());
        assert!(other.work.chats.len() == 1 && other.chat().follow_ups.is_empty());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    // The user can still delete a copy that Axio cannot read.
    other.forget_queues(&data).unwrap();
    assert!(!path.exists() && !other.queues_found);
}

#[test]
fn turning_off_deletes_only_queue_copies_and_removal_deletes_both() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, None).unwrap();
    p.enable_queues(&data, false, now()).unwrap();
    queue(&mut p, "queued");
    p.chat_mut().note = "draft".into();
    p.flush_recovery(false).unwrap();
    p.save_queues(now()).unwrap();
    let (drafts, queues) = (DRAFT_FILE.path(&data, &p.root), FILE.path(&data, &p.root));
    p.forget_queues(&data).unwrap();
    assert!(drafts.exists() && !queues.exists() && p.drafts.is_some());
    assert_eq!(texts(p.chat()), ["queued"]);
    p.save_queues(now()).unwrap();
    assert!(!queues.exists());

    p.enable_queues(&data, false, now()).unwrap();
    p.save_queues(now()).unwrap();
    p.forget(&data).unwrap();
    assert!(!drafts.exists() && queues.exists() && p.queues.is_some());
    p.enable_recovery(&data, false, None).unwrap();
    p.flush_recovery(false).unwrap();
    // Nothing is deleted when another window still holds the queue copies.
    let held = p.queues.take();
    assert!(p.remove(&data).is_err());
    assert!(drafts.exists() && queues.exists());
    p.queues = held;
    p.remove(&data).unwrap();
    assert!(!drafts.exists() && !queues.exists());
    assert!(p.queues.is_none() && p.root.as_os_str().is_empty());
}

#[test]
fn clearing_chats_after_close_never_clears_their_copies() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, now()).unwrap();
    queue(&mut p, "keep me");
    assert_eq!(p.close_queues(now()).unwrap(), 0);
    let path = FILE.path(&data, &p.root);
    p.work = Default::default();
    assert!(p.save_queues(now()).is_err());
    assert_eq!(copies(&path), [["keep me"]]);
    drop(p);
    let mut q = Project::open(&root).unwrap();
    assert_eq!(q.enable_queues(&data, true, now()).unwrap(), (1, 0));
}

#[test]
fn recovery_handoff_keeps_the_loaded_draft_before_the_next_save_tick() {
    for selected in [false, true] {
        let (root, data) = (fixture(), fixture());
        let mut p = Project::open(&root).unwrap();
        p.enable_recovery(&data, false, None).unwrap();
        p.enable_queues(&data, false, now()).unwrap();
        queue(&mut p, "keep this text");
        p.save_queues(now()).unwrap();
        let item = p.chat().queued(0);
        p.load_follow_up(selected.then_some(&item)).unwrap();
        p.save_queues(now()).unwrap();
        assert!(!FILE.path(&data, &p.root).exists());
        drop(p);
        let mut p = Project::open(&root).unwrap();
        assert_eq!(p.enable_recovery(&data, true, None).unwrap(), 1);
        assert!(p.work.chats.iter().any(|c| c.note == "keep this text"));
    }
}

#[test]
fn recovery_handoff_seals_drafts_even_when_the_final_write_fails() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, None).unwrap();
    p.chat_mut().note = "last good copy".into();
    p.flush_recovery(false).unwrap();
    let path = DRAFT_FILE.path(&data, &p.root);
    let moved = path.with_extension("away");
    fs::rename(&path, &moved).unwrap();
    p.chat_mut().note = "last edit".into();
    p.finish_recovery();
    fs::rename(&moved, &path).unwrap();
    p.work = Default::default();
    let _ = p.flush_recovery(true);
    assert!(stored(&path).contains("last good copy"));
}

#[test]
fn recovery_handoff_keeps_the_queue_when_the_draft_cannot_be_written() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, None).unwrap();
    p.enable_queues(&data, false, now()).unwrap();
    queue(&mut p, "first");
    queue(&mut p, "second");
    p.save_queues(now()).unwrap();
    let item = p.chat().queued(1);
    let path = DRAFT_FILE.path(&data, &p.root);
    fs::create_dir(&path).unwrap();
    p.chat_mut().flow = crate::work::queue::Flow::Due;
    assert!(p.load_follow_up(Some(&item)).is_err());
    assert!(p.chat().note.is_empty());
    assert!(p.chat().queue_paused(), "the user tried to take it back");
    assert_eq!(texts(p.chat()), ["first", "second"]);
    p.save_queues(now()).unwrap();
    assert_eq!(copies(&FILE.path(&data, &p.root)), [["first", "second"]]);
    fs::remove_dir(&path).unwrap();
    p.load_follow_up(Some(&p.chat().queued(1))).unwrap();
    assert_eq!(p.chat().note, "second");
}

#[test]
fn move_draft_never_counts_the_moved_copy_as_a_saved_follow_up() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, None).unwrap();
    p.enable_queues(&data, false, now()).unwrap();
    queue(&mut p, "still queued");
    p.save_queues(now()).unwrap();
    for n in 0..MAX_COUNT {
        p.chat_mut().note = format!("occupied {n}");
        p.new_chat();
    }
    p.choose_chat(0);
    assert!(p.move_draft(MAX_COUNT));
    p.choose_chat(0);
    // Slot zero now holds the moved text. The queued prompt would be
    // outside the recovery budget even though its chat index is zero.
    assert!(p.load_follow_up(None).is_err());
    assert!(p.chat().note.is_empty());
    p.save_queues(now()).unwrap();
    assert_eq!(copies(&FILE.path(&data, &p.root)), [["still queued"]]);
    p.work.chats[1].note.clear();
    p.load_follow_up(None).unwrap();
    p.finish_recovery();
    let mut reopened = Project::open(&root).unwrap();
    assert_eq!(
        reopened.enable_recovery(&data, true, None).unwrap(),
        MAX_COUNT
    );
    let chats = &reopened.work.chats;
    for text in ["still queued", "occupied 0"] {
        assert_eq!(chats.iter().filter(|c| c.note == text).count(), 1);
    }
}

#[test]
fn recovery_handoff_does_not_delete_a_saved_item_when_drafts_are_full() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, None).unwrap();
    p.enable_queues(&data, false, now()).unwrap();
    for _ in 0..MAX_COUNT {
        p.chat_mut().note = "occupied".into();
        p.new_chat();
    }
    queue(&mut p, "queued at capacity");
    p.save_queues(now()).unwrap();
    assert!(p.load_follow_up(None).is_err());
    assert_eq!(texts(p.chat()), ["queued at capacity"]);
    p.work.chats[0].note.clear();
    p.load_follow_up(None).unwrap();
    assert_eq!(p.chat().note, "queued at capacity");
}

mod agents;
