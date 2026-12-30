use super::super::tests::{begun, call, feed};
use super::*;
use serde_json::json;

// The turn after `before`, as far as its first step.
fn next(before: &Answer, events: &[Value]) -> Answer {
    let mut answer = Answer {
        root: before.root.clone(),
        news: before.known(),
        ..Default::default()
    };
    let start = json!({"type":"turn.started","session":"local-one","version":1});
    feed(&mut answer, &[start]);
    feed(&mut answer, events);
    feed(&mut answer, &[json!({"type":"step.started","step":1})]);
    answer
}

fn files(changed: &[&str], removed: &[&str], commands: &[&str]) -> Value {
    json!({"type":"resume.files","intact":["kept.txt"],"changed_outside":changed,
        "removed_outside":removed,"command_paths":commands,"command_incomplete":false})
}

fn shown(answer: &Answer) -> Vec<&str> {
    let named = answer.news.changed.iter();
    named.map(|file| file.name.as_str()).collect()
}

#[test]
fn a_file_that_changed_is_named_once_and_never_for_the_agents_own_command() {
    let first = begun();
    let second = next(
        &first,
        &[files(&["a.txt", "made.txt"], &["b.txt"], &["made.txt"])],
    );
    assert_eq!(shown(&second), ["a.txt", "b.txt (removed)"]);

    // The engine names them again in every turn.
    let third = next(
        &second,
        &[files(&["a.txt", "c.txt"], &["b.txt"], &["made.txt"])],
    );
    assert_eq!(shown(&third), ["c.txt"]);
    let gone = next(&third, &[files(&["c.txt"], &["a.txt", "b.txt"], &[])]);
    assert_eq!(shown(&gone), ["a.txt (removed)"]);

    // Once it was as Axio left it, or Axio wrote it again, a change is new.
    let same = next(&third, &[]);
    assert!(shown(&same).is_empty());
    assert_eq!(
        shown(&next(&same, &[files(&["a.txt"], &[], &[])])),
        ["a.txt"]
    );
    let mut wrote = next(&third, &[files(&["a.txt", "c.txt"], &[], &[])]);
    assert!(shown(&wrote).is_empty());
    feed(
        &mut wrote,
        &call(1, tool::EDIT_FILE, json!({"path":"./a.txt"})),
    );
    feed(
        &mut wrote,
        &[
            json!({"type":"item.completed","id":2,"item":{"type":"tool_result","call_id":"c1","status":"done","output":""}}),
        ],
    );
    let after = next(&wrote, &[files(&["a.txt", "c.txt"], &[], &[])]);
    assert_eq!(shown(&after), ["a.txt"]);
}

#[test]
fn a_long_list_is_counted_and_a_name_cannot_pass_for_more_than_one() {
    let many: Vec<_> = (0..13).map(|n| format!("{n:02}.txt")).collect();
    let many: Vec<_> = many.iter().map(String::as_str).collect();
    let answer = next(&begun(), &[files(&many, &[], &[])]);
    assert_eq!((answer.news.changed.len(), answer.news.more), (10, 3));
    let answer = next(&begun(), &[files(&["a\nb.txt"], &[], &[])]);
    assert_eq!(shown(&answer), ["a b.txt"]);
    // What cannot be read is no reason to give up on the turn.
    let odd = json!({"type":"resume.files","changed_outside":7,"removed_outside":[null]});
    assert!(shown(&next(&begun(), &[odd])).is_empty());
}

#[test]
fn a_turn_that_ends_early_leaves_what_is_known() {
    let known = next(&begun(), &[files(&["a.txt"], &[], &[])]);
    let failed = Answer {
        news: known.known(),
        ..Default::default()
    };
    let mut stopped = Answer {
        news: failed.known(),
        ..Default::default()
    };
    let start = json!({"type":"turn.started","session":"local-one","version":1});
    feed(&mut stopped, &[start]);
    let answer = next(&stopped, &[files(&["a.txt"], &[], &[])]);
    assert!(shown(&answer).is_empty());
}

#[test]
fn instruction_files_are_named_only_when_they_are_others() {
    let list = |files: Value, skipped: Value| json!({"type":"instructions","files":files,"skipped":skipped});
    let file =
        |name: &str| json!({"name":name,"source":"project","bytes":40,"size":40,"truncated":false});
    let follows = |answer: &Answer| {
        let files = answer.news.follows.as_ref()?;
        Some(
            files
                .iter()
                .map(|file| file.name.clone())
                .collect::<Vec<_>>(),
        )
    };
    let one = list(json!([file("AGENTS.md")]), json!([]));
    let first = next(&begun(), std::slice::from_ref(&one));
    assert_eq!(follows(&first).unwrap(), ["AGENTS.md"]);
    let second = next(&first, std::slice::from_ref(&one));
    assert_eq!(follows(&second), None);

    let mut long = file("deep/AGENTS.md");
    long["truncated"] = true.into();
    long["size"] = 40_000.into();
    let skipped = json!([
        {"name":"AGENTS.md","source":"project","reason":"link"},
        {"name":"~/AGENTS.md","source":"personal","reason":"link"},
        {"name":"low/AGENTS.md","source":"project","reason":"new one"},
    ]);
    let other = list(json!([long]), skipped);
    let third = next(&second, std::slice::from_ref(&other));
    assert_eq!(follows(&third).unwrap(), ["deep/AGENTS.md"]);
    assert_eq!(
        third.news.missing,
        [
            "deep/AGENTS.md is too long. Axio uses only its first 40 of 40,000 bytes.",
            "Axio does not use AGENTS.md: it links outside its folder.",
            "Axio does not use ~/AGENTS.md: it links outside your home folder.",
            "Axio does not use low/AGENTS.md: it could not be read.",
        ]
    );
    let fourth = next(&third, &[other]);
    assert!(follows(&fourth).is_none() && fourth.news.missing.is_empty());

    // The engine says nothing when there are none any more.
    let none = next(&fourth, &[]);
    assert_eq!(follows(&none).unwrap(), Vec::<String>::new());
    assert_eq!(follows(&next(&none, &[])), None);
    assert_eq!(follows(&next(&begun(), &[])), None);
}

#[test]
fn a_summary_says_what_it_did_between_the_steps_around_it() {
    let said = |fields: Value| {
        let mut event = json!({"type":"compaction.completed","step":2,"automatic":true,
            "trigger":"threshold","outcome":"compacted","reason":null,"items":4,
            "before":180_000,"after":24_000,"over":false,"error":null});
        for (key, value) in fields.as_object().unwrap() {
            event[key] = value.clone();
        }
        let mut answer = begun();
        feed(
            &mut answer,
            &call(1, tool::READ_FILE, json!({"path":"a.txt"})),
        );
        feed(&mut answer, &[event]);
        feed(
            &mut answer,
            &call(3, tool::READ_FILE, json!({"path":"b.txt"})),
        );
        let order: Vec<_> = answer
            .pieces()
            .iter()
            .map(|piece| match piece {
                Piece::Steps(steps) => format!("{steps:?}"),
                Piece::Note(note) => {
                    format!("{}{}", if note.failed { "! " } else { "" }, note.text)
                }
                _ => "?".into(),
            })
            .collect();
        assert!(order.len() != 3 || (&*order[0], &*order[2]) == ("0..1", "1..2"));
        order.get(1).filter(|_| order.len() == 3).cloned()
    };
    let full = "The chat is still nearly full, and Axio won’t summarize again in this turn.";
    for (fields, text) in [
        (
            json!({}),
            "Summarized earlier messages: ~180,000 → ~24,000 tokens.".to_owned(),
        ),
        (
            json!({"over":true}),
            format!("Summarized earlier messages: ~180,000 → ~24,000 tokens. {full}"),
        ),
        (
            json!({"outcome":"unchanged","reason":"nothing","over":true}),
            format!("Did not summarize earlier messages: nothing before the latest work could go. {full}"),
        ),
        (
            json!({"outcome":"unchanged","reason":"larger","trigger":"overflow","over":true}),
            "Did not summarize earlier messages: a summary would not be shorter. The request is too long for the model, so the turn ends.".into(),
        ),
        (
            json!({"outcome":"failed","error":"The provider is overloaded.\nAgain."}),
            "! Could not summarize earlier messages. The provider is overloaded. Again. The request goes ahead with all of them.".into(),
        ),
        (
            json!({"outcome":"failed","error":"Could not record the session: disk full."}),
            "! Could not summarize earlier messages. Could not record the session: disk full.".into(),
        ),
        (
            json!({"outcome":"interrupted"}),
            "Stopped summarizing earlier messages.".into(),
        ),
    ] {
        assert_eq!(said(fields.clone()), Some(text), "{fields}");
    }
    assert_eq!(said(json!({"outcome":"later"})), None);
}

#[test]
fn the_cost_of_the_chat_shows_once_it_is_more_than_the_turns() {
    let cost = |usd: f64| json!({"usd":usd,"source":"estimate"});
    let said = |turn: Value, chat: Value| whole(&json!({"cost":turn,"session_cost":chat}));
    assert_eq!(said(cost(0.02), cost(0.02)), None);
    assert_eq!(
        said(cost(0.02), cost(1.5)).unwrap(),
        "~$1.50 for the whole chat"
    );
    assert_eq!(said(cost(0.02), Value::Null), None);
    assert_eq!(
        said(Value::Null, cost(1.5)).unwrap(),
        "~$1.50 for the whole chat"
    );
    assert_eq!(said(cost(0.02), json!({"usd":1.5,"source":"other"})), None);
}

#[test]
#[cfg(unix)]
fn all_of_it_stands_above_the_first_words_and_the_next_turn_says_only_what_is_new() {
    use super::super::tests::{ended, finish, stand_in};
    use crate::{
        markdown::{MUTED, WARNING},
        project::fixture,
    };
    let dir = fixture();
    std::fs::write(dir.join("a.txt"), "a\n").unwrap();
    std::fs::write(dir.join("AGENTS.md"), "Write little.\n").unwrap();
    let mut chat = crate::project::Chat::default();
    let mut turn = |events: &[Value], cost: Value| {
        let start = json!({"type":"turn.started","session":"local-one","version":1});
        let step = json!({"type":"step.started","step":1});
        let said = json!({"type":"item.completed","id":1,"item":{"type":"message","text":"Low tide."},"stop":null});
        let mut all = vec![start];
        all.extend_from_slice(events);
        all.extend([
            step,
            json!({"type":"item.started","id":1,"item":{"type":"message","text":""}}),
            said,
        ]);
        all.extend(ended("completed", Value::Null, cost));
        let lines: String = all.iter().map(|event| format!("{event}\n")).collect();
        std::fs::write(dir.join("events"), lines).unwrap();
        let cmd = stand_in(&dir, "cat events");
        let agent = &mut chat.agent;
        agent
            .start(cmd, Mode::Review, String::new(), "check")
            .unwrap();
        finish(agent);
        let blocks = crate::transcript::blocks(&chat, false);
        let last = blocks.iter().rposition(|block| block.text() == "check");
        let after = blocks[last.unwrap() + 2..].iter();
        after
            .map(|block| {
                let links = block.runs.iter().filter_map(|run| run.href.clone());
                (block.text(), block.runs[0].style, links.collect::<Vec<_>>())
            })
            .collect::<Vec<_>>()
    };
    let list = json!({"type":"instructions",
        "files":[{"name":"AGENTS.md","source":"project","bytes":14,"size":14,"truncated":false}],
        "skipped":[{"name":"[low](axio:doctor)/AGENTS.md","source":"project","reason":"text"}]});
    let cost = |turn: f64, chat: f64| {
        let cost = |usd: f64| json!({"usd":usd,"source":"estimate"});
        json!({"usage":{"input_tokens":830,"output_tokens":49},"cost":cost(turn),"session_cost":cost(chat)})
    };
    let first = turn(
        &[files(&["a.txt"], &["b.txt"], &[]), list.clone()],
        cost(0.02, 0.02),
    );
    let link = |file: &str| vec![format!("./{file}")];
    assert_eq!(
        first,
        [
            (
                "Changed since Axio’s last edit: a.txt, b.txt (removed).".to_owned(),
                MUTED,
                link("a.txt")
            ),
            (
                "Following the instructions in AGENTS.md.".into(),
                MUTED,
                link("AGENTS.md")
            ),
            (
                "Axio does not use [low](axio:doctor)/AGENTS.md: it is not UTF-8 text.".into(),
                WARNING,
                Vec::new()
            ),
            ("Low tide.".into(), 0, Vec::new()),
            (
                "830 tokens in · 49 out · ~$0.0200".into(),
                MUTED,
                Vec::new()
            ),
        ]
    );
    let second = turn(
        &[files(&["a.txt"], &["b.txt"], &[]), list],
        cost(0.02, 0.04),
    );
    let second: Vec<_> = second.into_iter().map(|(text, ..)| text).collect();
    assert_eq!(
        second,
        [
            "Low tide.",
            "830 tokens in · 49 out · ~$0.0200 · ~$0.0400 for the whole chat"
        ]
    );
}
