use super::*;
use crate::{project::fixture, saved::page};

#[cfg(unix)]
#[test]
fn opening_with_two_thousand_saved_chats_leaves_reading_to_the_worker() {
    use std::{fs, os::unix::fs::PermissionsExt, time::Instant};

    let folder = fixture();
    let data = fixture();
    let rows = (0..2000)
        .map(|i| format!(r#"{{"id":"chat-{i}","turns":1,"state":"ready"}}"#))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(data.join("rows"), rows).unwrap();
    let exe = data.join("engine");
    fs::write(
        &exe,
        r#"#!/bin/sh
[ "$*" = "sessions --json --limit 51 --offset 0" ] || exit 1
: > read-started
/usr/bin/head -n 51 "${0%/*}/rows"
"#,
    )
    .unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();

    let start = Instant::now();
    let mut projects = [Project::default(), Project::open(&folder).unwrap()];
    let job = Listing::begin(&mut projects, 1).unwrap();
    let elapsed = start.elapsed();
    eprintln!("Opened with 2,000 saved chats in {elapsed:?}");
    assert!(!folder.join("read-started").exists());
    assert!(projects[1].history.catalog.is_none() && !projects[1].history.loading);
    assert!(Listing::begin(&mut projects, 1).is_none());
    let worker = std::thread::spawn(move || job.read(Some(&exe)));
    let p = &mut projects[1];
    p.new_chat();
    p.chat_mut().note = "still typing".into();
    let selected = p.selected;
    worker.join().unwrap().apply(p);
    assert!(folder.join("read-started").exists());
    assert_eq!(p.selected, selected);
    assert_eq!(p.chat().note, "still typing");
    assert!(p.chat().agent.session.is_none());
    assert_eq!(p.visible_saved("", false).len(), 50);
    assert!(p.history.catalog.as_ref().unwrap().paged());
    assert!(Listing::begin(&mut projects, 1).is_none());
}

#[test]
fn only_open_expanded_projects_read_and_late_answers_are_discarded() {
    let folder = fixture();
    let mut projects = [
        Project::default(),
        Project::open(&folder).unwrap(),
        Project::default(),
    ];
    assert!(Listing::begin(&mut projects, 0).is_none());
    assert!(Listing::begin(&mut projects, 2).is_none());
    projects[1].collapsed = true;
    assert!(Listing::begin(&mut projects, 1).is_none());
    projects[1].collapsed = false;
    let old = Listing::begin(&mut projects, 1).unwrap();
    projects[1] = Project::open(&folder).unwrap();
    let new = Listing::begin(&mut projects, 1).unwrap();
    old.read(None).apply(&mut projects[1]);
    assert!(projects[1].history.listing.is_some());
    assert!(!projects[1].history.retry);
    new.read(None).apply(&mut projects[1]);
    assert!(projects[1].history.retry);
    assert!(
        Listing::begin(&mut projects, 1).is_none(),
        "wait for Try again"
    );
}

#[test]
fn a_damaged_chat_and_a_failed_pin_lookup_leave_the_other_chats_visible() {
    let folder = fixture();
    let mut projects = [Project::default(), Project::open(&folder).unwrap()];
    let job = Listing::begin(&mut projects, 1).unwrap();
    let rows = r#"{"id":"one","state":"ready","turns":1}
{"id":"two","state":"damaged","turns":0}
{"id":"three","state":"ready","turns":2}"#;
    let p = &mut projects[1];
    Found {
        job,
        page: page(rows, 0, None).ok(),
        organized: None,
    }
    .apply(p);
    let ids: Vec<_> = p
        .visible_saved("", false)
        .iter()
        .map(|row| row.id.as_str())
        .collect();
    assert_eq!(ids, ["one", "two", "three"]);
    assert!(p.history.retry);
}

#[test]
fn only_a_failed_read_offers_another_try() {
    let folder = fixture();
    let mut projects = [Project::default(), Project::open(&folder).unwrap()];
    let job = Listing::begin(&mut projects, 1).unwrap();
    let p = &mut projects[1];
    assert!(!p.history.offer_retry());
    job.read(None).apply(p);
    assert!(p.history.offer_retry());
    p.history.loading = true;
    assert!(!p.history.offer_retry());
    p.history.loading = false;
    p.history.listed(page("", 0, None).unwrap());
    assert!(!p.history.offer_retry());
}

#[test]
fn folding_cancels_a_read_and_unfolding_can_start_one() {
    let folder = fixture();
    let mut projects = [Project::default(), Project::open(&folder).unwrap()];
    let first = Listing::begin(&mut projects, 1).unwrap();
    projects[1].collapsed = true;
    assert!(Listing::begin(&mut projects, 1).is_none());
    assert!(first.cancel.load(Ordering::Relaxed));
    projects[1].collapsed = false;
    let again = Listing::begin(&mut projects, 1).unwrap();
    first.read(None).apply(&mut projects[1]);
    assert!(!again.cancel.load(Ordering::Relaxed));
}

#[test]
fn an_older_listing_cannot_bring_back_a_removed_chat() {
    let folder = fixture();
    let mut projects = [Project::default(), Project::open(&folder).unwrap()];
    let job = Listing::begin(&mut projects, 1).unwrap();
    let p = &mut projects[1];
    p.history.invalidate_page();
    Found {
        job,
        page: page(r#"{"id":"gone","state":"ready","turns":1}"#, 0, None).ok(),
        organized: Some(vec![]),
    }
    .apply(p);
    assert!(p.visible_saved("", false).is_empty());
    assert!(p.history.offer_retry());
}

#[cfg(unix)]
#[test]
fn a_fold_during_the_pin_lookup_skips_later_batches() {
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        thread,
        time::{Duration, Instant},
    };

    let folder = fixture();
    let data = fixture();
    let exe = data.join("engine");
    fs::write(
        &exe,
        r#"#!/bin/sh
[ "$3" = --select-stdin ] || exit 0
/bin/cat >/dev/null
echo read >> batches
while [ ! -f folded ]; do /bin/sleep 0.01; done
"#,
    )
    .unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
    let mut projects = [Project::default(), Project::open(&folder).unwrap()];
    let mut job = Listing::begin(&mut projects, 1).unwrap();
    job.keys = (0_u32..256)
        .map(|n| crate::drafts::fingerprint(&n.to_be_bytes()))
        .collect();
    let work = thread::spawn(move || job.read(Some(&exe)));
    let start = Instant::now();
    while !folder.join("batches").exists() && start.elapsed() < Duration::from_secs(10) {
        thread::sleep(Duration::from_millis(5));
    }
    projects[1].collapsed = true;
    assert!(Listing::begin(&mut projects, 1).is_none());
    fs::write(folder.join("folded"), "").unwrap();
    assert!(!work.join().unwrap().apply(&mut projects[1]));
    assert_eq!(
        fs::read_to_string(folder.join("batches")).unwrap(),
        "read\n"
    );
}

#[test]
fn deleting_one_of_fifty_one_chats_reads_again_only_after_the_outcome() {
    let root = fixture();
    for (in_flight, kept) in [(false, false), (false, true), (true, false), (true, true)] {
        let rows = |count| {
            let lines = (0..count)
                .map(|n| format!(r#"{{"id":"chat-{n}","turns":1,"state":"ready"}}"#))
                .collect::<Vec<_>>()
                .join("\n");
            page(&lines, 0, None).unwrap()
        };
        let mut projects = [Project::default(), Project::open(&root).unwrap()];
        let original = Listing::begin(&mut projects, 1).unwrap();
        if !in_flight {
            projects[1].history.listed(rows(51));
            assert_eq!(projects[1].visible_saved("", false).len(), 50);
        }
        projects[1].history.invalidate_page();
        projects[1].history.loading = true;
        assert!(Listing::begin(&mut projects, 1).is_none());
        assert!(!original.read(None).apply(&mut projects[1]));
        if !kept {
            projects[1].history.invalidate_page();
        }
        projects[1].history.deletion_finished();
        let job = Listing::begin(&mut projects, 1).expect("read the changed page");
        Found {
            job,
            page: Some(rows(if kept { 51 } else { 50 })),
            organized: Some(vec![]),
        }
        .apply(&mut projects[1]);
        assert_eq!(projects[1].visible_saved("", false).len(), 50);
        assert_eq!(projects[1].history.catalog.as_ref().unwrap().paged(), kept);
        assert!(!projects[1].history.offer_retry());
    }
}

#[test]
fn the_short_list_has_no_refresh_row_but_the_full_page_does() {
    let mut history = History::default();
    history.listed(page("", 0, None).unwrap());
    assert_eq!(history.list_label(false), None);
    assert_eq!(history.list_label(true), Some("Refresh history"));
}

#[test]
fn trying_again_keeps_the_same_row_while_the_list_loads() {
    let root = fixture();
    let mut projects = [Project::default(), Project::open(&root).unwrap()];
    let job = Listing::begin(&mut projects, 1).unwrap();
    job.read(None).apply(&mut projects[1]);
    let history = &mut projects[1].history;
    assert_eq!(history.list_label(false), Some("Saved chats · Try again"));
    history.loading = true;
    history.refreshing = true;
    assert_eq!(history.list_label(false), Some("Reading saved chats…"));
    history.loading = false;
    history.refreshing = false;
    assert_eq!(history.list_label(false), Some("Saved chats · Try again"));
}

#[test]
fn automatic_reads_only_show_progress_after_a_delay() {
    let root = fixture();
    let mut projects = [Project::default(), Project::open(&root).unwrap()];
    let job = Listing::begin(&mut projects, 1).unwrap();
    let history = &mut projects[1].history;
    assert_eq!(history.list_label(false), None);
    history.show_progress();
    assert_eq!(history.list_label(false), Some("Reading saved chats…"));
    job.read(None).apply(&mut projects[1]);
    assert_eq!(
        projects[1].history.list_label(false),
        Some("Saved chats · Try again")
    );
}
