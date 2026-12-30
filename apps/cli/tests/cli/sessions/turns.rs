//! Which turn each part of a page is from: the name of the turn's folder,
//! which the record of its prompt holds.

use super::*;

const ONE: &str = "0193f1c2a7b4-9f3c5d7e1a2b4c6d";
const TWO: &str = "0193f1c2a7c9-02b4d6f8a0c1e3f5";

/// The prompt of the turn that ran in the folder `run`.
fn of_run(text: &str, run: Value) -> (&'static str, Value) {
    ("prompt", json!({"text": text, "run": run}))
}

fn stopped() -> (&'static str, Value) {
    ("interrupted", json!({"stop": "cancelled"}))
}

fn page(w: &Workspace, at: &str) -> Value {
    let page = ok(&export(w, &["chat", "--json", "--page", at]));
    serde_json::from_str(&page).unwrap()
}

/// The kind of each part of a page and the turn it names.
fn turns(page: &Value) -> Vec<(&str, Option<&str>)> {
    let parts = page["parts"].as_array().unwrap().iter();
    parts
        .map(|part| {
            let turn = part.get("turn").expect("each part says it");
            assert!(turn.is_string() || turn.is_null());
            (part["kind"].as_str().unwrap(), turn.as_str())
        })
        .collect()
}

#[test]
fn each_part_of_a_page_names_its_turn() {
    let w = Workspace::new();
    let word = ("item", json!({"type": "steer", "text": "Only the first."}));
    session(
        &w,
        "chat",
        &here(&w),
        &[
            prompt("Go on."),
            message("Before there were names."),
            of_run("Go on.", ONE.into()),
            message("Two parts."),
            word,
            message("One part."),
            stopped(),
            of_run("Go on.", TWO.into()),
        ],
        1,
    );
    assert_eq!(
        turns(&page(&w, "latest")),
        [
            ("question", None),
            ("reply", None),
            ("question", Some(ONE)),
            ("reply", Some(ONE)),
            ("question", Some(ONE)),
            ("reply", Some(ONE)),
            ("interrupted", Some(ONE)),
            ("question", Some(TWO)),
        ]
    );
}

#[test]
fn a_message_that_spans_pages_names_its_turn_on_each_of_them() {
    let w = Workspace::new();
    let long = "All the tide tables of one year.\n".repeat(9_000);
    session(
        &w,
        "chat",
        &here(&w),
        &[
            of_run("Go on.", ONE.into()),
            message("Short."),
            of_run("Go on.", TWO.into()),
            message(&long),
        ],
        1,
    );
    let last = page(&w, "latest");
    let pages = last["pages"].as_u64().unwrap();
    assert!(pages > 2, "{pages}");
    let all: Vec<Value> = (1..=pages).map(|n| page(&w, &n.to_string())).collect();
    let all: Vec<_> = all.iter().flat_map(turns).collect();
    assert_eq!(all[..2], [("question", Some(ONE)), ("reply", Some(ONE))]);
    assert_eq!(all[2], ("question", Some(TWO)));
    assert!(all[3..].iter().all(|part| *part == ("reply", Some(TWO))));
    assert!(all.len() > 5);
}

#[test]
fn a_name_that_does_not_tell_one_turn_is_left_out() {
    let w = Workspace::new();
    for wrong in [
        json!(""),
        json!("../notes"),
        json!("a b"),
        json!("a".repeat(65)),
        json!(7),
        json!([TWO]),
        // An export shows nobody a credential, whatever it stands for.
        json!("synthetic-known-credential-42"),
    ] {
        session(
            &w,
            "chat",
            &here(&w),
            &[
                of_run("One", ONE.into()),
                message("1"),
                of_run("Two", wrong.clone()),
                message("2"),
            ],
            1,
        );
        let page = page(&w, "latest");
        assert_eq!(
            turns(&page),
            [
                ("question", Some(ONE)),
                ("reply", Some(ONE)),
                ("question", None),
                ("reply", None),
            ],
            "{wrong}"
        );
        assert_eq!(page["parts"][2]["text"], "Two");
    }
    // One name for two prompts belongs to neither of them.
    session(
        &w,
        "chat",
        &here(&w),
        &[
            of_run("One", ONE.into()),
            message("1"),
            of_run("Two", TWO.into()),
            of_run("One", ONE.into()),
        ],
        1,
    );
    assert_eq!(
        turns(&page(&w, "latest")),
        [
            ("question", None),
            ("reply", None),
            ("question", Some(TWO)),
            ("question", None),
        ]
    );
}

#[test]
fn a_name_that_also_stands_on_a_left_branch_is_left_out() {
    let w = Workspace::new();
    let header = json!({"format": 1, "id": "chat", "created": 0, "workspace": here(&w)});
    let asked = |text: &str| json!({"text": text, "run": ONE});
    let log = record(0, None, "session", header)
        + &record(1, Some(0), "prompt", asked("One"))
        + &record(2, Some(0), "prompt", asked("Two"));
    write(&w, "chat", &log, 1);
    assert_eq!(turns(&page(&w, "latest")), [("question", None)]);
}

#[test]
fn a_name_that_the_end_of_its_turn_contradicts_is_left_out() {
    let w = Workspace::new();
    let agent = json!({"kind": "claude-code", "id": "claude", "name": "Claude Code"});
    let ended = |run: &str| {
        let end = json!({"run": run, "outcome": "completed", "cleanup": "complete"});
        ("turn_ended", end)
    };
    let shown = |first: &str, second: &str| {
        let records = [
            of_run("One", ONE.into()),
            message("1"),
            ended(first),
            of_run("Two", TWO.into()),
            message("2"),
            ended(second),
        ];
        chat(&w, "chat", agent.clone(), &records, 1);
        let page = page(&w, "latest");
        let named = turns(&page).into_iter().map(|(_, turn)| turn);
        named
            .map(|turn| turn.map(str::to_owned))
            .collect::<Vec<_>>()
    };
    let [one, two] = [ONE, TWO].map(|name| Some(name.to_owned()));
    assert_eq!(
        shown(ONE, TWO),
        [one.clone(), one, two.clone(), two.clone()]
    );
    assert_eq!(shown("elsewhere", TWO), [None, None, two.clone(), two]);
    // Nobody can tell which of the two the second one is.
    assert_eq!(shown(TWO, TWO), [None, None, None, None]);
}

#[test]
fn the_end_of_a_turn_belongs_to_the_question_that_it_follows() {
    let w = Workspace::new();
    let agent = json!({"kind": "claude-code", "id": "claude", "name": "Claude Code"});
    let asked = |text: &str, run: &str| json!({"text": text, "run": run});
    let ended = |run: &str| json!({"run": run, "outcome": "completed", "cleanup": "complete"});
    // The branch that was left stands between the question and its end.
    let shown = |end: &str| {
        let header =
            json!({"format": 2, "id": "chat", "created": 0, "workspace": here(&w), "agent": agent});
        let log = record(0, None, "session", header)
            + &record(1, Some(0), "prompt", asked("One", ONE))
            + &record(2, Some(0), "prompt", asked("Two", TWO))
            + &record(3, Some(1), "turn_ended", ended(end));
        write(&w, "chat", &log, 1);
        let page = page(&w, "latest");
        assert_eq!(page["parts"][0]["text"], "One");
        assert_eq!(turns(&page).len(), 1);
        turns(&page)[0].1.map(str::to_owned)
    };
    assert_eq!(shown(TWO), None);
    assert_eq!(shown(ONE).as_deref(), Some(ONE));
}

#[test]
fn only_the_pages_of_a_chat_that_has_names_show_them() {
    let w = Workspace::new();
    let chat = |records: &[(&str, Value)]| session(&w, "chat", &here(&w), records, 1);
    chat(&[prompt("Go on."), message("Done.")]);
    let before = page(&w, "latest");
    assert_eq!(
        before["parts"],
        json!([{"kind": "question", "text": "Go on."}, {"kind": "reply", "text": "Done."}])
    );
    let people = |w: &Workspace| {
        [&["chat"][..], &["chat", "--full"], &["chat", "--json"]].map(|args| ok(&export(w, args)))
    };
    let shown = people(&w);
    // A name that is null is none, and no damage.
    chat(&[of_run("Go on.", Value::Null), message("Done.")]);
    assert_eq!(page(&w, "latest")["parts"], before["parts"]);

    chat(&[of_run("Go on.", ONE.into()), message("Done.")]);
    let after = page(&w, "latest");
    assert_eq!(after["version"], 1);
    // A page that was read before still fits the chat.
    assert_eq!(after["snapshot"], before["snapshot"]);
    // What people read has none of it.
    assert_eq!(people(&w), shown);
    let listed = ok(&run(&w, &["sessions", "--json", "--search", "Go on"]));
    assert!(!listed.contains(ONE), "{listed}");
}
