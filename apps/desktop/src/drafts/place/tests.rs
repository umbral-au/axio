use super::*;
use crate::agent::Answer;
use crate::drafts::tests::{choice, earlier_choices};
use crate::project::fixture;
use crate::storage::place::CAP;

fn row(path: &Path, time: u64) -> Row {
    Row {
        path: path.canonicalize().unwrap(),
        chat: Some("a".repeat(64)),
        chats: Vec::new(),
        keep: Keep::Layout,
        shown: true,
        time,
    }
}

fn left(id: &str, time: u64) -> Left {
    Left {
        key: fingerprint(id.as_bytes()),
        state: Some("Done"),
        unread: false,
        time,
    }
}

#[test]
fn the_list_exists_only_after_a_choice_and_belongs_to_one_window() {
    let (base, root) = (fixture(), fixture());
    assert!(Place::load(&base, 10).unwrap().is_none());
    assert!(!base.join("desktop").exists());
    let mut place = Place::create(&base).unwrap();
    place.save(vec![row(&root, 10)], false).unwrap();
    #[cfg(unix)]
    assert_eq!(place.store.path.metadata().unwrap().mode() & 0o777, 0o600);
    assert!(Place::load(&base, 11).is_err() && Place::create(&base).is_err());
    // The shortcuts beside it stay usable in every window.
    assert!(recent::load(&base, 11).unwrap().is_empty());
    drop(place);
    let place = Place::load(&base, 11).unwrap().unwrap();
    assert_eq!(place.rows, [row(&root, 10)]);
    drop(place);
    assert!(
        Place::create(&base).is_err(),
        "replaced another window's list"
    );
}

#[test]
fn the_choice_outlives_its_projects_and_a_day_of_use_renews_them() {
    let (base, root) = (fixture(), fixture());
    let mut place = Place::create(&base).unwrap();
    place.save(vec![row(&root, 10)], false).unwrap();
    let written = fs::read(&place.store.path).unwrap();
    place.save(vec![row(&root, 9 + DAY)], false).unwrap();
    assert_eq!(fs::read(&place.store.path).unwrap(), written);
    place.save(vec![row(&root, 10 + DAY)], false).unwrap();
    drop(place);
    let load = |now| Place::load(&base, now).unwrap().unwrap();
    assert_eq!(load(9 + DAY + TTL).rows.len(), 1);
    assert!(load(10 + DAY + TTL).rows.is_empty());
}

#[test]
fn a_clock_that_moves_back_never_drops_the_list() {
    let (base, root) = (fixture(), fixture());
    let mut place = Place::create(&base).unwrap();
    place.save(vec![row(&root, 9 * TTL)], false).unwrap();
    drop(place);
    let mut place = Place::load(&base, 10).unwrap().unwrap();
    assert_eq!(place.rows, [row(&root, 10)], "a later time counts as now");
    // The launch writes that before it opens anything, so the project can
    // still expire.
    place.save(vec![row(&root, 11)], true).unwrap();
    drop(place);
    assert_eq!(Place::load(&base, 12).unwrap().unwrap().rows.len(), 1);
    let place = Place::load(&base, 10 + TTL).unwrap().unwrap();
    assert!(place.rows.is_empty());
}

#[test]
fn a_launch_that_stops_while_opening_is_noticed_once() {
    let (base, root) = (fixture(), fixture());
    let mut place = Place::create(&base).unwrap();
    place.save(vec![row(&root, 10)], true).unwrap();
    drop(place);
    let mut place = Place::load(&base, 11).unwrap().unwrap();
    assert!(place.opening && place.rows.len() == 1);
    place.save(place.rows.clone(), false).unwrap();
    drop(place);
    assert!(!Place::load(&base, 12).unwrap().unwrap().opening);
}

#[test]
fn altered_lists_are_refused_whole() {
    let (base, root) = (fixture(), fixture());
    let good = row(&root, 10).json();
    for (name, bad) in [
        ("path", json!("relative")),
        ("path", json!("/tide/../reef")),
        ("chat", json!("short")),
        ("keep", json!("everything")),
        ("shown", json!(1)),
        ("time", Value::Null),
        ("chats", json!("tide")),
        ("chats", json!(["tide"])),
        ("chats", json!(vec![left("tide", 10).json(); CHATS + 1])),
    ] {
        let mut changed = good.clone();
        changed[name] = bad;
        assert!(Row::read(&changed).is_err(), "accepted {name}");
    }
    let chat = left("tide", 10).json();
    for (name, bad) in [
        ("key", json!("tide")),
        ("unread", Value::Null),
        ("time", json!("10")),
    ] {
        let mut changed = good.clone();
        changed["chats"] = json!([chat]);
        assert!(Row::read(&changed).is_ok());
        changed["chats"][0][name] = bad;
        assert!(Row::read(&changed).is_err(), "accepted a chat's {name}");
    }
    let mut place = Place::create(&base).unwrap();
    place
        .save(vec![row(&root, 10), row(&root, 10)], false)
        .unwrap();
    drop(place);
    assert!(
        Place::load(&base, 11).is_err(),
        "accepted a repeated folder"
    );
}

#[test]
fn rows_keep_order_scope_and_folders_that_did_not_open() {
    let (first, gone, last) = (fixture(), fixture(), fixture());
    let mut projects = [
        Project::default(),
        Project::open(&first).unwrap(),
        Project::default(),
        Project::default(),
        Project::open(&last).unwrap(),
    ];
    projects[1].keep = Some(Keep::Nothing);
    projects[2].absent = Some(row(&gone, 5));
    projects[4].keep = Some(Keep::Layout);
    projects[4].chat_mut().agent.session = Some("tide".into());
    let found = rows(&projects, 4, 20);
    let paths: Vec<_> = found.iter().map(|r| r.path.clone()).collect();
    assert_eq!(
        paths,
        [&first, &gone, &last].map(|p| p.canonicalize().unwrap())
    );
    assert_eq!(found[0].keep, Keep::Nothing);
    assert_eq!(found[1].time, 5, "a missing folder never expired");
    assert_eq!(found[2].chat, Some(fingerprint(b"tide")));
    assert_eq!(
        found.iter().map(|r| r.shown).collect::<Vec<_>>(),
        [false, false, true]
    );
    // The missing one stays the one to show while the start screen is open.
    assert!(rows(&projects, 0, 20)[1].shown);
}

#[test]
fn a_worktree_past_the_limit_is_known_before_it_is_made() {
    let project = |n: usize| Project {
        open: crate::project::OpenProject {
            root: format!("/work/{n}").into(),
            ..Default::default()
        },
        keep: Some(Keep::Layout),
        ..Default::default()
    };
    let mut projects = vec![Project::default()];
    projects.extend((1..LIMIT).map(project));
    assert!(!full(&projects));
    projects.push(project(LIMIT));
    assert!(full(&projects));
    // The one that comes last is the one the next window leaves out.
    projects.push(project(LIMIT + 1));
    let kept = rows(&projects, LIMIT + 1, 10);
    assert_eq!(kept.len(), LIMIT);
    assert!(!kept.iter().any(|row| row.shown));
    projects[1] = Project::default();
    assert!(rows(&projects, LIMIT + 1, 10).last().unwrap().shown);
}

#[test]
fn the_shown_draft_names_its_chat_only_after_the_choice() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&base, false, None).unwrap();
    for (note, session) in [("first", None), ("second", Some("tide")), ("third", None)] {
        p.new_chat();
        p.chat_mut().note = note.into();
        p.chat_mut().agent.session = session.map(str::to_owned);
    }
    p.choose_chat(2);
    p.flush_recovery(false).unwrap();
    let path = p
        .drafts
        .as_ref()
        .unwrap()
        .store
        .lock()
        .unwrap()
        .path
        .clone();
    #[cfg(unix)]
    assert!(!fs::read_to_string(&path).unwrap().contains("shown"));
    p.keep = Some(Keep::Drafts);
    p.finish_recovery();
    let read = |now| Store::open(&base, &p.root, now).unwrap().entries.clone();
    let time = read(now())["p:2"].1;
    assert_eq!(read(now())["p:2"].0.shown, Some(fingerprint(b"tide")));
    assert!(read(now())["p:1"].0.shown.is_none());
    assert!(!path.with_file_name("pending").exists());

    let mut again = Project::open(&root).unwrap();
    again.keep = Some(Keep::Drafts);
    assert_eq!(again.enable_recovery(&base, true, None).unwrap(), 3);
    assert_eq!(again.chat().note, "second");
    // Until the saved chat loads, the copy still says where it belongs.
    assert_eq!(again.chat_key(), Some(fingerprint(b"tide")));
    again.choose_chat(1);
    assert!(again.chat_key().is_none());
    again.finish_recovery();
    let kept = read(now());
    assert_eq!(kept.len(), 3);
    assert!(kept.values().any(|(d, t)| d.text == "second" && *t == time));
    assert!(
        kept.values()
            .all(|(d, _)| d.shown.as_deref() != Some(&fingerprint(b"tide")))
    );
}

#[test]
fn text_written_before_the_saved_chat_loads_belongs_to_it() {
    let (root, base) = (fixture(), fixture());
    let last = Some("a".repeat(64));
    let mut p = Project::open(&root).unwrap();
    // Another chat's draft must not go along.
    p.chat_mut().note = "elsewhere".into();
    p.enable_recovery(&base, true, None).unwrap();
    p.finish_recovery();
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&base, true, None).unwrap();
    assert_eq!(p.chat().note, "elsewhere");
    assert_eq!(p.left_in(Some(row(&root, 10))), last);
    assert_eq!(p.returning, last.clone().map(|key| (0, key)));
    assert!(p.selected == 0 && p.chat().note.is_empty());
    // A draft that names its chat wins, and an empty name is a new chat.
    for key in ["b".repeat(64), String::new()] {
        p.returning = Some((1, key.clone()));
        let found = p.left_in(Some(row(&root, 10)));
        assert_eq!(found, Some(key.clone()).filter(|k| !k.is_empty()));
        assert_eq!(p.returning, Some((1, key)));
    }
    p.returning = None;
    assert_eq!(p.left_in(None), None);
}

#[test]
fn a_chat_that_could_not_be_read_is_in_the_list_again() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    let key = fingerprint(b"tide");
    p.organized = vec![crate::saved::Saved {
        id: "tide".into(),
        key: key.clone(),
        title: "Tide".into(),
        turns: 1,
        state: "ready",
        modified: String::new(),
        agent: None,
    }];
    p.left = vec![left("tide", 10)];
    let row = Row {
        chat: Some(key.clone()),
        ..row(&root, 10)
    };
    assert_eq!(p.left_in(Some(row)), Some(key.clone()));
    p.awaiting = Some(0);
    let listed = |p: &Project| p.visible_saved("", false).len();
    assert_eq!(listed(&p), 0, "it is there twice while it is read");
    // Nothing came of it. The chat on screen still stands in for it.
    p.awaiting = None;
    assert_eq!(p.returning, Some((0, key)));
    assert_eq!(listed(&p), 1, "nobody can find it");
}

#[test]
fn quitting_asks_only_about_work_without_a_copy() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.chat_mut().note = "draft".into();
    p.enable_recovery(&base, true, None).unwrap();
    assert!(p.unkept(), "recovery alone still asks");
    p.keep = Some(Keep::Drafts);
    p.flush_recovery(false).unwrap();
    assert!(!p.unkept());
    let age = |days| {
        let store = &p.drafts.as_ref().unwrap().store;
        store.lock().unwrap().entries.get_mut("p:0").unwrap().1 = now() - days * DAY;
        p.unkept()
    };
    assert!(
        !age(2) && age(4),
        "an old copy could expire before the next launch"
    );
    p.new_chat();
    p.chat_mut().note = "later".into();
    p.chat_mut().queue().unwrap();
    assert!(p.unkept(), "a queue has its own choice");
}

#[test]
fn quitting_asks_about_a_queued_message_that_could_expire() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.keep = Some(Keep::Drafts);
    p.enable_recovery(&base, true, None).unwrap();
    p.chat_mut().note = "later".into();
    p.chat_mut().queue().unwrap();
    assert!(p.unkept(), "it has no copy yet");
    p.enable_queues(&base, true, now()).unwrap();
    p.save_queues(now()).unwrap();
    assert!(!p.unkept());
    p.chat_mut().follow_ups[0].queued = now() - 4 * DAY;
    assert!(p.unkept(), "it could be gone before the next launch");
}

#[test]
fn a_later_choice_for_one_project_is_remembered_for_it() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.keep = Some(Keep::Layout);
    p.enable_recovery(&base, true, Some(Panes::default()))
        .unwrap();
    p.set_layout(None).unwrap();
    assert_eq!(p.keep, Some(Keep::Drafts));
    p.forget(&base).unwrap();
    assert_eq!(p.keep, Some(Keep::Nothing));
}

#[test]
fn deleting_copies_reaches_closed_projects_and_leaves_other_files() {
    let (base, first, second) = (fixture(), fixture(), fixture());
    erase_copies(&base).unwrap();
    for root in [&first, &second] {
        let mut p = Project::open(root).unwrap();
        p.chat_mut().note = "draft".into();
        p.enable_recovery(&base, true, None).unwrap();
        p.finish_recovery();
    }
    let other = base.join("desktop/drafts/notes");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("drafts.json"), "mine").unwrap();
    let (first, second) = (
        first.canonicalize().unwrap(),
        second.canonicalize().unwrap(),
    );
    let busy = Store::open(&base, &second, now()).unwrap();
    assert!(erase_copies(&base).is_err());
    assert!(!Store::available(&base, &first) && Store::available(&base, &second));
    drop(busy);
    erase_copies(&base).unwrap();
    assert!(!Store::available(&base, &second));
    assert_eq!(fs::read(other.join("drafts.json")).unwrap(), b"mine");
}

#[test]
fn a_probe_refuses_a_missing_or_replaced_folder() {
    let (base, root) = (fixture(), fixture());
    let path = root.canonicalize().unwrap();
    assert!(probe(&base, &path).is_ok());
    assert!(!base.join("desktop").exists());
    assert!(probe(&base, &path.join("missing")).is_err());
    #[cfg(unix)]
    {
        let link = base.join("link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(probe(&base, &link).is_err());
    }
}

#[test]
fn the_last_window_opens_its_worktrees_under_their_project_again() {
    let base = fixture();
    let folder = base.canonicalize().unwrap();
    let names = ["one", "reef", "two"].map(|name| folder.join(name));
    for name in &names {
        fs::create_dir(name).unwrap();
    }
    crate::group::tests::link(&names[1], &names[0], "tide");
    crate::group::tests::link(&names[1], &names[2], "shore");
    let mut place = Place::create(&base).unwrap();
    // What every version writes. It says nothing about worktrees.
    let list = names
        .each_ref()
        .map(|path| json!({"path":path,"chat":null,"keep":"layout","shown":false,"time":10}));
    let doc = json!({"version":1,"project":place.store.id(),"opening":false,"projects":list});
    place.store.version = place.store.replace(&doc, CAP).unwrap();
    drop(place);
    let mut place = Place::load(&base, 11).unwrap().unwrap();
    let mut projects = vec![Project::default()];
    for row in place.rows.clone() {
        let (files, linked) = probe(&base, &row.path).unwrap();
        let mut p = Project::with_files(row.path, files);
        p.linked = linked;
        p.keep = Some(row.keep);
        projects.push(p);
    }
    assert_eq!(crate::group::members(&projects, 2), [2, 1, 3]);
    assert_eq!(crate::group::branch(&projects, 3), Some("shore"));
    // The relation stays out of the file, so another version still reads it.
    place.save(rows(&projects, 2, 11), false).unwrap();
    let saved = crate::drafts::tests::stored(&place.store.path);
    assert!(saved.contains("reef") && !saved.contains("shore") && !saved.contains("linked"));
}

#[test]
fn open_chats_are_listed_again_with_how_they_were_left() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    p.keep = Some(Keep::Layout);
    for (session, archived) in [(Some("tide"), false), (Some("reef"), true), (None, false)] {
        p.new_chat();
        p.chat_mut().agent.session = session.map(str::to_owned);
        p.chat_mut().archived = archived;
    }
    p.work.chats[1].unread = true;
    let mut answer = Answer::default();
    answer.status = "Turn failed";
    let label = answer.label();
    p.work.chats[1].agent.history.push(answer);
    // Not opened since the last launch, so it stays on the list.
    p.left = vec![left("kelp", 5), left("tide", 5)];
    let row = rows(&[Project::default(), p], 1, 20).remove(0);
    let tide = Left {
        state: Some(label),
        unread: true,
        ..left("tide", 20)
    };
    assert_eq!(row.chats, [left("kelp", 5), tide]);
    assert_eq!(Row::read(&row.json()).unwrap(), row);
}

#[test]
fn a_list_from_another_version_still_opens() {
    let root = fixture();
    let mut old = row(&root, 10).json();
    old.as_object_mut().unwrap().remove("chats");
    assert_eq!(Row::read(&old).unwrap(), row(&root, 10));
    // A state this version has no word for is left out, not made up.
    let mut newer = row(&root, 10).json();
    newer["chats"] = json!([left("tide", 10).json()]);
    newer["chats"][0]["state"] = json!("Dreaming");
    assert_eq!(Row::read(&newer).unwrap().chats[0].state, None);
}

#[test]
fn a_chat_leaves_the_list_a_week_after_it_was_last_open() {
    let (base, root) = (fixture(), fixture());
    let mut place = Place::create(&base).unwrap();
    let list = |time, chats| Row {
        chats,
        ..row(&root, time)
    };
    place
        .save(
            vec![list(10, vec![left("kelp", 10), left("tide", 10)])],
            false,
        )
        .unwrap();
    // Only one of them is still open days later.
    let later = 10 + 3 * DAY;
    place
        .save(
            vec![list(later, vec![left("kelp", 10), left("tide", later)])],
            false,
        )
        .unwrap();
    drop(place);
    let load = |now| {
        Place::load(&base, now).unwrap().unwrap().rows[0]
            .chats
            .clone()
    };
    assert_eq!(load(9 + TTL).len(), 2);
    assert_eq!(load(10 + TTL), [left("tide", later)]);
    // A clock that moved back counts as now.
    assert_eq!(load(5), [left("kelp", 5), left("tide", 5)]);
}

#[test]
fn the_list_of_chats_keeps_the_latest_and_stays_bounded() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    p.keep = Some(Keep::Layout);
    p.left = (0..CHATS).map(|n| left(&format!("old-{n}"), 5)).collect();
    p.chat_mut().agent.session = Some("tide".into());
    let chats = rows(&[Project::default(), p], 1, 20).remove(0).chats;
    assert_eq!(chats.len(), CHATS);
    assert!(
        chats.last().unwrap().key == fingerprint(b"tide") && chats[0].key != fingerprint(b"old-0")
    );
}

#[test]
fn chats_of_the_last_window_do_not_push_out_the_other_ones_to_find() {
    let (base, root) = (fixture(), fixture());
    let rows = (0..MAX_COUNT).map(|n| choice(format!("old-{n}"), "", n < 9, 10));
    earlier_choices(&root, &base, 10, rows.collect());
    let mut p = Project::open(&root).unwrap();
    p.open_organization(&base, 20).unwrap();
    p.left = (0..CHATS).map(|n| left(&format!("open-{n}"), 5)).collect();
    let wanted = p.wanted_chats();
    assert_eq!(wanted.len(), CHATS + MAX_COUNT);
    assert!(p.organized_keys().iter().all(|key| wanted.contains(key)));
    // Those that the sidebar shows without a search come first.
    let shown = p.left.iter().map(|left| &left.key).cloned();
    let shown: Vec<_> = shown
        .chain((0..9).map(|n| fingerprint(format!("old-{n}").as_bytes())))
        .collect();
    assert!(shown.iter().all(|key| wanted[..CHATS + 9].contains(key)));
    // An incomplete list doesn't end what a later launch opens.
    p.found_chats(&wanted, vec![]);
    assert_eq!(p.left.len(), CHATS);
}
