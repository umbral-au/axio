use super::*;
use crate::{drafts::Left, project::fixture, saved::page, storage::now};

fn chats(days: &[usize]) -> saved::Page {
    let data = days.iter().map(|n| format!(r#"{{"id":"day-{n}","first":"Day {n}","state":"ready","turns":1,"modified":"{n:02}"}}"#)).collect::<Vec<_>>().join("\n");
    page(&data, 0, None).unwrap()
}

#[test]
fn five_recent_chats_for_a_group_in_addition_to_pins_and_those_left_open() {
    let (main, branch, data) = (fixture(), fixture(), fixture());
    let mut projects = [
        Project::default(),
        Project::open(&main).unwrap(),
        Project::open(&branch).unwrap(),
    ];
    projects[2].linked = Some(group::tests::linked(
        projects[1].root.to_str().unwrap(),
        "branch",
    ));
    let p = &mut projects[1];
    let index = p.restore(chats(&[1]).rows.pop().unwrap(), vec![]);
    p.work.chats[index].pinned = true;
    p.remember_chat(&data, index, 11).unwrap();
    p.work.chats.truncate(1);
    p.history.catalog = Some(chats(&[9, 7, 5, 3, 1]));
    let p = &mut projects[2];
    p.left.push(Left {
        key: crate::drafts::fingerprint(b"day-2"),
        state: None,
        unread: true,
        time: 1,
    });
    p.history.catalog = Some(chats(&[8, 6, 4, 2]));
    for shown in 0..=2 {
        let (rows, more) = saved_rows(&projects, 1, "", false, shown);
        let names: Vec<_> = rows.iter().map(|(_, s)| s.id.as_str()).collect();
        assert_eq!(
            names,
            [
                "day-1", "day-2", "day-9", "day-8", "day-7", "day-6", "day-5"
            ]
        );
        assert_eq!(more.as_deref(), Some("saved-2-day-4"));
    }
    let (matches, more) = saved_rows(&projects, 1, "day", false, 1);
    assert_eq!(matches.len(), 9);
    assert!(more.is_none());
    projects[1].history.full = true;
    let (all, more) = saved_rows(&projects, 1, "", false, 0);
    assert_eq!(all.len(), 9);
    assert_eq!(all[7].1.id, "day-4");
    assert!(more.is_none());
}

#[test]
fn show_more_is_absent_for_five_and_leads_to_the_sixth_when_there_is_one() {
    let root = fixture();
    let mut projects = [Project::default(), Project::open(&root).unwrap()];
    projects[1].history.catalog = Some(chats(&[5, 4, 3, 2, 1]));
    assert!(saved_rows(&projects, 1, "", false, 1).1.is_none());
    projects[1].history.catalog = Some(chats(&[6, 5, 4, 3, 2, 1]));
    let (rows, more) = saved_rows(&projects, 1, "", false, 1);
    assert_eq!(rows.len(), 5);
    assert_eq!(more.as_deref(), Some("saved-1-day-1"));
}

#[test]
fn archives_are_not_shortened_and_a_full_page_of_open_chats_still_has_older_chats() {
    let (root, data) = (fixture(), fixture());
    let mut projects = [Project::default(), Project::open(&root).unwrap()];
    let days = (0..51).rev().collect::<Vec<_>>();
    let p = &mut projects[1];
    for (n, row) in chats(&days).rows.into_iter().enumerate() {
        let index = p.restore(row, vec![]);
        if n < 7 {
            p.work.chats[index].archived = true;
            p.remember_chat(&data, index, n as u64).unwrap();
            p.work.chats.truncate(1);
        }
    }
    p.history.catalog = Some(chats(&days));
    let (archives, more) = saved_rows(&projects, 1, "", true, 1);
    assert_eq!(archives.len(), 7);
    assert!(more.is_none());
    let (rows, more) = saved_rows(&projects, 1, "", false, 1);
    assert!(rows.is_empty());
    assert_eq!(more, Some(page_row("Older chats", 1)));
}

#[test]
fn a_chat_with_waiting_follow_ups_is_in_the_short_list() {
    let (root, data) = (fixture(), fixture());
    let days = [9, 8, 7, 6, 5, 4, 3, 2, 1];
    let mut before = Project::open(&root).unwrap();
    before.enable_queues(&data, false, now()).unwrap();
    before.selected = before.restore(chats(&[1]).rows.pop().unwrap(), vec![]);
    before.chat_mut().note = "Then check the tide table".into();
    before.chat_mut().queue().unwrap();
    before.save_queues(now()).unwrap();
    drop(before);

    let mut projects = [Project::default(), Project::open(&root).unwrap()];
    let p = &mut projects[1];
    p.enable_queues(&data, true, now()).unwrap();
    p.history.catalog = Some(chats(&days));
    let (rows, more) = saved_rows(&projects, 1, "", false, 1);
    let names: Vec<_> = rows.iter().map(|(_, s)| s.id.as_str()).collect();
    assert_eq!(
        names,
        ["day-1", "day-9", "day-8", "day-7", "day-6", "day-5"]
    );
    assert_eq!(more.as_deref(), Some("saved-1-day-4"));
}
