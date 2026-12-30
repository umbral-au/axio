//! In which order Axio takes, keeps and gives back what was not sent yet. Each
//! order is one that somebody's text depends on.
use super::*;
use crate::project::fixture;
use std::path::PathBuf;

fn failed_to_send(p: &mut Project, prompt: &str) {
    let history = &mut p.chat_mut().agent.history;
    history.push(Default::default());
    let answer = history.last_mut().unwrap();
    answer.prompt = prompt.into();
    answer.status = "Could not start";
}

fn store(p: &Project) -> std::sync::MutexGuard<'_, Store> {
    p.drafts.as_ref().unwrap().store.lock().unwrap()
}

fn keys(batch: &Batch) -> Vec<&str> {
    batch.edits.keys().map(String::as_str).collect()
}

/// Nobody can write in this folder until the returned file is gone.
fn block(p: &Project) -> PathBuf {
    let staging = store(p).path.with_file_name("pending");
    fs::write(&staging, "").unwrap();
    staging
}

#[test]
fn at_the_limit_a_chat_with_all_it_has_comes_before_the_next_and_files_come_last() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    for name in ["b", "a", "c"] {
        fs::write(root.join(name), "disk").unwrap();
        p.select(name).unwrap();
        p.edit(format!("edit of {name}"));
    }
    p.chat_mut().note = "note 0".into();
    failed_to_send(&mut p, "prompt 0");
    for n in 1..MAX_COUNT / 2 {
        p.new_chat();
        p.chat_mut().note = format!("note {n}");
        if n != 1 {
            failed_to_send(&mut p, &format!("prompt {n}"));
        }
    }
    // One place is left, and the first file by name has it.
    let batch = Batch::collect(&p);
    assert_eq!(batch.edits.len(), MAX_COUNT);
    assert_eq!(batch.edits["f:a"].text, "edit of a");
    assert_eq!(batch.excluded.count(), 2);
    // Two more chats take it, and the later one gets nothing.
    for n in ["next", "last"] {
        p.new_chat();
        p.chat_mut().note = format!("note {n}");
        failed_to_send(&mut p, &format!("prompt {n}"));
    }
    let batch = Batch::collect(&p);
    let kept = |text: &str| batch.edits.values().any(|draft| draft.text == text);
    let last = MAX_COUNT / 2 - 1;
    for text in [&format!("note {last}"), &format!("prompt {last}")] {
        assert!(kept(text), "{text}");
    }
    assert!(kept("note next") && !kept("prompt next"));
    assert!(!kept("note last") && !kept("prompt last"));
    assert!(!batch.edits.keys().any(|key| key.starts_with("f:")));
}

#[test]
fn a_text_that_may_be_a_secret_still_uses_its_place() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.chat_mut().note = "password=synthetic".into();
    for n in 1..=MAX_COUNT {
        p.new_chat();
        p.chat_mut().note = format!("note {n}");
    }
    let mut store = Store::open(&data, &p.root, 10).unwrap();
    assert_eq!(store.save(&p, 10).unwrap(), 2);
    assert_eq!(store.entries.len(), MAX_COUNT - 1);
    assert!(!store.entries.contains_key("p:0"));
    assert!(!store.entries.contains_key(&format!("p:{MAX_COUNT}")));
}

#[test]
fn a_moved_draft_keeps_its_number_and_an_unsent_prompt_the_one_of_its_chat() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    p.chat_mut().note = "moved".into();
    p.new_chat();
    p.new_chat();
    failed_to_send(&mut p, "never sent");
    p.choose_chat(0);
    assert!(p.move_draft(1));
    let batch = Batch::collect(&p);
    let prompt = format!("p:{}", usize::MAX - 2);
    assert_eq!(keys(&batch), ["p:0", &prompt]);
    assert_eq!(batch.edits["p:0"].text, "moved");
    assert_eq!(batch.edits[&prompt].text, "never sent");
    // The same words in the draft and in the turn are one copy.
    p.choose_chat(2);
    p.chat_mut().note = "never sent".into();
    assert_eq!(keys(&Batch::collect(&p)), ["p:0", "p:2"]);
}

#[test]
fn a_copy_never_says_what_a_chat_may_do() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, None).unwrap();
    let chat = p.chat_mut();
    chat.note = "count the boats".into();
    chat.agent.session = Some("harbour-session".into());
    chat.agent.access = Some(crate::agent::Mode::Alone);
    chat.agent.consent = Some("harbour-provider".into());
    p.finish_recovery();
    let path = DRAFT_FILE.path(&data, &p.root);
    let doc: Value = serde_json::from_str(&tests::stored(&path)).unwrap();
    let names = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    let sorted = |mut names: Vec<String>| {
        names.sort_unstable();
        names
    };
    assert_eq!(sorted(names(&doc)), ["edits", "project", "version"]);
    assert_eq!(
        sorted(names(&doc["edits"]["p:0"])),
        ["base", "changed", "text"]
    );
    let mut again = Project::open(&root).unwrap();
    again.enable_recovery(&data, true, None).unwrap();
    let chat = again.chat();
    assert_eq!(chat.note, "count the boats");
    assert!(chat.agent.access.is_none() && chat.agent.consent.is_none());
    assert!(chat.agent.session.is_none() && !again.work.busy());
}

#[test]
fn a_save_that_failed_still_outdates_what_was_taken_before_it() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, None).unwrap();
    p.chat_mut().note = "old".into();
    let old = Batch::collect(&p);
    p.chat_mut().note = "new".into();
    let staging = block(&p);
    assert!(p.flush_recovery(false).is_err());
    fs::remove_file(staging).unwrap();
    {
        let mut store = store(&p);
        assert!(!store.accepts(&old));
        assert!(store.update(old, now()).is_err());
        assert!(store.entries.is_empty() && !store.path.exists());
    }
    p.flush_recovery(false).unwrap();
    assert_eq!(store(&p).entries["p:0"].0.text, "new");
}

#[test]
fn choosing_another_chat_makes_no_draft_younger() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.keep = Some(Keep::Drafts);
    p.chat_mut().note = "first".into();
    p.new_chat();
    p.chat_mut().note = "second".into();
    let mut store = Store::open(&data, &p.root, 10).unwrap();
    store.save(&p, 10).unwrap();
    assert_eq!(store.entries["p:1"].0.shown.as_deref(), Some(""));
    p.choose_chat(0);
    store.save(&p, 20).unwrap();
    assert_eq!(store.entries["p:0"].0.shown.as_deref(), Some(""));
    assert!(store.entries["p:1"].0.shown.is_none());
    let times: Vec<_> = store.entries.values().map(|(_, time)| *time).collect();
    assert_eq!(times, [10, 10]);
    drop(store);
    let store = Store::open(&data, &p.root, 21).unwrap();
    assert_eq!(store.entries["p:0"].0.shown.as_deref(), Some(""));
}

#[test]
fn the_layout_stays_as_it_was_if_the_change_cannot_be_saved() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, None).unwrap();
    p.chat_mut().note = "kept".into();
    p.flush_recovery(false).unwrap();
    let staging = block(&p);
    assert!(p.set_layout(Some(Panes::default())).is_err());
    assert!(p.panes.is_none() && !store(&p).layout_enabled);
    fs::remove_file(staging).unwrap();
    p.set_layout(Some(Panes::default())).unwrap();
    let staging = block(&p);
    assert!(p.set_layout(None).is_err());
    assert!(p.panes.is_some() && store(&p).layout_enabled);
    fs::remove_file(staging).unwrap();
    // The next save goes on with the choice that held.
    assert!(store(&p).accepts(&Batch::collect(&p)));
}

#[test]
fn recovery_looks_at_every_file_before_it_changes_one() {
    let (root, data) = (fixture(), fixture());
    for name in ["a", "z"] {
        fs::write(root.join(name), "disk").unwrap();
    }
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, None).unwrap();
    for name in ["a", "z"] {
        p.select(name).unwrap();
        p.edit(format!("copy of {name}"));
    }
    p.chat_mut().note = "a prompt".into();
    p.finish_recovery();
    let path = DRAFT_FILE.path(&data, &p.root);
    let before = fs::read(&path).unwrap();
    drop(p);

    let mut p = Project::open(&root).unwrap();
    p.select("z").unwrap();
    p.edit("newer".into());
    assert!(p.enable_recovery(&data, true, None).is_err());
    assert!(p.drafts.is_none());
    assert_eq!(p.tabs, ["z"]);
    assert!(!p.buffers.contains_key("a"));
    assert_eq!(p.buffers["z"].text, "newer");
    assert!(p.work.chats.len() == 1 && p.chat().note.is_empty());
    assert_eq!(fs::read(&path).unwrap(), before);
    p.edit("disk".into());
    assert_eq!(p.enable_recovery(&data, true, None).unwrap(), 3);
    assert_eq!(p.buffers["a"].text, "copy of a");
    assert_eq!(p.buffers["z"].text, "copy of z");
    assert_eq!(p.chat().note, "a prompt");
}

#[test]
fn recovered_prompts_open_by_number_and_keep_their_age() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    let mut store = Store::open(&data, &p.root, 10).unwrap();
    let pending = format!("p:{}", usize::MAX - 1);
    for (key, text, time) in [
        ("p:10", "ten", 3),
        (&pending, "never sent", 4),
        ("p:2", "two", 5),
    ] {
        let draft = Draft {
            text: text.into(),
            base: None,
            shown: None,
        };
        store.entries.insert(key.into(), (draft, time));
    }
    store.version = store.write(&store.entries, None).unwrap();
    drop(store);
    let mut store = Store::open(&data, &p.root, 11).unwrap();
    let before = fs::read(&store.path).unwrap();
    assert_eq!(store.restore(&mut p).unwrap(), 3);
    let notes: Vec<_> = p.work.chats.iter().map(|c| c.note.as_str()).collect();
    assert_eq!(notes, ["", "two", "ten", "never sent"]);
    let entry = |key: &str| (&*store.entries[key].0.text, store.entries[key].1);
    assert_eq!(
        [entry("p:1"), entry("p:2"), entry("p:3")],
        [("two", 5), ("ten", 3), ("never sent", 4)]
    );
    // The file has the old numbers until something else has to be saved.
    store.save(&p, 12).unwrap();
    assert_eq!(fs::read(&store.path).unwrap(), before);
    p.chat_mut().note.push('!');
    store.save(&p, 13).unwrap();
    drop(store);
    let store = Store::open(&data, &p.root, 14).unwrap();
    let kept: Vec<_> = store.entries.iter().map(|(k, (_, t))| (&**k, *t)).collect();
    assert_eq!(kept, [("p:1", 5), ("p:2", 3), ("p:3", 13)]);
}

#[test]
fn copies_of_another_folder_are_never_taken_over() {
    let (root, other, data) = (fixture(), fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.chat_mut().note = "of the first folder".into();
    let mut store = Store::open(&data, &p.root, 10).unwrap();
    store.save(&p, 10).unwrap();
    let mut wrong = Project::open(&other).unwrap();
    assert!(store.restore(&mut wrong).is_err());
    assert!(wrong.work.chats.len() == 1 && wrong.chat().note.is_empty());
    assert_eq!(store.entries.len(), 1);
}

#[test]
fn a_group_that_cannot_save_one_queue_stays_open_and_goes_on_saving() {
    let (data, roots) = (fixture(), [fixture(), fixture()]);
    let queue = |p: &mut Project, text: &str| {
        p.chat_mut().note = text.into();
        p.chat_mut().queue().unwrap();
    };
    let mut projects: Vec<_> = roots.iter().map(|r| Project::open(r).unwrap()).collect();
    for p in &mut projects {
        p.enable_recovery(&data, false, None).unwrap();
        p.enable_queues(&data, false, now()).unwrap();
        queue(p, "low tide at noon");
        p.chat_mut().note = "a draft".into();
    }
    let file = Location("desktop/queues", "queues.json");
    let staging = file.path(&data, &projects[1].root);
    let staging = staging.with_file_name("pending");
    fs::write(&staging, "").unwrap();
    assert_eq!(controls::close_together(&mut projects, &[0, 1]), Err(1));
    for p in &projects {
        assert!(!p.root.as_os_str().is_empty() && p.chat().follow_ups.len() == 1);
        // Queues go first, so no draft was written for the last time.
        assert!(!store(p).closed && !store(p).path.exists());
    }
    fs::remove_file(staging).unwrap();
    queue(&mut projects[0], "and at midnight");
    assert_eq!(projects[0].save_queues(now()).unwrap(), 0);
    assert_eq!(controls::close_together(&mut projects, &[0, 1]), Ok(()));
    drop(projects);
    let mut p = Project::open(&roots[0]).unwrap();
    assert_eq!(p.enable_queues(&data, true, now()).unwrap(), (2, 0));
}

#[test]
fn removing_a_project_goes_from_its_shortcut_to_its_names_and_stops_at_a_fault() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, None).unwrap();
    p.enable_queues(&data, false, now()).unwrap();
    p.chat_mut().note = "queued".into();
    p.chat_mut().queue().unwrap();
    p.save_queues(now()).unwrap();
    p.chat_mut().agent.session = Some("harbour-session".into());
    p.chat_mut().custom_title = "Harbour".into();
    p.remember_chat(&data, 0, now()).unwrap();
    p.chat_mut().note = "a draft".into();
    p.flush_recovery(false).unwrap();
    recent::remember(&data, &p.root, None, now()).unwrap();
    let queues = Location("desktop/queues", "queues.json").path(&data, &p.root);
    let (drafts, chats) = (
        DRAFT_FILE.path(&data, &p.root),
        CHAT_FILE.path(&data, &p.root),
    );
    // A folder in the place of the file can't be taken away as one.
    fs::remove_file(&drafts).unwrap();
    fs::create_dir(&drafts).unwrap();
    assert!(p.remove(&data).is_err());
    assert!(recent::load(&data, now()).unwrap().is_empty());
    assert!(queues.is_file() && chats.is_file());
    assert_eq!(p.chat().note, "a draft");
    assert!(p.queues.is_some() && p.organization.is_some());
    fs::remove_dir(&drafts).unwrap();
    p.remove(&data).unwrap();
    assert!(!queues.exists() && !chats.exists());
    assert!(p.root.as_os_str().is_empty());
}

#[test]
fn the_last_save_of_a_queue_closes_it_even_if_it_fails() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, now()).unwrap();
    p.chat_mut().note = "kept".into();
    p.chat_mut().queue().unwrap();
    p.save_queues(now()).unwrap();
    let path = Location("desktop/queues", "queues.json").path(&data, &p.root);
    let staging = path.with_file_name("pending");
    fs::write(&staging, "").unwrap();
    p.chat_mut().note = "too late".into();
    p.chat_mut().queue().unwrap();
    assert!(p.close_queues(now()).is_err());
    fs::remove_file(staging).unwrap();
    p.work = Default::default();
    assert!(p.save_queues(now()).is_err());
    let kept = tests::stored(&path);
    assert!(kept.contains("kept") && !kept.contains("too late"));
}
