use super::controls::{Manage, close_together, closing_question, recovery_answers};
use super::*;
use crate::project::fixture;
#[cfg(unix)]
use std::os::unix::fs::{PermissionsExt, symlink};

#[test]
fn move_draft_keeps_one_recovery_copy_with_the_same_age_and_limit_priority() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.chat_mut().note = "keep this one".into();
    for n in 1..=MAX_COUNT {
        p.new_chat();
        p.chat_mut().note = format!("prompt {n}");
    }
    p.new_chat();
    let target = p.selected;
    p.choose_chat(0);
    let mut store = Store::open(&data, &root, 100).unwrap();
    assert_eq!(store.save(&p, 100).unwrap(), 1);
    let before = fs::read(&store.path).unwrap();
    assert!(p.move_draft(target));
    assert_eq!(store.save(&p, 110).unwrap(), 1);
    assert_eq!(fs::read(&store.path).unwrap(), before);
    assert_eq!(store.entries["p:0"].0.text, "keep this one");
    assert_eq!(store.entries["p:0"].1, 100);
    assert_eq!(store.save(&p, 100 + TTL).unwrap(), MAX_COUNT + 1);
    assert!(store.entries.is_empty());
    assert!(p.move_draft(0));
    store.save(&p, 101 + TTL).unwrap();
    assert!(
        store.entries.is_empty(),
        "moving a draft renewed an expired copy"
    );
}

#[test]
fn move_draft_recovers_once_and_never_attaches_to_a_saved_session() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, None).unwrap();
    p.chat_mut().note = "first".into();
    p.new_chat();
    p.chat_mut().agent.session = Some("other".into());
    p.choose_chat(0);
    assert!(p.move_draft(1));
    p.choose_chat(0);
    p.chat_mut().note = "second".into();
    p.finish_recovery();
    let mut reopened = Project::open(&root).unwrap();
    assert_eq!(reopened.enable_recovery(&data, true, None).unwrap(), 2);
    let notes: Vec<_> = reopened
        .work
        .chats
        .iter()
        .map(|chat| {
            assert!(chat.agent.session.is_none() && !chat.agent.running());
            chat.note.as_str()
        })
        .collect();
    assert_eq!(notes, ["", "first", "second"]);
}

#[test]
fn recent_projects_are_explicit_bounded_removable_and_expire() {
    let base = fixture();
    let roots: Vec<_> = (0..9).map(|_| fixture()).collect();
    let path = |i: usize| roots[i].canonicalize().unwrap();
    assert!(recent::load(&base, 20).unwrap().is_empty());
    assert!(!base.join("desktop").exists());
    for i in 0..9 {
        recent::remember(&base, &path(i), None, 20 + i as u64).unwrap();
    }
    let paths = recent::load(&base, 29).unwrap();
    assert_eq!(paths.len(), 8);
    assert_eq!(paths[0].path, path(8));
    assert!(!paths.iter().any(|e| e.path == path(0)));
    recent::remember(&base, &path(1), None, 30).unwrap();
    assert_eq!(recent::load(&base, 30).unwrap()[0].path, path(1));
    recent::forget(&base, &path(7), 31).unwrap();
    assert!(
        !recent::load(&base, 31)
            .unwrap()
            .iter()
            .any(|e| e.path == path(7))
    );
    assert!(recent::load(&base, 31 + TTL).unwrap().is_empty());
    assert!(recent::remember(&base, &base.canonicalize().unwrap(), None, 40 + TTL).is_err());
    assert!(recent::remember(&base, Path::new("relative"), None, 40 + TTL).is_err());
}

#[test]
fn resume_all_rejects_expired_or_moved_shortcuts_and_preserves_recent_order() {
    let (base, first, second) = (fixture(), fixture(), fixture());
    for root in [&first, &second] {
        recent::remember(&base, &root.canonicalize().unwrap(), None, 10).unwrap();
    }
    let rows = recent::load(&base, 11).unwrap();
    let mut changed = rows.clone();
    changed[1].chat = Some("a".repeat(64));
    assert_eq!(recent::ready(&rows, &changed).len(), 1);
    assert_eq!(
        recent::ready(&rows, &rows).last().unwrap().path,
        second.canonicalize().unwrap()
    );
    assert!(recent::ready(&rows, &recent::load(&base, 10 + TTL).unwrap()).is_empty());
}

#[test]
fn opt_in_only_and_exclusive() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.chat_mut().note = "note".into();
    assert!(p.drafts.is_none());
    assert!(!Store::available(&base, &p.root));
    assert!(!base.join("desktop").exists());
    assert!(Store::open(&root.join("data"), &p.root, 10).is_err());
    assert!(!root.join("data").exists());
    let mut s = Store::open(&base, &p.root, 10).unwrap();
    assert!(Store::open(&base, &p.root, 10).is_err());
    assert_eq!(s.save(&p, 10).unwrap(), 0);
    assert!(Store::available(&base, &p.root));
    #[cfg(unix)]
    {
        assert_eq!(s.path.metadata().unwrap().mode() & 0o777, 0o600);
        assert_eq!(
            s.path.parent().unwrap().metadata().unwrap().mode() & 0o777,
            0o700
        );
    }
    s.erase().unwrap();
    assert!(!Store::available(&base, &p.root));
    assert_eq!(p.chat().note, "note");
}

#[test]
fn recover_after_process_loss() {
    if let Some(dir) = std::env::var_os("AXIO_TEST_RECOVERY_CHILD") {
        let mut p = Project::open(&Path::new(&dir).join("project")).unwrap();
        p.chat_mut().note = "queue only".into();
        p.chat_mut().queue().unwrap();
        p.chat_mut().note = "山 🌤️".into();
        p.chat_mut().agent.session = Some("private-session".into());
        p.new_chat();
        p.chat_mut().note = "next".into();
        p.select("file.rs").unwrap();
        p.edit("my changes".into());
        let mut s = Store::open(&Path::new(&dir).join("data"), &p.root, 10).unwrap();
        assert_eq!(s.save(&p, 10).unwrap(), 0);
        recent::remember(
            &Path::new(&dir).join("data"),
            &p.root,
            Some("private-session"),
            10,
        )
        .unwrap();
        std::process::exit(0);
    }
    let home = fixture();
    let root = home.join("project");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("file.rs"), "original-only").unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "drafts::tests::recover_after_process_loss"])
        .env("AXIO_TEST_RECOVERY_CHILD", &*home)
        .status()
        .unwrap();
    assert!(status.success());
    let mut p = Project::open(&root).unwrap();
    let mut s = Store::open(&home.join("data"), &p.root, 11).unwrap();
    let bytes = stored(&s.path);
    assert!(!bytes.contains("queue only"));
    let recent = recent::load(&home.join("data"), 11).unwrap();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].path, p.root);
    let shortcut = stored(&home.join("data/desktop/recent/index/projects.json"));
    assert!(!shortcut.contains("private-session") && !shortcut.contains("queue only"));
    assert!(!bytes.contains("original-only") && !bytes.contains("private-session"));
    p.chat_mut().note = "existing".into();
    assert_eq!(s.restore(&mut p).unwrap(), 3);
    assert_eq!(p.work.chats[0].note, "existing");
    assert_eq!(p.work.chats[1].note, "山 🌤️");
    assert_eq!(p.work.chats[2].note, "next");
    assert!(
        p.work
            .chats
            .iter()
            .all(|c| !c.has_messages() && c.agent.session.is_none())
    );
    assert_eq!(p.buffers["file.rs"].text, "my changes");
    assert_eq!(
        fs::read_to_string(root.join("file.rs")).unwrap(),
        "original-only"
    );
}

#[test]
fn restore_detects_disk_changes_and_never_replaces_an_existing_edit() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.edit("mine".into());
    let mut s = Store::open(&base, &p.root, 10).unwrap();
    s.save(&p, 10).unwrap();
    fs::write(root.join("README.md"), "external").unwrap();
    p.edit("newer".into());
    assert!(s.restore(&mut p).is_err());
    assert_eq!(p.current().unwrap().text, "newer");
    let mut p = Project::open(&root).unwrap();
    s.restore(&mut p).unwrap();
    p.select("README.md").unwrap();
    assert!(p.current().unwrap().dirty());
    assert!(p.save().is_err());
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "external"
    );
    fs::write(root.join("README.md"), "read me").unwrap();
    p.save().unwrap();
    assert_eq!(fs::read_to_string(root.join("README.md")).unwrap(), "mine");
    s.save(&p, 12).unwrap();
    assert!(!s.path.exists());
}

#[test]
fn no_clock_refresh_on_idle_or_other_edits_and_no_sensitive_copies() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    let mut s = Store::open(&base, &p.root, 10).unwrap();
    p.chat_mut().note = "old".into();
    s.save(&p, 10).unwrap();
    p.new_chat();
    p.chat_mut().note = "keep".into();
    s.save(&p, 110).unwrap();
    s.save(&p, 10 + TTL).unwrap();
    s.save(&p, 11 + TTL).unwrap();
    let data = stored(&s.path);
    assert!(data.contains("keep") && !data.contains("old"));
    p.chat_mut().note = "password=synthetic".into();
    fs::write(root.join("id_rsa.pub"), "").unwrap();
    p.select("id_rsa.pub").unwrap();
    p.edit("untrusted".into());
    assert!(s.save(&p, 12 + TTL).unwrap() >= 2);
    assert!(!s.path.exists());
    p.chat_mut().note = "new".into();
    s.save(&p, 14 + TTL).unwrap();
    drop(s);
    let s = Store::open(&base, &p.root, 14 + 2 * TTL).unwrap();
    assert!(!s.path.exists());
}

#[test]
#[cfg(unix)]
fn unsafe_and_unreadable_stores_are_never_overwritten() {
    let (root, base) = (fixture(), fixture());
    let p = Project::open(&root).unwrap();
    let path = Store::open(&base, &p.root, 10).unwrap().path.clone();
    let other = base.join("README.md");
    symlink(&other, &path).unwrap();
    assert!(Store::open(&base, &p.root, 11).is_err());
    assert_eq!(fs::read_to_string(&other).unwrap(), "read me");
    fs::remove_file(&path).unwrap();
    fs::write(&path, "unknown format").unwrap();
    #[cfg(unix)]
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(Store::open(&base, &p.root, 12).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "unknown format");
    fs::remove_file(&path).unwrap();
    #[cfg(unix)]
    fs::set_permissions(path.parent().unwrap(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(Store::open(&base, &p.root, 13).is_err());
}

#[test]
fn a_new_draft_does_not_evict_a_prompt_that_never_started() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&base, false, None).unwrap();
    let chat = p.chat_mut();
    chat.agent.history.push(Default::default());
    let failed = chat.agent.history.last_mut().unwrap();
    failed.prompt = "unfinished question".into();
    failed.status = "Could not start";
    p.flush_recovery(false).unwrap();
    p.chat_mut().note = "another question".into();
    p.flush_recovery(true).unwrap();
    drop(p);

    let mut restored = Project::open(&root).unwrap();
    restored.enable_recovery(&base, true, None).unwrap();
    let mut notes: Vec<_> = restored
        .work
        .chats
        .iter()
        .map(|chat| chat.note.as_str())
        .filter(|note| !note.is_empty())
        .collect();
    notes.sort_unstable();
    assert_eq!(notes, ["another question", "unfinished question"]);
    assert!(!restored.work.busy());
}

#[test]
fn clean_close_keeps_the_drafts_only_choice_without_paths_or_draft_text() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&base, false, None).unwrap();
    p.select("src/clock.rs").unwrap();
    p.flush_recovery(true).unwrap();
    let path = p.root.clone();
    drop(p);
    assert!(Store::available(&base, &path));
    let mut store = Store::open(&base, &path, now()).unwrap();
    let doc = store.document(MAX_DISK).unwrap().unwrap();
    assert!(doc["edits"].as_object().unwrap().is_empty());
    assert!(doc["layout"].is_null());
    assert!(!doc.to_string().contains("clock.rs"));
    drop(store);
    let expired = Store::open(&base, &path, now() + TTL + 1).unwrap();
    assert!(!expired.path.exists());
}

#[test]
fn closing_keeps_recovery_and_recent_projects_without_automatically_reopening_them() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    let path = p.root.clone();
    p.enable_recovery(&base, false, None).unwrap();
    recent::remember(&base, &path, None, now()).unwrap();
    p.chat_mut().note = "next idea".into();
    p.loading = true;
    assert!(p.close_preserving_data().is_err());
    p.loading = false;
    p.close_preserving_data().unwrap();
    assert!(p.root.as_os_str().is_empty());
    assert_eq!(recent::load(&base, now()).unwrap()[0].path, path);
    let mut reopened = Project::open(&root).unwrap();
    assert!(reopened.chat().note.is_empty());
    assert_eq!(reopened.enable_recovery(&base, true, None).unwrap(), 1);
    assert_eq!(reopened.chat().note, "next idea");
}

#[test]
fn a_close_that_fails_never_looks_like_one_to_the_worker_that_saves() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let (base, roots) = (fixture(), [fixture(), fixture()]);
    let mut projects = Vec::new();
    for root in &roots {
        let mut p = Project::open(root).unwrap();
        p.enable_recovery(&base, false, None).unwrap();
        projects.push(p);
    }
    // The second one has nothing to save, but its last record can't be
    // written. Both have to stay open.
    let of = |p: &Project| p.drafts.as_ref().unwrap().store.clone();
    let taken = of(&projects[1])
        .lock()
        .unwrap()
        .path
        .with_file_name("pending");
    fs::write(&taken, "").unwrap();
    let store = of(&projects[0]);
    let (done, closed) = (AtomicBool::new(false), AtomicBool::new(false));
    std::thread::scope(|threads| {
        threads.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                // The worker stops for good when it sees this once.
                closed.fetch_or(store.lock().unwrap().closed, Ordering::Relaxed);
                std::thread::yield_now();
            }
        });
        for n in 0..20 {
            projects[0].chat_mut().note = format!("idea {n}");
            assert_eq!(close_together(&mut projects, &[0, 1]), Err(1));
        }
        done.store(true, Ordering::Relaxed);
    });
    assert!(
        !closed.load(Ordering::Relaxed),
        "the worker saw a closed store"
    );
    fs::remove_file(taken).unwrap();
    assert_eq!(close_together(&mut projects, &[0, 1]), Ok(()));
    assert!(projects.iter().all(|p| p.root.as_os_str().is_empty()));
}

#[test]
fn a_project_closes_with_its_worktrees_or_none_of_them_does() {
    let (base, roots) = (fixture(), [fixture(), fixture(), fixture()]);
    let mut projects = vec![Project::default()];
    for (i, root) in roots.iter().enumerate() {
        let mut p = Project::open(root).unwrap();
        p.enable_recovery(&base, false, None).unwrap();
        p.chat_mut().note = format!("idea {i}");
        projects.push(p);
    }
    let left = |projects: &[Project]| {
        let left = (1..projects.len()).filter(|&i| !projects[i].root.as_os_str().is_empty());
        left.collect::<Vec<_>>()
    };
    projects[3].git_writing = true;
    assert_eq!(projects[3].in_the_way(), Some("Git is still writing"));
    assert_eq!(close_together(&mut projects, &[1, 3]), Err(3));
    assert_eq!(left(&projects), [1, 2, 3]);
    projects[3].git_writing = false;
    // A copy that another window ended must not close the ones before it.
    projects[3].flush_recovery(true).unwrap();
    assert_eq!(close_together(&mut projects, &[1, 3]), Err(3));
    assert_eq!(left(&projects), [1, 2, 3]);
    let store = projects[3].drafts.as_ref().unwrap().store.clone();
    store.lock().unwrap().closed = false;
    drop(store);
    projects[1].flush_recovery(false).unwrap();
    assert_eq!(close_together(&mut projects, &[1, 3]), Ok(()));
    assert_eq!(left(&projects), [2]);
    for (i, root) in roots.iter().enumerate().filter(|(i, _)| *i != 1) {
        let mut p = Project::open(root).unwrap();
        assert_eq!(p.enable_recovery(&base, true, None).unwrap(), 1);
        assert_eq!(p.chat().note, format!("idea {i}"));
    }
}

#[test]
fn the_question_about_closing_names_each_folder_with_unsaved_work() {
    let project = |root: &str, linked: Option<&str>| Project {
        root: root.into(),
        linked: linked.map(|name| crate::group::tests::linked("/work/reef", name)),
        ..Default::default()
    };
    let mut projects = [
        Project::default(),
        project("/work/reef", None),
        project("/trees/one", Some("fix-tide")),
        project("/work/shore", None),
    ];
    let mut gone = std::collections::BTreeSet::new();
    let asked = |projects: &[Project], i| {
        closing_question(projects, &crate::group::members(projects, i), &gone)
    };
    let (title, detail) = asked(&projects, 3);
    assert_eq!(title, "Close /work/shore?");
    assert!(detail.starts_with("Recovery copies, recent projects"));
    let (title, detail) = asked(&projects, 1);
    assert_eq!(title, "Close /work/reef and its worktrees?");
    assert!(detail.starts_with("1 worktree closes with it: fix-tide."));
    assert!(detail.contains("Recovery copies, recent projects"));
    projects[2].chat_mut().note = "a private draft".into();
    let (_, detail) = asked(&projects, 1);
    assert!(detail.contains("\n\nreef · fix-tide: Draft recovery is off."));
    assert!(!detail.contains("private") && !detail.contains("Recovery copies, recent"));
    // A worktree closes alone, and the question says that.
    let (title, detail) = asked(&projects, 2);
    assert_eq!(title, "Close the worktree reef · fix-tide?");
    assert!(detail.contains("The project stays open.") && detail.contains("/trees/one"));
    // The caller has looked at the disk already, so nothing looks again.
    gone.insert(2);
    let which = crate::group::members(&projects, 1);
    let (_, detail) = closing_question(&projects, &which, &gone);
    assert!(detail.contains("\n\nreef · fix-tide: An open file is unavailable on disk."));
}

#[test]
fn every_button_about_recovery_does_what_it_says() {
    let (drafts, both) = (
        Manage::Keep { layout: false },
        Manage::Keep { layout: true },
    );
    for (layout, switch) in [(true, "Switch to drafts only"), (false, "Include layout")] {
        assert_eq!(
            recovery_answers(true, layout, false),
            [
                (switch, Manage::SwitchLayout),
                ("Turn off and delete", Manage::Forget)
            ]
        );
    }
    assert_eq!(
        recovery_answers(false, false, false),
        [("Drafts only", drafts), ("Drafts + layout", both)]
    );
    assert_eq!(
        recovery_answers(false, false, true),
        [
            ("Recover drafts only", drafts),
            ("Recover drafts + layout", both),
            ("Delete copies", Manage::Forget)
        ]
    );
}

#[test]
fn removing_one_project_keeps_all_other_row_targets_stable() {
    let (root, other, base) = (fixture(), fixture(), fixture());
    let mut projects = [
        Project::default(),
        Project::open(&root).unwrap(),
        Project::open(&other).unwrap(),
    ];
    projects[1].chat_mut().note = "private draft".into();
    projects[2].chat_mut().note = "unrelated".into();
    projects[1].enable_recovery(&base, false, None).unwrap();
    projects[1].flush_recovery(false).unwrap();
    assert!(Store::available(&base, &projects[1].root));
    let retained = projects[1].drafts.as_ref().unwrap().store.clone();
    let late = Batch::collect(&projects[1]);
    projects[1].loading = true;
    assert!(projects[1].remove(&base).is_err());
    projects[1].loading = false;
    projects[1].remove(&base).unwrap();
    assert!(retained.lock().unwrap().update(late, now()).is_err());
    assert!(!Store::available(&base, &root.canonicalize().unwrap()));
    assert!(projects[1].root.as_os_str().is_empty() && !projects[1].dirty());
    assert_eq!(projects[2].chat().note, "unrelated");
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "read me"
    );
}

#[test]
fn existing_copies_need_an_explicit_choice_even_when_another_window_wrote_them_late() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    let mut other = Project::open(&root).unwrap();
    p.enable_recovery(&base, false, None).unwrap();
    p.chat_mut().note = "old".into();
    p.flush_recovery(true).unwrap();
    drop(p);
    assert!(other.enable_recovery(&base, false, None).is_err());
    assert!(other.drafts.is_none());
    assert_eq!(other.enable_recovery(&base, true, None).unwrap(), 1);
    assert_eq!(other.chat().note, "old");
    other.forget(&base).unwrap();
    assert!(other.drafts.is_none());
    assert_eq!(other.chat().note, "old");
}

#[test]
fn abandoned_staging_file_is_discovered_and_cleaned_without_restoring_partial_text() {
    let (root, base) = (fixture(), fixture());
    let p = Project::open(&root).unwrap();
    let path = Store::open(&base, &p.root, 0)
        .unwrap()
        .path
        .with_file_name("pending");
    fs::write(&path, "half").unwrap();
    #[cfg(unix)]
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(Store::available(&base, &p.root));
    let s = Store::open(&base, &p.root, 1).unwrap();
    assert!(s.entries.is_empty());
    assert!(!path.exists());
}

#[test]
fn an_idle_writer_does_not_claim_a_missing_copy_or_clobber_external_changes() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    let mut s = Store::open(&base, &p.root, 0).unwrap();
    p.chat_mut().note = "first".into();
    s.save(&p, 1).unwrap();
    fs::remove_file(&s.path).unwrap();
    assert!(s.save(&p, 2).is_err());
    fs::write(&s.path, "other").unwrap();
    #[cfg(unix)]
    fs::set_permissions(&s.path, fs::Permissions::from_mode(0o600)).unwrap();
    p.chat_mut().note = "different".into();
    assert!(s.save(&p, 3).is_err());
    assert_eq!(fs::read_to_string(&s.path).unwrap(), "other");
}

#[test]
fn large_and_sensitive_drafts_are_skipped_without_suppressing_normal_prose() {
    for text in [
        "passphrase = example",
        "api key: example",
        "-----BEGIN PRIVATE KEY-----",
        "Bearer example",
        "TOKEN: example",
    ] {
        assert!(sensitive("p:1", text));
    }
    assert!(!sensitive(
        "p:1",
        "Walk through the task-runner and ask-user screens"
    ));
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.chat_mut().note = "n".repeat(65537);
    p.new_chat();
    p.chat_mut().note = "visible".into();
    let mut s = Store::open(&base, &p.root, 0).unwrap();
    assert_eq!(s.save(&p, 1).unwrap(), 1);
    assert_eq!(s.entries.len(), 1);
    assert_eq!(s.entries["p:1"].0.text, "visible");
}
#[test]
fn ordinary_rust_code_is_eligible_for_recovery() {
    for code in [
        "fn a_late_worker_cannot_restore_text_after_the_final_save() {}",
        "fn names_that_are_not_valid_utf8_still_match_by_their_bytes() {}",
        "let info: JobObjectBasicAccountingInformation = read();",
        "const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;",
        "// ------------------------------------------------",
        "header(\"application/x-www-form-urlencoded\");",
        "struct Page { token: Option<String>, tokens: HashMap<String, usize> }",
        "fn next<'a>(token: &'a str, quote: char) -> bool { quote == '\"' }",
        "let token = self.tokens.next()?;\nif token == end {\n    say(\"done\");\n}",
        "use crate::token::Kind;",
        "const TOKEN_LIMIT: usize = 200_000;",
    ] {
        assert!(!sensitive("f:src/lib.rs", code), "{code}");
    }
}

#[test]
fn secrets_in_rust_code_are_refused_with_or_without_an_edit() {
    let filler = "fn a_late_worker_cannot_restore_text_after_the_final_save() {}\n";
    for code in [
        "let password = \"example\";",
        "const API_TOKEN: &str =\n    \"example\";",
        "static TOKENS: Map<String, String> = map(\"example\");",
        "let token = pick(a > b, \"example\");",
        "let token = find(')', \"example\");",
        "let secret = if live { \"example\" } else { key };",
        "if password == \"example\" {}",
        "login(Login { password: r#\"example\"# });",
        "json!({\"token\": \"example\"});",
        "let text = r#\"{\"token\": 1}\"#;",
        "// password: example",
        "/* outer /* inner */ password = example; */",
        "let text = \"\npassword = example;\n\";",
        "let private_key = [0x3a, 0x91, 0x5c, 0xe2, 0x07];",
        "let pwd = 48213377;",
        "struct Login { password: String } // example",
        "let password = read(); // example",
        "password = example",
        "let text = \"open;\nlet other = \"password = example; \";",
        "let x = \"ghp_example\";",
        "let x = \"-----BEGIN PRIVATE KEY-----\";",
        "let x = \"sk-example\";",
        "let x = \"correct_horse_battery_staple_again\";",
        "let x = \"correct-horse-battery-staple-again\";",
        "let x = \"\nlet y = \"correct-horse-battery-staple-again\";\n\";",
        "let x = \"kR7vQ2mZx9LpT4wYb8Nc\";",
        "let x = \"wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY\";",
        "let x = \"9f86d081884c7d659a2feaa0c55ad015\";",
        "let x = \"550e8400-e29b-41d4-a716-446655440000\";",
        "// qzkwvjxhqpbtmrnclfgdqzkwvjxhqpbtmrnc",
        "let k = 0xcbf2_9ce4_8422_2325_84c7_d659;",
    ] {
        let whole = format!("{filler}{code}\n{filler}");
        for text in [code, &whole] {
            assert!(sensitive("f:src/lib.rs", text), "{text}");
        }
    }
    // Only Rust syntax is understood. Everything else is free text.
    for key in ["p:0", "", "f:notes.md", "f:config.yaml"] {
        assert!(sensitive(key, "token: String,"), "{key}");
        assert!(sensitive(key, filler), "{key}");
    }
    assert!(sensitive("f:src/secrets.rs", "fn main() {}"));
}

#[test]
fn layout_paths_are_judged_by_their_words_and_not_their_length() {
    for name in [
        "desktop/src/drafts/controls.rs",
        "crates/axio-runtime/src/permissions/workspace_paths.rs",
        "crates/axio-openai/tests/fixtures/read-call/response.json",
        "docs/plans/2026/recovery-copies-survive-a-restart.md",
        "src/x86_64/token.rs",
    ] {
        assert!(layout::allowed(name), "{name}");
    }
    for name in [
        "config/id_rsa",
        "config/secrets.toml",
        "config/password.txt",
        "keys/server.pem",
        "notes/token=example.txt",
        "notes/ghp_example.txt",
        "notes/sk-example.txt",
        "exports/kR7vQ2mZx9LpT4wYb8Nc.txt",
        "exports/9f86d081884c7d659a2feaa0c55ad015",
        "exports/550e8400-e29b-41d4-a716-446655440000.json",
        "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        "../other.rs",
        "src//main.rs",
    ] {
        assert!(!layout::allowed(name), "{name}");
    }
}

#[test]
fn nested_draft_keys_use_the_project_separator_on_every_platform() {
    let draft = Draft {
        text: "edited".into(),
        base: Some("a".repeat(64)),
        shown: None,
    };
    assert!(draft.valid("f:main.rs"));
    assert!(draft.valid("f:desktop/src/drafts/controls.rs"));
    for key in [
        "f:",
        "f:/src/main.rs",
        "f:../main.rs",
        "f:src/../main.rs",
        "f:src//main.rs",
        "f:src/main.rs/",
        "f:./main.rs",
    ] {
        assert!(!draft.valid(key), "{key}");
    }
    #[cfg(windows)]
    assert!(!draft.valid("f:src\\main.rs"));
}

#[test]
fn excluded_drafts_are_named_only_when_the_name_is_safe_to_show() {
    let mut excluded = Excluded::default();
    assert_eq!(excluded.count(), 0);
    excluded.add("f:src/main.rs", "may contain a secret");
    assert_eq!(
        excluded.message(),
        "Recovery skipped src/main.rs (may contain a secret). Save a copy if needed."
    );
    excluded.add("p:4", "too large");
    for name in ["config/id_rsa", "notes/ghp_example.txt", "a/password=x"] {
        excluded.add(&format!("f:{name}"), "may contain a secret");
    }
    assert_eq!(excluded.count(), 5);
    assert_eq!(
        excluded.message(),
        "Recovery skipped src/main.rs (may contain a secret), an unsent prompt (too large), \
         3 more. Save a copy if needed."
    );
    excluded.add("f:b.rs", "expired");
    excluded.add("f:c.rs", "expired");
    let text = excluded.message();
    assert!(text.contains("b.rs (expired), 4 more."), "{text}");
}

#[test]
fn a_save_reports_which_drafts_it_left_out_without_their_text() {
    let (root, base) = (fixture(), fixture());
    for name in ["kept.rs", "login.rs", "id_rsa"] {
        fs::write(root.join(name), "").unwrap();
    }
    let mut p = Project::open(&root).unwrap();
    for (name, text) in [
        (
            "kept.rs",
            "fn a_late_worker_cannot_restore_text_after_a_save() {}",
        ),
        ("login.rs", "let password = \"example\";"),
        ("id_rsa", "untrusted"),
    ] {
        p.select(name).unwrap();
        p.edit(text.into());
    }
    let mut s = Store::open(&base, &p.root, 10).unwrap();
    assert_eq!(s.save(&p, 10).unwrap(), 2);
    assert_eq!(s.entries.keys().collect::<Vec<_>>(), ["f:kept.rs"]);
    let text = s.excluded.message();
    assert!(
        text.contains("login.rs (may contain a secret), 1 more."),
        "{text}"
    );
    assert!(!text.contains("id_rsa") && !text.contains("example"));
    p.select("login.rs").unwrap();
    p.edit("fn login() {}".into());
    p.select("id_rsa").unwrap();
    p.edit(String::new());
    assert_eq!(s.save(&p, 11).unwrap(), 0);
    assert!(s.excluded == Excluded::default());
}

pub(super) fn stored(path: &Path) -> String {
    let raw = fs::read(path).unwrap();
    #[cfg(windows)]
    let raw = windows::protect(raw, false).unwrap();
    String::from_utf8(raw).unwrap()
}

/// Writes a file the way a store does, and returns what is on disk.
pub(super) fn store(path: &Path, text: &str) -> Vec<u8> {
    let bytes = text.as_bytes().to_vec();
    #[cfg(windows)]
    let bytes = windows::protect(bytes, true).unwrap();
    fs::write(path, &bytes).unwrap();
    bytes
}

#[cfg(unix)]
#[test]
fn dropping_the_store_releases_the_lease_even_during_a_child_launch() {
    let (root, base) = (fixture(), fixture());
    let p = Project::open(&root).unwrap();
    let s = Store::open(&base, &p.root, 10).unwrap();
    // A child between fork and exec shares this open file description.
    let inherited = s.directory.try_clone().unwrap();
    assert!(Store::open(&base, &p.root, 11).is_err());
    drop(s);
    let next = Store::open(&base, &p.root, 12).unwrap();
    drop(inherited);
    assert!(Store::open(&base, &p.root, 13).is_err());
    drop(next);
}

#[test]
fn layout_is_opt_in_and_restores_only_safe_tabs_from_current_disk() {
    let (root, data) = (fixture(), fixture());
    for name in [
        "plan.md",
        "skip.txt",
        "main.rs",
        "gone.txt",
        "id_rsa",
        "notes.txt",
    ] {
        fs::write(root.join(name), "original-only").unwrap();
    }
    let mut p = Project::open(&root).unwrap();
    for name in [
        "plan.md",
        "skip.txt",
        "main.rs",
        "gone.txt",
        "id_rsa",
        "notes.txt",
    ] {
        p.select(name).unwrap();
    }
    p.select("main.rs").unwrap();
    p.positions.insert("main.rs".into(), 6);
    p.enable_recovery(&data, false, None).unwrap();
    p.flush_recovery(false).unwrap();
    assert!(!Store::available(&data, &p.root));
    p.forget(&data).unwrap();
    p.enable_recovery(&data, false, Some(Panes::default()))
        .unwrap();
    p.panes.as_mut().unwrap().dock = 555;
    p.flush_recovery(true).unwrap();
    let store = p.drafts.as_ref().unwrap().store.lock().unwrap();
    let raw = stored(&store.path);
    assert!(!raw.contains("original-only") && !raw.contains("id_rsa"));
    drop(store);
    drop(p);
    fs::write(root.join("main.rs"), "a🌳").unwrap();
    fs::remove_file(root.join("gone.txt")).unwrap();
    fs::remove_file(root.join("skip.txt")).unwrap();
    fs::hard_link(root.join("id_rsa"), root.join("skip.txt")).unwrap();
    let mut q = Project::open(&root).unwrap();
    assert!(
        q.enable_recovery(&data, false, Some(Panes::default()))
            .is_err()
    );
    assert!(q.tabs.is_empty());
    q.enable_recovery(&data, true, Some(Panes::default()))
        .unwrap();
    assert_eq!(q.tabs, ["plan.md", "main.rs", "notes.txt"]);
    assert_eq!(q.active.as_deref(), Some("main.rs"));
    assert_eq!(q.current().unwrap().text, "a🌳");
    assert_eq!(q.positions["main.rs"], 3);
    assert_eq!(q.panes.unwrap().dock, 555);
    assert!(!q.dirty() && !q.work.busy());
    q.forget(&data).unwrap();
    assert!(q.panes.is_none() && !Store::available(&data, &q.root));
}

#[test]
fn workspace_preserves_dirt_and_respects_draft_only_choice_and_expiry() {
    let (root, data) = (fixture(), fixture());
    for name in ["b", "a"] {
        fs::write(root.join(name), "disk").unwrap();
    }
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, Some(Panes::default()))
        .unwrap();
    p.select("b").unwrap();
    p.edit("dirty".into());
    p.select("a").unwrap();
    p.flush_recovery(true).unwrap();
    drop(p);
    let mut q = Project::open(&root).unwrap();
    q.enable_recovery(&data, true, Some(Panes::default()))
        .unwrap();
    assert_eq!(q.tabs, ["b", "a"]);
    assert_eq!(q.buffers["b"].text, "dirty");
    assert_eq!(q.active.as_deref(), Some("a"));
    drop(q);
    let mut r = Project::open(&root).unwrap();
    r.enable_recovery(&data, true, None).unwrap();
    assert_eq!(r.tabs, ["b"]);
    assert!(r.panes.is_none());
    drop(r);
    let s = Store::open(&data, &root.canonicalize().unwrap(), now() + TTL + 1).unwrap();
    assert!(!s.path.exists());
}

#[test]
fn malformed_layout_never_opens_paths_or_suppresses_valid_prompts() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, Some(Panes::default()))
        .unwrap();
    p.chat_mut().note = "keep me".into();
    p.flush_recovery(true).unwrap();
    let path = p
        .drafts
        .as_ref()
        .unwrap()
        .store
        .lock()
        .unwrap()
        .path
        .clone();
    drop(p);
    let mut doc: Value = serde_json::from_str(&stored(&path)).unwrap();
    doc["layout"]["state"]["tabs"] = json!([["../other", 0]]);
    store(&path, &doc.to_string());
    let mut q = Project::open(&root).unwrap();
    assert_eq!(
        q.enable_recovery(&data, true, Some(Panes::default()))
            .unwrap(),
        1
    );
    assert!(q.tabs.is_empty());
    assert_eq!(q.chat().note, "keep me");
}

#[test]
fn failed_flush_still_rejects_a_worker_with_discarded_text() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, None).unwrap();
    p.chat_mut().note = "saved".into();
    p.flush_recovery(false).unwrap();
    let store = p.drafts.as_ref().unwrap().store.clone();
    let path = store.lock().unwrap().path.clone();
    let saved = fs::read(&path).unwrap();

    p.chat_mut().note = "discarded".into();
    let late = Batch::collect(&p);
    p.chat_mut().clear_draft();
    p.chat_mut().note = "replacement".into();
    // Occupy the staging name after opening the store. Opening cleans it up.
    let pending = path.with_file_name("pending");
    fs::write(&pending, "").unwrap();
    assert!(p.flush_recovery(false).is_err());
    fs::remove_file(pending).unwrap();
    {
        let mut store = store.lock().unwrap();
        assert!(!store.accepts(&late), "the discarded worker was admitted");
        assert!(store.update(late, now()).is_err());
        assert_eq!(store.entries["p:0"].0.text, "saved");
    }
    assert_eq!(fs::read(&path).unwrap(), saved);
    assert_eq!(p.flush_recovery(false).unwrap(), 0);
    let retried: Value = serde_json::from_str(&stored(&path)).unwrap();
    assert_eq!(retried["edits"]["p:0"]["text"], "replacement");
}

#[test]
fn pending_worker_cannot_restore_an_older_draft_after_flush_or_a_layout_round_trip() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&data, false, None).unwrap();
    p.chat_mut().note = "old".into();
    let delayed = Batch::collect(&p);
    p.chat_mut().note = "new".into();
    assert_eq!(p.flush_recovery(false).unwrap(), 0);
    let accepts = |p: &Project, batch: &Batch| {
        p.drafts
            .as_ref()
            .unwrap()
            .store
            .lock()
            .unwrap()
            .accepts(batch)
    };
    assert!(
        !accepts(&p, &delayed),
        "a late worker could undo the final save"
    );
    {
        let mut store = p.drafts.as_ref().unwrap().store.lock().unwrap();
        assert!(store.update(delayed, now()).is_err());
        assert_eq!(store.entries["p:0"].0.text, "new");
    }
    let before = Batch::collect(&p);
    p.set_layout(Some(Panes::default())).unwrap();
    p.chat_mut().note.clear();
    p.set_layout(None).unwrap();
    assert!(
        !accepts(&p, &before),
        "a late worker could bring back cleared text"
    );
    assert!(accepts(&p, &Batch::collect(&p)));
}

#[test]
fn switching_recovery_modes_preserves_drafts_and_rejects_late_layout_copies() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.chat_mut().note = "unsent".into();
    p.enable_recovery(&data, false, None).unwrap();
    p.set_layout(Some(Panes::default())).unwrap();
    let stale = Batch::collect(&p);
    let path = p
        .drafts
        .as_ref()
        .unwrap()
        .store
        .lock()
        .unwrap()
        .path
        .clone();
    assert!(stored(&path).contains("README.md"));
    p.set_layout(None).unwrap();
    let store = p.drafts.as_ref().unwrap().store.lock().unwrap();
    assert!(!store.accepts(&stale));
    assert!(store.accepts(&Batch::collect(&p)));
    store.unchanged().unwrap();
    let raw = stored(&path);
    assert!(raw.contains("unsent") && !raw.contains("README.md"));
}

#[test]
fn layout_retains_the_active_tab_in_a_bounded_set_and_expires_while_idle() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    for i in 0..20 {
        let name = format!("note-{i}.txt");
        fs::write(root.join(&name), "text").unwrap();
        p.select(&name).unwrap();
    }
    p.select("note-0.txt").unwrap();
    p.panes = Some(Panes::default());
    let mut store = Store::open(&data, &p.root, 12).unwrap();
    store.save(&p, 12).unwrap();
    let doc: Value = serde_json::from_str(&stored(&store.path)).unwrap();
    let tabs = doc["layout"]["state"]["tabs"].as_array().unwrap();
    assert_eq!(tabs.len(), 16);
    assert_eq!(tabs.first().unwrap()[0], "note-0.txt");
    assert_eq!(tabs.last().unwrap()[0], "note-19.txt");
    store.save(&p, 12 + TTL).unwrap();
    store.save(&p, 13 + TTL).unwrap();
    assert!(!store.path.exists());
    p.positions.insert("note-0.txt".into(), 2);
    store.save(&p, 14 + TTL).unwrap();
    assert!(store.path.exists());
}

pub(super) fn history_row(name: &str) -> crate::saved::Saved {
    crate::saved::Saved {
        id: name.into(),
        key: fingerprint(name.as_bytes()),
        title: "private prompt".into(),
        turns: 1,
        state: "ready",
        modified: String::new(),
    }
}

#[test]
fn organization_never_keeps_generated_names_drafts_or_session_ids() {
    let (root, base, other) = (fixture(), fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    let i = p.restore(history_row("identity"), vec![]);
    p.choose_chat(i);
    p.chat_mut().pinned = true;
    p.chat_mut().note = "draft contents".into();
    let other_chat = p.restore(history_row("untouched"), vec![]);
    p.remember_chat(&base, other_chat, 9).unwrap();
    assert!(!base.join("desktop").exists(), "stored without a choice");
    p.remember_chat(&base, i, 10).unwrap();
    let path = CHAT_FILE.path(&base, &p.root);
    let raw = stored(&path);
    for hidden in ["identity", "private prompt", "draft contents"] {
        assert!(!raw.contains(hidden));
    }
    assert!(raw.contains(&fingerprint(b"identity")));
    assert!(!Store::available(&base, &p.root));
    assert!(p.drafts.is_none());
    let mut second = Project::open(&root).unwrap();
    let seen = second.restore(history_row("identity"), vec![]);
    second.work.chats[seen].pinned = true;
    assert!(second.remember_chat(&base, seen, 10).is_err());
    assert!(second.remove(&base).is_err());
    assert!(path.exists());
    p.chat_mut().custom_title = "Custom 山".into();
    p.remember_chat(&base, i, 11).unwrap();
    p.new_chat();
    p.chat_mut().custom_title = "unsaved chat".into();
    p.remember_chat(&base, p.selected, 12).unwrap();
    assert!(!stored(&path).contains("unsaved chat"));
    drop(p);
    let mut different = Project::open(&other).unwrap();
    different.open_organization(&base, 12).unwrap();
    assert!(different.organization.is_none());
    let mut second = Project::open(&root).unwrap();
    second.open_organization(&base, 12).unwrap();
    assert!(second.catalog.is_none() && second.organized.is_empty());
    let i = second.restore(history_row("identity"), vec![]);
    second.choose_chat(i);
    assert_eq!(second.chat().label(), "Custom 山");
    assert!(second.chat().pinned && second.chat().custom_title == "Custom 山");
    second.enable_recovery(&base, false, None).unwrap();
    second.forget(&base).unwrap();
    assert!(path.exists());
    second.remove(&base).unwrap();
    assert!(!path.exists());
}

// Writes the choices that earlier windows left for a project.
pub(super) fn earlier_choices(root: &Path, base: &Path, updated: u64, rows: Vec<(String, Value)>) {
    let mut p = Project::open(root).unwrap();
    let i = p.restore(history_row("first"), vec![]);
    p.work.chats[i].pinned = true;
    p.remember_chat(base, i, 1).unwrap();
    let path = CHAT_FILE.path(base, &p.root);
    drop(p);
    let mut doc: Value = serde_json::from_str(&stored(&path)).unwrap();
    doc["updated"] = updated.into();
    let rows = rows
        .into_iter()
        .map(|(id, row)| (fingerprint(id.as_bytes()), row));
    doc["chats"] = Value::Object(rows.collect());
    store(&path, &doc.to_string());
}

pub(super) fn choice(
    id: impl Into<String>,
    title: &str,
    pinned: bool,
    changed: u64,
) -> (String, Value) {
    let row = json!({"pinned":pinned,"archived":!pinned,"title":title,"changed":changed});
    (id.into(), row)
}

#[test]
fn names_and_pins_stay_when_a_list_lacks_their_chat() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    for id in ["kept", "missing"] {
        let i = p.restore(history_row(id), vec![]);
        p.work.chats[i].pinned = true;
        p.remember_chat(&base, i, 10).unwrap();
    }
    drop(p);
    let mut p = Project::open(&root).unwrap();
    let now = 5 * TTL;
    p.open_organization(&base, now).unwrap();
    let asked = p.organized_keys();
    assert_eq!(asked.len(), 2, "a pin expired");
    p.found_chats(&asked, vec![history_row("kept")]);
    p.found_chats(&asked, vec![]);
    assert_eq!(p.organized_keys(), asked);
    drop(p);
    let mut p = Project::open(&root).unwrap();
    p.open_organization(&base, now).unwrap();
    assert_eq!(p.organized_keys(), asked);
}

#[test]
fn every_choice_is_kept_beyond_one_request_for_chats() {
    let (root, base) = (fixture(), fixture());
    let rows = (0..MAX_COUNT).map(|n| choice(format!("old-{n}"), "", n % 2 == 0, 10));
    earlier_choices(&root, &base, 10, rows.collect());
    let mut p = Project::open(&root).unwrap();
    p.open_organization(&base, 20).unwrap();
    let i = p.restore(history_row("extra"), vec![]);
    p.work.chats[i].archived = true;
    p.remember_chat(&base, i, 21).unwrap();
    drop(p);
    let mut p = Project::open(&root).unwrap();
    p.open_organization(&base, 22).unwrap();
    assert_eq!(p.organized_keys().len(), MAX_COUNT + 1);
}

#[test]
fn a_later_time_in_the_list_of_choices_counts_as_now() {
    let (root, base) = (fixture(), fixture());
    let rows = vec![choice("tide", "Lagoon", true, 101)];
    earlier_choices(&root, &base, 101, rows);
    let mut p = Project::open(&root).unwrap();
    p.open_organization(&base, 100).unwrap();
    let i = p.restore(history_row("tide"), vec![]);
    assert_eq!(p.work.chats[i].custom_title, "Lagoon");
    p.work.chats[i].custom_title = "Reef".into();
    // The clock moves back while the window is open.
    p.remember_chat(&base, i, 40).unwrap();
    drop(p);
    let mut p = Project::open(&root).unwrap();
    p.open_organization(&base, 30).unwrap();
    let i = p.restore(history_row("tide"), vec![]);
    assert_eq!(p.work.chats[i].custom_title, "Reef");
}

#[test]
fn organization_refuses_unrecognized_or_modified_files() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    let i = p.restore(history_row("new"), vec![]);
    p.choose_chat(i);
    p.chat_mut().pinned = true;
    p.chat_mut().custom_title = "Bearer example".into();
    assert!(p.remember_chat(&base, i, 12).unwrap());
    let path = CHAT_FILE.path(&base, &p.root);
    assert!(!stored(&path).contains("Bearer"));
    fs::write(&path, b"not a settings file").unwrap();
    let i = p.restore(history_row("old"), vec![]);
    p.work.chats[i].archived = true;
    assert!(p.remember_chat(&base, i, 71).is_err());
    drop(p);
    let mut p = Project::open(&root).unwrap();
    assert!(p.open_organization(&base, 80).is_err());
    p.organization_unavailable = true;
    let i = p.restore(history_row("old"), vec![]);
    p.work.chats[i].archived = true;
    assert!(p.remember_chat(&base, i, 80).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"not a settings file");
    p.forget_organization(&base).unwrap();
    assert!(!path.exists());
    // What was deleted stays deleted when another chat is named.
    p.work.chats[i].pinned = true;
    let next = p.restore(history_row("next"), vec![]);
    p.work.chats[next].pinned = true;
    p.remember_chat(&base, next, 90).unwrap();
    assert_eq!(p.organized_keys(), [fingerprint(b"next")]);
}

#[test]
fn remembered_chats_stay_visible_across_pages_without_duplicates_or_archives() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    for id in ["first", "old", "archived"] {
        let i = p.restore(history_row(id), vec![]);
        let c = &mut p.work.chats[i];
        c.pinned = true;
        c.archived = id == "archived";
        c.custom_title = format!("Lagoon {id}");
        p.remember_chat(&base, i, 11).unwrap();
    }
    drop(p);
    let mut p = Project::open(&root).unwrap();
    p.open_organization(&base, 12).unwrap();
    assert!(p.visible_saved("", false).is_empty());
    p.organized = ["first", "old", "archived"].map(history_row).to_vec();
    let rows = p.visible_saved("", false);
    assert_eq!(
        rows.iter().map(|s| p.saved_label(s)).collect::<Vec<_>>(),
        ["Lagoon first", "Lagoon old"]
    );
    assert_eq!(p.visible_saved("lagoon old", false).len(), 1);
    let i = p.restore(history_row("first"), vec![]);
    p.choose_chat(i);
    assert_eq!(p.visible_saved("", false).len(), 1);
    p.forget_organization(&base).unwrap();
    assert!(p.visible_saved("", false).is_empty());
    assert!(p.chat().pinned);
}

#[test]
fn organization_preflight_keeps_draft_copies_if_settings_changed() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    let i = p.restore(history_row("first"), vec![]);
    p.work.chats[i].pinned = true;
    p.remember_chat(&base, i, 10).unwrap();
    p.enable_recovery(&base, false, None).unwrap();
    p.chat_mut().note = "unsent example".into();
    p.flush_recovery(false).unwrap();
    let draft = DRAFT_FILE.path(&base, &p.root);
    let before = fs::read(&draft).unwrap();
    fs::write(
        CHAT_FILE.path(&base, &p.root),
        b"changed outside the window",
    )
    .unwrap();
    assert!(p.remove(&base).is_err());
    assert_eq!(fs::read(draft).unwrap(), before);
    assert!(p.drafts.is_some() && p.organization.is_some());
}

#[test]
fn a_choice_waits_until_its_chat_has_an_id() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.chat_mut().pinned = true;
    p.remember_chat(&base, 0, 9).unwrap();
    assert!(p.chat().remember_pending);
    assert!(p.organized_keys().is_empty() && !base.join("desktop").exists());
    p.chat_mut().agent.session = Some("assigned".into());
    p.remember_chat(&base, 0, 11).unwrap();
    assert!(!p.chat().remember_pending);
    assert_eq!(p.organized_keys(), [fingerprint(b"assigned")]);
}

#[test]
fn a_full_list_of_choices_drops_missing_and_then_archived_chats() {
    const CAP: usize = 1024;
    let (root, base) = (fixture(), fixture());
    // The longest names that fit, so the file limit has to fit them too.
    let name = "\u{1f30a}".repeat(80);
    let rows = (0..CAP - 4)
        .map(|n| choice(format!("named-{n}"), &name, n % 2 == 0, 5))
        .chain([
            choice("gone", "Tide", true, 9),
            choice("archived first", "", false, 7),
            choice("archived later", "", false, 8),
            choice("pinned", "", true, 6),
        ]);
    earlier_choices(&root, &base, 10, rows.collect());
    let mut p = Project::open(&root).unwrap();
    p.open_organization(&base, 20).unwrap();
    let asked = p.wanted_chats();
    assert_eq!(asked.len(), CAP);
    let gone = fingerprint(b"gone");
    let found = asked.iter().filter(|key| **key != gone);
    let found = found.map(|key| crate::saved::Saved {
        key: key.clone(),
        ..history_row(key)
    });
    p.found_chats(&asked, found.collect());
    let remember = |p: &mut Project, id: &str| {
        let i = p.restore(history_row(id), vec![]);
        p.work.chats[i].custom_title = format!("New {id}");
        p.remember_chat(&base, i, 21)
    };
    for (id, dropped) in [
        ("one", "gone"),
        ("two", "archived first"),
        ("three", "archived later"),
    ] {
        let before = p.organized_keys();
        assert!(before.contains(&fingerprint(dropped.as_bytes())));
        remember(&mut p, id).unwrap();
        let mut after = p.organized_keys();
        assert_eq!(after.len(), CAP);
        after.retain(|key| !before.contains(key));
        assert_eq!(after, [fingerprint(id.as_bytes())]);
        assert!(
            !p.organized_keys()
                .contains(&fingerprint(dropped.as_bytes()))
        );
    }
    // Everything left has a name or a pin, so a new choice has to wait.
    let path = CHAT_FILE.path(&base, &p.root);
    let before = fs::read(&path).unwrap();
    assert!(remember(&mut p, "four").is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    remember(&mut p, "one").unwrap();
    let i = p.restore(history_row("pinned"), vec![]);
    p.work.chats[i].pinned = false;
    p.remember_chat(&base, i, 22).unwrap();
    remember(&mut p, "four").unwrap();
    drop(p);
    let mut p = Project::open(&root).unwrap();
    p.open_organization(&base, 30).unwrap();
    assert_eq!(p.organized_keys().len(), CAP);
}

#[test]
fn recovery_keeps_an_open_buffer_that_is_the_last_copy_of_a_missing_file() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&base, false, None).unwrap();
    p.select("README.md").unwrap();
    p.edit("draft".into());
    p.flush_recovery(true).unwrap();
    drop(p);
    let mut p = Project::open(&root).unwrap();
    p.select("README.md").unwrap();
    p.select("src/clock.rs").unwrap();
    fs::remove_file(root.join("README.md")).unwrap();
    // Nothing has looked at the disk since, so the buffer still seems clean.
    assert!(!p.dirty());
    assert!(p.enable_recovery(&base, true, None).is_err());
    assert_eq!(p.buffers["README.md"].text, "read me");
    assert_eq!(p.active.as_deref(), Some("src/clock.rs"));
    assert!(p.drafts.is_none());
    p.select("README.md").unwrap();
    assert!(p.close_file().is_err());
    p.discard_unavailable().unwrap();
    assert_eq!(p.enable_recovery(&base, true, None).unwrap(), 1);
    assert_eq!(p.buffers["README.md"].text, "draft");
}

#[test]
fn a_draft_already_saved_to_disk_recovers_without_a_conflict() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&base, false, None).unwrap();
    p.select("README.md").unwrap();
    p.edit("mine".into());
    p.flush_recovery(false).unwrap();
    // The process ends after a save and before the next recovery check.
    p.save().unwrap();
    drop(p);
    let mut p = Project::open(&root).unwrap();
    assert_eq!(p.enable_recovery(&base, true, None).unwrap(), 1);
    let b = p.current().unwrap();
    assert!(b.text == "mine" && b.conflict.is_none() && !b.dirty());
    p.edit("mine, continued".into());
    p.save().unwrap();
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "mine, continued"
    );
    assert_eq!(p.flush_recovery(false).unwrap(), 0);
    assert!(!Store::available(&base, &p.root));
}

#[test]
fn a_cursor_past_the_file_limit_does_not_discard_the_saved_layout() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&base, false, Some(Panes::default()))
        .unwrap();
    p.select("src/clock.rs").unwrap();
    p.select("README.md").unwrap();
    p.edit("n".repeat(1024 * 1024 + 1));
    p.positions.insert("README.md".into(), 1024 * 1024 + 1);
    p.panes.as_mut().unwrap().dock = 555;
    assert_eq!(p.flush_recovery(true).unwrap(), 1);
    drop(p);
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&base, true, Some(Panes::default()))
        .unwrap();
    assert_eq!(p.tabs, ["src/clock.rs", "README.md"]);
    assert_eq!(p.active.as_deref(), Some("README.md"));
    assert_eq!(p.positions["README.md"], "read me".len());
    assert_eq!(p.panes.unwrap().dock, 555);
}

#[test]
fn a_recovered_draft_brings_back_its_own_cursor_and_leaves_other_tabs_alone() {
    let (root, base) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_recovery(&base, false, Some(Panes::default()))
        .unwrap();
    p.select("src/clock.rs").unwrap();
    p.positions.insert("src/clock.rs".into(), 5);
    p.select("README.md").unwrap();
    p.edit("a longer draft".into());
    p.positions.insert("README.md".into(), 12);
    p.flush_recovery(true).unwrap();
    drop(p);
    let mut p = Project::open(&root).unwrap();
    for (name, at) in [("src/clock.rs", 3), ("README.md", 2)] {
        p.select(name).unwrap();
        p.positions.insert(name.into(), at);
    }
    p.enable_recovery(&base, true, Some(Panes::default()))
        .unwrap();
    assert_eq!(p.current().unwrap().text, "a longer draft");
    assert_eq!(p.positions["README.md"], 12);
    assert_eq!(p.positions["src/clock.rs"], 3);
}

#[test]
#[ignore = "requires locally built engine"]
fn an_agents_change_while_the_project_was_closed_loses_neither_version() {
    use crate::{
        agent::tests::alone_turn,
        meanwhile::Returned,
        project::{Chat, Conflict},
    };
    use std::time::{Duration, Instant};
    // The change is made with Axio closed, or by a launch that does not have
    // the project open. Neither can see the unsaved edits.
    for closed in [true, false] {
        let (root, base) = (fixture(), fixture());
        let mut p = Project::open(&root).unwrap();
        p.enable_recovery(&base, false, None).unwrap();
        p.select("README.md").unwrap();
        p.edit("mine".into());
        assert_eq!(p.flush_recovery(true).unwrap(), 0);
        drop(p);
        let calls = serde_json::json!([
            {"tool_call":{"id":"r","name":"read_file","arguments":{"path":"README.md"}}},
            {"tool_call":{"id":"w","name":"write_file","arguments":{"path":"README.md","content":"agent"}}}
        ]);
        let mut agent = alone_turn(&root, &base, calls, &[]);
        agent.keep().unwrap();
        agent.leave();
        let turn = fs::read_dir(base.join("runs")).unwrap().next().unwrap();
        let turn = turn.unwrap().path();
        let mut next = Chat::default();
        if !closed {
            next.agent.attach(&turn).unwrap();
        }
        let mut away = Returned {
            root: root.to_path_buf(),
            linked: None,
            chat: next,
        };
        let on_disk = || fs::read_to_string(root.join("README.md")).unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while on_disk() != "agent" {
            assert!(Instant::now() < end, "nothing was changed");
            away.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        // Closing again without a choice keeps the conflict for next time.
        for _ in 0..2 {
            let mut p = Project::open(&root).unwrap();
            assert_eq!(p.enable_recovery(&base, true, None).unwrap(), 1);
            let b = p.current().unwrap();
            assert_eq!(b.text, "mine");
            assert!(b.dirty() && b.conflict == Some(Conflict::Changed("agent".into())));
            assert!(p.has_pending_edit(&root.join("README.md")));
            assert!(p.save().is_err() && p.save_all().is_err());
            assert_eq!(on_disk(), "agent");
            assert_eq!(p.flush_recovery(true).unwrap(), 0);
        }
        // Until the turn ends, the engine still writes to the folders.
        if closed {
            away.chat.agent.attach(&turn).unwrap();
        }
        while away.chat.agent.running() {
            assert!(Instant::now() < end, "the turn did not end");
            away.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
