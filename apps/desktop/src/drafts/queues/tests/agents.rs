//! Recovery across windows that know different sets of agents.
use super::*;
use crate::storage::Location;

const SECOND: Location = Location("desktop/queues", "agent-queues.json");

fn other() -> crate::agents::Other {
    crate::agents::Other {
        id: "claude".into(),
        name: "Claude Code".into(),
    }
}

fn project(root: &Path) -> Project {
    let mut p = Project::open(root).unwrap();
    p.chat_mut().agent.session = Some("chat".into());
    p
}

// The preceding window locks the directory but only knows queues.json.
// Exercise its save, restore, expiry and explicit removal here.
fn preceding(data: &Path, root: &Path, at: u64, keep: bool) {
    let mut file = Store::lock_at(data, root, FILE).unwrap();
    let row = json!({"chat":fingerprint(b"chat"),"items":[
        {"text":"same","queued":20},{"text":"earliest","queued":10}
    ]});
    let doc = json!({"version":1,"project":file.id(),"queues":[row]});
    assert!(file.document(MAX_DISK).unwrap().is_none());
    file.version = file.replace(&doc, MAX_DISK).unwrap();
    let read = file.document(MAX_DISK).unwrap().unwrap();
    assert_eq!(read, doc);
    if keep {
        return;
    }
    let expired = |v: &Value| at.saturating_sub(v["queued"].as_u64().unwrap()) >= TTL;
    if read["queues"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(expired)
    {
        file.remove(FILE.1).unwrap();
    } else {
        file.preflight_erase().unwrap();
        file.erase().unwrap();
    }
}

fn save_both(data: &Path, root: &Path) {
    let mut p = project(root);
    p.enable_queues(data, false, 30).unwrap();
    queue(&mut p, "same");
    p.chat_mut().agent.choice.agent = Some(other());
    queue(&mut p, "same");
    queue(&mut p, "last");
    for (item, time) in p.chat_mut().follow_ups.iter_mut().zip([20, 20, 30]) {
        item.queued = time;
    }
    p.save_queues(30).unwrap();
    assert!(!FILE.path(data, &p.root).exists());
    assert!(SECOND.path(data, &p.root).exists());
}

#[test]
fn an_older_window_leaves_another_agents_queue_untouched() {
    let (root, data) = (fixture(), fixture());
    save_both(&data, &root);
    let p = project(&root);
    let path = SECOND.path(&data, &p.root);
    let bytes = fs::read(&path).unwrap();
    for at in [30, TTL + 30] {
        preceding(&data, &p.root, at, false);
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn after_a_restart_both_files_restore_once_in_time_order_and_hold() {
    let (root, data) = (fixture(), fixture());
    save_both(&data, &root);
    let mut p = project(&root);
    preceding(&data, &p.root, 30, true);
    p.check_queues(&data, 30);
    assert!(p.queues_found);
    assert_eq!(p.enable_queues(&data, true, 30).unwrap(), (4, 0));
    let c = p.chat();
    assert!(matches!(c.flow, crate::work::queue::Flow::Held));
    assert_eq!(texts(c), ["earliest", "same", "same", "last"]);
    let doc: Value = serde_json::from_str(&stored(&SECOND.path(&data, &p.root))).unwrap();
    let items = doc["queues"][0]["items"].as_array().unwrap();
    assert!(items[0].get("agent").is_none());
    assert_eq!(
        items[1..3]
            .iter()
            .filter(|v| v["agent"] == "claude")
            .count(),
        1
    );
    assert_eq!(items[3]["agent"], "claude");
    assert!(!FILE.path(&data, &p.root).exists());
}

#[test]
fn a_mixed_queue_returns_to_the_previous_file_only_after_the_last_other_message() {
    let (root, data) = (fixture(), fixture());
    let mut p = project(&root);
    p.enable_queues(&data, false, now()).unwrap();
    queue(&mut p, "own");
    p.save_queues(now()).unwrap();
    let own = FILE.path(&data, &p.root);
    let away = SECOND.path(&data, &p.root);
    assert!(own.exists());
    p.chat_mut().agent.choice.agent = Some(other());
    queue(&mut p, "next");
    queue(&mut p, "last");
    p.save_queues(now()).unwrap();
    assert!(!own.exists() && away.exists());
    p.take_queued(p.selected, 1).unwrap();
    assert!(!own.exists() && away.exists());
    p.take_queued(p.selected, 1).unwrap();
    assert!(own.exists() && !away.exists());
    assert_eq!(copies(&own), [["own"]]);
    let doc: Value = serde_json::from_str(&stored(&own)).unwrap();
    assert_eq!(doc["version"], 1);
}

#[test]
fn a_failed_change_of_file_leaves_the_previous_copy_whole() {
    let (root, data) = (fixture(), fixture());
    let mut p = project(&root);
    p.enable_queues(&data, false, now()).unwrap();
    queue(&mut p, "own");
    p.save_queues(now()).unwrap();
    let own = FILE.path(&data, &p.root);
    let before = fs::read(&own).unwrap();
    p.chat_mut().agent.choice.agent = Some(other());
    queue(&mut p, "more");
    fs::create_dir(own.with_file_name("pending")).unwrap();
    assert!(p.save_queues(now()).is_err());
    assert_eq!(fs::read(&own).unwrap(), before);
}

#[test]
fn after_a_partial_save_the_last_sent_message_stays_gone() {
    let (root, data) = (fixture(), fixture());
    let mut p = project(&root);
    p.enable_queues(&data, false, now()).unwrap();
    queue(&mut p, "own");
    p.save_queues(now()).unwrap();
    p.chat_mut().agent.choice.agent = Some(other());
    queue(&mut p, "sent");
    crate::storage::queues::fail_cleanup(false);
    assert!(p.save_queues(now()).is_err());
    let own = FILE.path(&data, &p.root);
    let away = SECOND.path(&data, &p.root);
    assert_eq!(copies(&own), [["own"]]);
    assert_eq!(copies(&away), [["own", "sent"]]);
    // Taking this message leaves exactly what the last complete save had.
    p.take_queued(p.selected, 1).unwrap();
    drop(p);
    let mut reopened = project(&root);
    assert_eq!(reopened.enable_queues(&data, true, now()).unwrap(), (1, 0));
    assert_eq!(texts(reopened.chat()), ["own"]);
    assert!(!away.exists());
}

#[test]
fn an_unreadable_file_is_left_alone_when_the_other_is_recovered() {
    for (bad, count) in [(FILE, 3), (SECOND, 2)] {
        let (root, data) = (fixture(), fixture());
        save_both(&data, &root);
        let mut p = project(&root);
        preceding(&data, &p.root, 30, true);
        let path = bad.path(&data, &p.root);
        let broken = store(&path, "unreadable");
        p.check_queues(&data, 30);
        assert_eq!(p.enable_queues(&data, true, 30).unwrap(), (count, 0));
        assert!(p.chat().queue_paused());
        p.save_queues(30).unwrap();
        assert_eq!(fs::read(&path).unwrap(), broken);
    }
}

#[test]
fn deleting_a_chat_and_expiry_both_reach_the_other_file() {
    for delete in [true, false] {
        let (root, data) = (fixture(), fixture());
        save_both(&data, &root);
        let mut p = project(&root);
        if delete {
            let removed = p
                .drop_queue(&data, &fingerprint(b"chat"), 30)
                .unwrap()
                .unwrap();
            assert_eq!(removed.row.items.len(), 3);
        } else {
            p.check_queues(&data, TTL + 29);
            assert_eq!(copies(&SECOND.path(&data, &p.root)), [["last"]]);
            p.check_queues(&data, TTL + 30);
        }
        assert!(!SECOND.path(&data, &p.root).exists() && !FILE.path(&data, &p.root).exists());
    }
}

fn put_rows(data: &Path, root: &Path, file: Location, rows: Vec<Value>) {
    let file = Store::lock_at(data, root, file).unwrap();
    let doc = json!({"version":1,"project":file.id(),"queues":rows});
    file.replace(&doc, MAX_DISK).unwrap();
}

#[test]
fn surplus_from_both_files_stays_held_in_a_separate_chat() {
    let (root, data) = (fixture(), fixture());
    let mut p = project(&root);
    let at = now();
    for (file, start) in [(FILE, 0), (SECOND, 5)] {
        let items: Vec<_> = (start..start + 5)
            .map(|i| {
                let mut item = json!({"text":i.to_string(),"queued":at-10+i});
                if i >= 5 {
                    item["agent"] = json!("claude");
                }
                item
            })
            .collect();
        put_rows(
            &data,
            &p.root,
            file,
            vec![json!({"chat":fingerprint(b"chat"),"items":items})],
        );
    }
    p.check_queues(&data, at);
    assert_eq!(p.enable_queues(&data, true, at).unwrap(), (10, 0));
    assert_eq!(texts(p.chat()), ["0", "1", "2", "3", "4", "5", "6", "7"]);
    let extra = p.work.chats.last().unwrap();
    assert_eq!(texts(extra), ["8", "9"]);
    assert!(
        extra
            .follow_ups
            .iter()
            .all(|i| i.agent.as_deref() == Some("claude"))
    );
    assert!(p.chat().queue_paused() && extra.queue_paused());
    p.take_queued(p.selected, 0).unwrap();
    assert_eq!(p.close_queues(at).unwrap(), 0);
    drop(p);
    let mut p = project(&root);
    assert_eq!(p.enable_queues(&data, true, at).unwrap(), (9, 0));
    assert_eq!(texts(p.work.chats.last().unwrap()), ["8", "9"]);
}

#[test]
fn the_whole_unopened_queue_belongs_to_the_chat_until_recovery() {
    let key = fingerprint(b"chat");
    for count in [5, 8] {
        for undo in [false, true] {
            let (root, data) = (fixture(), fixture());
            let mut p = project(&root);
            let at = now();
            for (file, start) in [(FILE, 0), (SECOND, count)] {
                let items: Vec<_> = (start..start + count)
                    .map(|i| {
                        let mut item = json!({"text":i.to_string(),"queued":at-20+i as u64});
                        if i >= count {
                            item["agent"] = json!("claude");
                        }
                        item
                    })
                    .collect();
                // Pruning forces open to write both files.
                put_rows(
                    &data,
                    &p.root,
                    file,
                    vec![
                        json!({"chat":key,"items":items}),
                        json!({"chat":null,"items":[{"text":"old","queued":at-TTL}]}),
                    ],
                );
            }
            p.check_queues(&data, at);
            assert_eq!(p.unrecovered(&data, &key, at).unwrap(), count * 2);
            let folder = p.root.clone();
            let check_files = || {
                for file in [FILE, SECOND] {
                    let mut store = Store::lock_at(&data, &folder, file).unwrap();
                    let doc = store.document(MAX_DISK).unwrap().unwrap();
                    // The older reader requires one short row per key.
                    let rows = doc["queues"].as_array().unwrap();
                    assert_eq!(rows.len(), 1);
                    assert_eq!(rows[0]["chat"], key);
                    let items = rows[0]["items"].as_array().unwrap();
                    assert_eq!(items.len(), count);
                    assert!(items.len() <= MAX_FOLLOW_UPS);
                    assert!(
                        items
                            .iter()
                            .all(|i| i.get("agent").is_some() == (file.1 == SECOND.1))
                    );
                }
            };
            check_files();
            let n = p.selected;
            let taken = p.take_chat(&data, n, at).unwrap();
            assert!(!available(&data, &folder));
            if undo {
                p.put_back(&data, n, taken, at).unwrap();
                check_files();
                assert_eq!(p.unrecovered(&data, &key, at).unwrap(), count * 2);
                assert_eq!(p.enable_queues(&data, true, at).unwrap(), (count * 2, 0));
                assert!(p.work.chats.iter().all(Chat::queue_paused));
                let recovered: Vec<_> = p.work.chats.iter().flat_map(texts).collect();
                let all: Vec<_> = (0..count * 2).map(|i| i.to_string()).collect();
                assert_eq!(recovered, all);
            }
        }
    }
}

#[test]
fn two_full_files_keep_their_copies_until_they_fit_together() {
    for (count, text) in [
        (MAX_COUNT, "small".to_owned()),
        (MAX_BYTES / 65536, "n ".repeat(32768)),
    ] {
        let (root, data) = (fixture(), fixture());
        let mut p = project(&root);
        let at = now();
        let first = json!({"text":text,"queued":at});
        let rows = (0..count / MAX_FOLLOW_UPS)
            .map(|_| json!({"chat":null,"items":vec![&first;MAX_FOLLOW_UPS]}))
            .collect();
        put_rows(&data, &p.root, FILE, rows);
        let last = json!({"text":"other","queued":at,"agent":"claude"});
        put_rows(
            &data,
            &p.root,
            SECOND,
            vec![json!({"chat":fingerprint(b"chat"),"items":[last,last]})],
        );
        assert_eq!(p.enable_queues(&data, true, at).unwrap(), (count + 2, 0));
        assert!(p.work.chats.iter().all(Chat::queue_paused));
        queue(&mut p, "more");
        assert_eq!(p.save_queues(at).unwrap(), 1);
        p.take_queued(p.selected, 0).unwrap();
        drop(p);
        let mut p = project(&root);
        assert_eq!(p.enable_queues(&data, true, at).unwrap(), (count + 1, 0));
        assert_eq!(texts(p.chat()), ["other"]);
        p.take_queued(p.selected, 0).unwrap();
        drop(p);
        let mut p = project(&root);
        assert_eq!(p.enable_queues(&data, true, at).unwrap(), (count, 0));
        assert!(!SECOND.path(&data, &p.root).exists());
    }
}

#[test]
fn a_crash_while_moving_an_unsaved_queue_recovers_it_once() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    let at = now();
    p.enable_queues(&data, false, at).unwrap();
    queue(&mut p, "yes");
    queue(&mut p, "yes");
    p.save_queues(at).unwrap();
    let path = FILE.path(&data, &p.root);
    let before: Value = serde_json::from_str(&stored(&path)).unwrap();
    p.chat_mut().agent.choice.agent = Some(other());
    queue(&mut p, "yes");
    p.save_queues(at).unwrap();
    drop(p);
    let mut p = Project::open(&root).unwrap();
    // The new file landed, but the previous one had not yet been removed.
    put_rows(
        &data,
        &p.root,
        FILE,
        before["queues"].as_array().unwrap().clone(),
    );
    assert_eq!(p.enable_queues(&data, true, at).unwrap(), (3, 0));
    assert_eq!(p.work.chats.len(), 2);
    let recovered = p.work.chats.last().unwrap();
    assert!(recovered.queue_paused());
    assert_eq!(texts(recovered), ["yes", "yes", "yes"]);
    assert_eq!(
        recovered.follow_ups.back().unwrap().agent.as_deref(),
        Some("claude")
    );
    assert!(!path.exists());
}

#[test]
fn only_a_whole_unsaved_queue_in_the_other_file_counts_as_a_copy() {
    let yes = json!({"text":"yes","queued":10});
    let later = json!({"text":"yes","queued":11});
    let other = json!({"text":"yes","queued":10,"agent":"claude"});
    let row = |items: Vec<&Value>| json!({"chat":null,"items":items});
    for (old, new, total) in [
        (vec![row(vec![&yes])], vec![row(vec![&later, &other])], 3),
        (
            vec![row(vec![&yes, &yes])],
            vec![row(vec![&yes, &other])],
            4,
        ),
        (vec![row(vec![&yes])], vec![row(vec![&other])], 2),
        (vec![], vec![row(vec![&yes]), row(vec![&yes, &other])], 3),
        (
            vec![row(vec![&yes]), row(vec![&yes])],
            vec![row(vec![&yes, &other])],
            3,
        ),
    ] {
        let (root, data) = (fixture(), fixture());
        let mut p = Project::open(&root).unwrap();
        if !old.is_empty() {
            put_rows(&data, &p.root, FILE, old);
        }
        put_rows(&data, &p.root, SECOND, new);
        assert_eq!(p.enable_queues(&data, true, 11).unwrap(), (total, 0));
        assert_eq!(p.work.chats.len(), 3);
        assert!(p.work.chats[1..].iter().all(Chat::queue_paused));
    }
}

#[test]
fn an_unreadable_agent_file_still_allows_axio_to_save_its_own_messages() {
    for existing in [true, false] {
        let (root, data) = (fixture(), fixture());
        let mut p = project(&root);
        let at = now();
        put_rows(&data, &p.root, SECOND, vec![]);
        let bad = SECOND.path(&data, &p.root);
        let bytes = store(&bad, "unreadable");
        if existing {
            let item = json!({"text":"earlier","queued":at});
            put_rows(
                &data,
                &p.root,
                FILE,
                vec![json!({"chat":fingerprint(b"chat"),"items":[item]})],
            );
        }
        p.check_queues(&data, at);
        assert_eq!(
            p.enable_queues(&data, true, at).unwrap(),
            (usize::from(existing), 0)
        );
        p.chat_mut().agent.choice.agent = Some(other());
        queue(&mut p, "only here");
        p.chat_mut().agent.choice.agent = None;
        queue(&mut p, "mine");
        assert_eq!(p.save_queues(at).unwrap(), 1);
        assert_eq!(p.queue_recovery(), "Some not saved");
        assert!(p.loses_follow_ups());
        if existing {
            assert!(p.next_is_copied(p.selected));
            p.take_queued(p.selected, 0).unwrap();
        }
        assert!(!p.next_is_copied(p.selected));
        assert_eq!(texts(p.chat()), ["only here", "mine"]);
        let path = FILE.path(&data, &p.root);
        assert_eq!(copies(&path), [["mine"]]);
        assert!(!stored(&path).contains("claude"));
        drop(p);
        let mut p = project(&root);
        assert_eq!(p.enable_queues(&data, true, now()).unwrap(), (1, 0));
        assert_eq!(texts(p.chat()), ["mine"]);
        assert!(p.chat().queue_paused());
        assert_eq!(fs::read(&bad).unwrap(), bytes);
    }
}

#[test]
fn an_unreadable_file_still_counts_as_a_copy_after_deletion() {
    let (root, data) = (fixture(), fixture());
    let mut p = project(&root);
    preceding(&data, &p.root, 30, true);
    let path = SECOND.path(&data, &p.root);
    let original = store(&path, "unreadable");
    p.check_queues(&data, 30);
    let key = fingerprint(b"chat");
    let removed = p.drop_queue(&data, &key, 30).unwrap().unwrap();
    assert_eq!(p.queue_recovery(), "Copies found");
    assert!(p.drop_queue(&data, &key, 30).unwrap().is_none());
    assert_eq!(p.queue_recovery(), "Copies found");
    p.return_queue(&data, removed, 30 + TTL).unwrap();
    assert_eq!(p.queue_recovery(), "Copies found");
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn a_partial_deletion_restores_both_files_before_returning() {
    for blocked in [true, false] {
        let (root, data) = (fixture(), fixture());
        let mut p = project(&root);
        let at = now();
        let key = fingerprint(b"chat");
        let own = json!({"text":"one","queued":at-1});
        let away = json!({"text":"two","queued":at,"agent":"claude"});
        put_rows(
            &data,
            &p.root,
            FILE,
            vec![json!({"chat":key,"items":vec![own; MAX_FOLLOW_UPS]})],
        );
        put_rows(
            &data,
            &p.root,
            SECOND,
            vec![json!({"chat":key,"items":[away]})],
        );
        p.check_queues(&data, at);
        crate::storage::queues::fail_cleanup(blocked);
        assert!(p.take_chat(&data, p.selected, at).is_err());
        assert_eq!(p.chat().agent.session.as_deref(), Some("chat"));
        assert!(p.queues.is_none() && p.chat().follow_ups.is_empty());
        if blocked {
            let notice = p.deletion_problem();
            assert!(
                notice.contains("follow-ups") && !notice.contains("Nothing was deleted"),
                "{notice}"
            );
            assert!(p.loses_follow_ups() && p.unkept());
            assert!(p.save_queues(at).is_err());
            fs::remove_dir(FILE.path(&data, &p.root).with_file_name("pending")).unwrap();
            p.save_queues(at).unwrap();
        }
        assert!(!p.loses_follow_ups());
        assert_eq!(p.unrecovered(&data, &key, at).unwrap(), MAX_FOLLOW_UPS + 1);
        drop(p);
        let mut p = project(&root);
        assert_eq!(
            p.enable_queues(&data, true, at).unwrap(),
            (MAX_FOLLOW_UPS + 1, 0)
        );
        assert_eq!(texts(p.chat()), vec!["one"; MAX_FOLLOW_UPS]);
        assert_eq!(texts(&p.work.chats[1]), ["two"]);
        assert_eq!(
            p.work.chats[1].follow_ups[0].agent.as_deref(),
            Some("claude")
        );
        assert!(p.work.chats.iter().all(Chat::queue_paused));
    }
}

#[test]
fn if_deletion_fails_both_full_queues_get_their_copies_back() {
    for active in [false, true] {
        let (root, data) = (fixture(), fixture());
        let mut p = project(&root);
        let at = now();
        let old = json!({"text":"keep me","queued":at});
        put_rows(
            &data,
            &p.root,
            FILE,
            vec![json!({"chat":fingerprint(b"chat"),"items":[old]})],
        );
        let away = json!({"text":"another","queued":at,"agent":"claude"});
        let rows = (0..MAX_COUNT / MAX_FOLLOW_UPS)
            .map(|_| json!({"chat":null,"items":vec![&away;MAX_FOLLOW_UPS]}))
            .collect();
        put_rows(&data, &p.root, SECOND, rows);
        if active {
            assert_eq!(
                p.enable_queues(&data, true, at).unwrap(),
                (MAX_COUNT + 1, 0)
            );
        }
        let n = p.selected;
        let gone = p.take_chat(&data, n, at).unwrap();
        p.put_back(&data, n, gone, at).unwrap();
        drop(p);
        let mut p = project(&root);
        assert_eq!(
            p.enable_queues(&data, true, at).unwrap(),
            (MAX_COUNT + 1, 0)
        );
        assert_eq!(texts(p.chat()), ["keep me"]);
        assert!(p.chat().queue_paused());
    }
}
