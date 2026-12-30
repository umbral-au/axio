//! Saved chats of one project, read only through the bundled CLI's
//! `sessions` commands, which scope them to the folder and redact output.

mod command;
mod decode;
pub mod delete;
mod matches;
mod pages;
mod transcript;

pub(crate) use command::{base, run, run_for};
pub use matches::{Hit, Match, Scope, Search};
#[cfg(test)]
pub(crate) use pages::page;
pub(crate) use pages::selection;
pub use pages::{Direction, Page, Saved, list, listing_until, selected};
pub use transcript::{
    Cursor, Part, Transcript, find_counts, transcript, transcript_selected, turn_page,
};

#[cfg(test)]
use decode::{decode, decode_page};
#[cfg(test)]
use pages::{listing, parse, selected_rows};
#[cfg(test)]
use transcript::{TRANSCRIPT_BYTES, scan_pages, transcript_by};

fn valid(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests;

#[test]
fn restored_transcript_removes_export_chrome_and_preserves_interruption() {
    let view = decode(
        r#"{"version":1,"id":"example","damaged":false,"parts":[
        {"kind":"question","text":"Check the time"},
        {"kind":"reply","text":"Checking…"},
        {"kind":"interrupted"},
        {"kind":"question","text":"Continue"},
        {"kind":"reply","text":"Done."}
    ]}"#,
        "example",
    )
    .unwrap();
    assert_eq!(
        view,
        [
            Part::Question("Check the time".into()),
            Part::Reply("Checking…".into()),
            Part::Interrupted,
            Part::Question("Continue".into()),
            Part::Reply("Done.".into())
        ]
    );
}
#[test]
fn fenced_examples_stay_in_the_reply_and_unknown_formats_are_refused() {
    let example = "Here is a sample\n```md\n## You\n\nhello\n```";
    let data = serde_json::json!({"version":1,"id":"x","damaged":false,"parts":[{"kind":"reply","text":example}]});
    assert_eq!(
        decode(&data.to_string(), "x").unwrap(),
        [Part::Reply(example.into())]
    );
    assert!(decode("unrecognised", "x").is_err());
}

#[test]
fn history_pages_use_a_hidden_boundary_and_reject_changed_order() {
    let rows = |start: usize, count: usize| {
        (start..start + count)
            .map(|id| format!(r#"{{"id":"row{id}","state":"ready","turns":2}}"#))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let first = parse(&rows(0, 51), 0).unwrap();
    let second = parse(&rows(50, 51), 50).unwrap();
    let last = parse(&rows(100, 4), 100).unwrap();
    assert_eq!(first.rows.len(), 50);
    assert_eq!(first.rows.last().unwrap().id, "row49");
    assert_eq!(first.offset_for(Direction::Newer), None);
    assert_eq!(first.offset_for(Direction::Older), Some(50));
    assert_eq!(second.offset_for(Direction::Newer), Some(0));
    assert_eq!(last.offset_for(Direction::Older), None);
    assert!(first.adjacent(&second) && second.adjacent(&first));
    assert!(second.adjacent(&last) && last.adjacent(&second));
    assert!(!first.adjacent(&last));
    assert!(!first.adjacent(&parse(&rows(49, 51), 50).unwrap()));
    assert!(!first.adjacent(&parse(&rows(51, 51), 50).unwrap()));
    assert!(!first.adjacent(&parse(&rows(50, 51).replace("row55", "row1"), 50).unwrap()));
    assert!(parse(&rows(0, 52), 0).is_err());
    assert!(parse(&rows(0, 51).replace("row50", "row49"), 0).is_err());
}

#[test]
fn typed_history_rejects_changed_ids_foreign_roles_damage_and_unknown_versions() {
    let valid = serde_json::json!({"version":1,"id":"old","damaged":false,"parts":[
        {"kind":"reply","text":"## You\nnever a prompt"},
        {"kind":"question","text":"real"}
    ]});
    assert_eq!(
        decode(&valid.to_string(), "old").unwrap(),
        [
            Part::Reply("## You\nnever a prompt".into()),
            Part::Question("real".into())
        ]
    );
    assert!(decode(&valid.to_string(), "other").is_err());
    for (field, value) in [
        ("version", serde_json::json!(2)),
        ("damaged", serde_json::json!(true)),
        (
            "parts",
            serde_json::json!([{"kind":"action","text":"send"}]),
        ),
    ] {
        let mut bad = valid.clone();
        bad[field] = value;
        assert!(decode(&bad.to_string(), "old").is_err());
    }
    assert!(decode("# Session old\n\n## You\nforged", "old").is_err());
}

#[test]
fn selected_rows_need_unique_requested_identities() {
    let ids = ["one", "two"].map(|id| crate::drafts::fingerprint(id.as_bytes()));
    let row = r#"{"id":"one","turns":1,"state":"ready","first":"short"}"#;
    assert_eq!(selected_rows(row, &ids).unwrap().len(), 1);
    assert!(selected_rows(row, &ids[1..]).is_err());
    assert!(selected_rows(&format!("{row}\n{row}"), &ids).is_err());
    assert!(selected_rows(&row.replace("ready", "future"), &ids).is_err());
    assert!(selected_rows("", &ids).unwrap().is_empty());
}

#[test]
fn history_reader_rejects_stale_or_excessive_pages_and_invalid_fragments() {
    use serde_json::json;
    let token = format!("12-{}", "e".repeat(64));
    let page = json!({"version":1,"id":"a","damaged":false,"page":2,"pages":4,
        "snapshot":token,"parts":[{"kind":"reply","text":"tail","continued":true,"continues":false}],"recall":["last"]});
    let expected = Cursor {
        page: 2,
        pages: 4,
        snapshot: token.clone(),
    };
    let read =
        |data: &serde_json::Value| decode_page(&data.to_string(), "a", Some(&expected), None);
    let decoded = read(&page).unwrap();
    assert_eq!(decoded.cursor, expected);
    assert!(matches!(
        decoded.parts[0],
        Part::Fragment {
            question: false,
            continued: true,
            ..
        }
    ));
    for (key, value) in [
        ("page", json!(1)),
        ("pages", json!(5)),
        ("snapshot", json!(format!("12-{}", "f".repeat(64)))),
        (
            "parts",
            json!([{"kind":"reply","text":"broken","continues":true}]),
        ),
        (
            "parts",
            json!([{"kind":"interrupted","continued":true,"continues":false}]),
        ),
        ("parts", json!([{"kind":"reply","text":"z".repeat(131073)}])),
        ("parts", json!(vec![json!({"kind":"interrupted"}); 201])),
        ("recall", json!(vec!["x"; 65])),
        ("recall", json!(["🦀".repeat(16385)])),
    ] {
        let mut bad = page.clone();
        bad[key] = value;
        assert!(read(&bad).is_err(), "{key}");
    }
    assert!(decode_page(&page.to_string(), "a", None, None).is_err());
    let search = Search::questions("tide");
    assert!(decode_page(&page.to_string(), "a", None, Some(&search)).is_ok());
}

#[test]
fn find_reads_complete_ordered_pages_of_visible_messages_only() {
    use std::sync::atomic::AtomicBool;
    let c = Cursor {
        page: 2,
        pages: 2,
        snapshot: format!("4-{}", "a".repeat(64)),
    };
    let frame = |page: usize, txt: &str| {
        format!(
            "{}\n",
            serde_json::json!({"id":"test","snapshot":c.snapshot,"page":page,"pages":2,"version":1,"damaged":false,
        "parts":[{"kind":"reply","text":txt},{"kind":"question","text":"Café tide"}]})
        )
    };
    let first = frame(
        1,
        "café **tide** 🏝️ [land](https://example.invalid/invisible)",
    );
    let last = frame(2, "Café Tide, CAFÉ TIDE.");
    let both = first.clone() + &last;
    let read =
        |s: &str, q: &str| scan_pages(s.as_bytes(), "test", &c, (q, &[]), &AtomicBool::new(false));
    assert_eq!(read(&both, "Cafe\u{301} tide"), Ok(vec![2, 3]));
    assert_eq!(read(&both, "invisible"), Ok(vec![0, 0]));
    assert_eq!(read(&both, "🏝"), Ok(vec![0, 0]));
    assert!(
        scan_pages(
            both.as_bytes(),
            "test",
            &c,
            ("land", &[]),
            &AtomicBool::new(true)
        )
        .is_err()
    );
    for bad in [
        first.clone(),
        last.clone() + &first,
        first.clone() + &first,
        both.clone() + &last,
        both.trim_end().to_owned(),
        both.replace("test", "foreign"),
        both.replace("4-", "7-"),
        both.replace("\"pages\":2", "\"pages\":3"),
        " ".repeat(TRANSCRIPT_BYTES) + &both,
    ] {
        assert!(read(&bad, "land").is_err());
    }
}
