use super::*;
use crate::agent::tests::{begun, ended, feed, finish, left_behind, left_by_other, whole_turn};
use serde_json::json;

fn step(answer: &mut Answer, context: Value, purpose: &str) {
    feed(
        answer,
        &[json!({"type":"step.usage","purpose":purpose,"step":1,"context":context})],
    );
}

fn measured() -> Value {
    json!({"tokens":68400,"window":200000,"percent":34,"estimated":false})
}

#[test]
fn the_agents_latest_numbers_replace_its_earlier_ones() {
    let mut answer = begun();
    answer.other = Some(Other::default());
    let mut told = |context: Value| {
        let event = json!({"type":"agent.usage","output":9,"context":context});
        feed(&mut answer, &[event]);
        (answer.context.map(Fullness::label), answer.usage.clone())
    };
    let half = told(json!({"used":2000,"window":4000}));
    assert_eq!(half.0.unwrap(), "Context 50%");
    assert_eq!(half.1, "9 tokens out · 50% of its context used");
    // Just below the warning it never rounds up to it.
    let below = told(json!({"used":799,"window":1000}));
    assert_eq!(below.0.unwrap(), "Context 79%");
    assert_eq!(below.1, "9 tokens out · 79% of its context used");
    for context in [
        Value::Null,
        json!({"used":90}),
        json!({"used":0,"window":10}),
        json!({"used":2,"window":0}),
        json!({"used":3,"window":2}),
        json!({"used":u64::MAX,"window":100}),
    ] {
        told(json!({"used":1,"window":2}));
        let (label, usage) = told(context.clone());
        assert_eq!((label, usage.as_str()), (None, "9 tokens out"), "{context}");
    }
}

const TIDE: &str = "local:tide";

fn choosing(model: Option<&str>) -> Agent {
    let mut agent = Agent::default();
    agent.choice.model = model.map(str::to_owned);
    agent
}

// The confirmed model and level, as sending writes them down.
fn by(model: &str, mut answer: Answer) -> Answer {
    answer.used = format!("{model} · high");
    answer
}

/// The same for a turn that this window did not send.
fn sent_to(model: &str, dir: &std::path::Path) {
    let file = dir.join("about");
    let mut about: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    about["used"] = format!("{model} · high").into();
    std::fs::write(file, about.to_string()).unwrap();
}

#[test]
fn only_the_latest_report_for_this_chat_and_model_is_shown() {
    let mut one = choosing(Some(TIDE));
    let two = choosing(Some(TIDE));
    assert!(one.fullness().is_none());
    let mut answer = by(TIDE, begun());
    step(&mut answer, measured(), "turn");
    step(&mut answer, Value::Null, "compaction");
    one.history.push(answer);
    assert_eq!(one.fullness().unwrap().label(), "Context 34%");
    assert!(two.fullness().is_none());
    for other in ["local:reef", "openai:tide"] {
        one.choice.model = Some(other.into());
        assert!(one.fullness().is_none(), "the window of {other} is another");
    }
    one.choice.model = Some(TIDE.into());
    let context = json!({"tokens":160000,"window":200000,"percent":80,"estimated":false});
    let ran = json!({"context":context,"provider":"local","model":"tide"});
    let events = ended("completed", Value::Null, ran);
    feed(one.history.last_mut().unwrap(), &events);
    assert_eq!(one.fullness().unwrap().label(), "Context 80% · High");
    one.history.push(by(TIDE, begun()));
    assert!(one.fullness().is_none(), "a turn ended without a report");
}

#[test]
fn the_default_counts_only_as_the_model_it_stands_for() {
    let mut agent = choosing(None);
    let mut answer = by(TIDE, begun());
    step(&mut answer, measured(), "turn");
    agent.history.push(answer);
    // Nobody has looked yet what it stands for.
    assert!(agent.fullness().is_none());
    agent.default_is(Some(TIDE));
    assert_eq!(agent.fullness().unwrap().label(), "Context 34%");
    // The same words in the window, but the settings name another one.
    agent.default_is(Some("local:reef"));
    assert!(
        agent.fullness().is_none(),
        "the old default's window leaked"
    );
    agent.choice.model = Some(TIDE.into());
    assert!(agent.fullness().is_some());
    agent.choice.model = None;
    agent.default_is(None);
    assert!(agent.fullness().is_none());
}

#[test]
fn only_the_latest_look_at_the_models_says_what_the_default_is() {
    use crate::models::{choice::Catalogue, list::note_default};
    use std::sync::Arc;
    let mut projects = [crate::project::Project::default()];
    projects[0].work.chats = [None, Some(TIDE)]
        .map(|model| {
            let mut agent = choosing(model);
            let mut answer = by(TIDE, begun());
            step(&mut answer, measured(), "turn");
            agent.history.push(answer);
            crate::project::Chat {
                agent,
                ..Default::default()
            }
        })
        .into();
    let found = |spec: &str| {
        let row = json!({"spec":spec,"default":true,"credentials":"none"}).to_string();
        Catalogue::parse(&row, r#"{"key":"reasoning","value":null}"#)
    };
    let failed = || Err("Axio could not list its models.");
    // Each look begins, and those that ended before it or end after it count or not.
    let [first, second, third] = std::array::from_fn(|_| Arc::new(()));
    for (begins, ends, list, default) in [
        (Some(&first), &first, found(TIDE), true),
        // The settings can name another model since then.
        (Some(&second), &first, found(TIDE), true),
        (None, &second, found("local:reef"), false),
        (None, &first, found(TIDE), false),
        (Some(&third), &third, found(TIDE), true),
        (None, &second, failed(), true),
        (None, &third, failed(), false),
    ] {
        if let Some(look) = begins {
            projects[0].work.look = Arc::downgrade(look);
        }
        note_default(&mut projects, ends, &list);
        let chats = projects[0].work.chats.iter();
        let shown: Vec<_> = chats.map(|chat| chat.agent.fullness().is_some()).collect();
        assert_eq!(shown, [default, true]);
    }
}

#[test]
fn a_check_of_another_agent_cannot_replace_a_look_at_the_default_model() {
    use crate::models::{choice::Choice, list::checking_default};
    use std::sync::Arc;
    let mut project = crate::project::Project::default();
    let mut choice = Choice::default();
    let own = Arc::new(());
    checking_default(&mut project, &own, Some(&choice));
    assert_eq!(project.work.look.as_ptr(), Arc::as_ptr(&own));
    choice.agent = Some(crate::agents::tests::found("reef", "Reef", "ready").agent);
    let other = Arc::new(());
    checking_default(&mut project, &other, Some(&choice));
    assert_eq!(project.work.look.as_ptr(), Arc::as_ptr(&own));
}

#[cfg(unix)]
#[test]
fn a_turn_sent_here_says_what_the_default_stands_for() {
    let dir = crate::project::fixture();
    let mut events = whole_turn("bay", "Low.");
    let result = events.last_mut().unwrap();
    result["context"] = measured();
    (result["provider"], result["model"]) = ("local".into(), "tide".into());
    let lines: String = events.iter().map(|e| format!("{e}\n")).collect();
    std::fs::write(dir.join("events"), lines).unwrap();
    let cmd = crate::agent::tests::stand_in(&dir, "cat events");
    let mut agent = choosing(None);
    let used = format!("{TIDE} · high");
    agent.start(cmd, Mode::ReadOnly, used, "check").unwrap();
    finish(&mut agent);
    assert_eq!(agent.fullness().unwrap().label(), "Context 34%");
}

#[test]
fn another_agents_number_goes_with_its_turn() {
    let data = crate::project::fixture();
    let used = json!({"type":"agent.usage","context":{"used":34,"window":100}});
    let begun = json!({"type":"turn.started","session":"bay","version":1});
    let (dir, engine) = left_by_other(&data, Mode::ReadOnly, None, &[begun, used]);
    let mut agent = choosing(Some(TIDE));
    let mut before = by(TIDE, Answer::default());
    before.report(Fullness::reported(&measured()));
    agent.history.push(before);
    agent.attach(&dir).unwrap();
    assert!(
        agent.fullness().is_none(),
        "it kept the number of another agent"
    );
    let end = Instant::now() + Duration::from_secs(6);
    while agent.fullness().is_none() {
        assert!(Instant::now() < end, "its own number did not show");
        agent.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(agent.running());
    engine.unlock().unwrap();
    finish(&mut agent);
    assert!(
        agent.fullness().is_none(),
        "the next message goes elsewhere"
    );
}

#[test]
fn the_number_stays_while_the_next_turn_has_only_begun() {
    let data = crate::project::fixture();
    let begun = json!({"type":"turn.started","session":"bay","version":1});
    let missing = json!({"type":"step.usage","purpose":"turn","step":1,"context":null});
    for (events, label) in [
        (vec![], Some("Context 34%")),
        (vec![begun.clone()], Some("Context 34%")),
        (vec![begun, missing], None),
    ] {
        let before = || {
            let mut answer = by(TIDE, Answer::default());
            answer.report(Fullness::reported(&measured()));
            answer
        };
        let mut agent = choosing(Some(TIDE));
        agent.history.push(before());
        let (dir, engine) = left_behind(&data, Some(Mode::ReadOnly), None, &events);
        sent_to(TIDE, &dir);
        agent.attach(&dir).unwrap();
        let end = Instant::now() + Duration::from_secs(6);
        let read = |agent: &Agent| agent.history[1].session.is_some() || events.is_empty();
        while !read(&agent) || agent.fullness().map(Fullness::label).as_deref() != label {
            assert!(Instant::now() < end, "{label:?} did not show");
            agent.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(agent.running());
        engine.unlock().unwrap();
        finish(&mut agent);
        assert!(agent.fullness().is_none(), "it ended without a report");
    }
}

#[test]
fn unknown_estimated_or_inconsistent_counts_never_turn_into_a_percentage() {
    for context in [
        Value::Null,
        // What Axio works out itself when the provider has counted nothing.
        json!({"tokens":1,"window":2,"percent":50,"estimated":true}),
        json!({"tokens":1,"window":null,"percent":null,"estimated":true}),
        json!({"tokens":1,"window":0,"percent":0,"estimated":false}),
        json!({"tokens":0,"window":10,"percent":0,"estimated":false}),
        json!({"tokens":3,"window":2,"percent":150,"estimated":false}),
        json!({"tokens":-1,"window":2,"percent":1,"estimated":false}),
        json!({"tokens":"2","window":3,"percent":66,"estimated":false}),
        json!({"tokens":1,"window":2,"percent":101,"estimated":false}),
        json!({"tokens":u64::MAX,"window":1,"percent":1,"estimated":false}),
        json!({"tokens":1,"window":2,"percent":49,"estimated":false}),
        json!({"tokens":1,"window":2,"percent":50,"estimated":"false"}),
    ] {
        let mut answer = begun();
        step(&mut answer, measured(), "turn");
        assert!(answer.context.is_some());
        step(&mut answer, context.clone(), "turn");
        assert!(answer.context.is_none(), "{context}");
    }
    let mut answer = begun();
    step(&mut answer, measured(), "turn");
    let events = ended("completed", Value::Null, json!({"context":null}));
    feed(&mut answer, &events);
    assert!(answer.context.is_none());
}

#[test]
fn context_table() {
    let mut rows = String::new();
    for (tokens, window, percent) in [
        (68400, 200000, 34),
        (799, 1000, 79),
        (800, 1000, 80),
        (u64::MAX, u64::MAX, 100),
    ] {
        let context = json!({"tokens":tokens,"window":window,"percent":percent,"estimated":false});
        let value = Fullness::reported(&context).unwrap();
        assert_eq!(value.high(), percent >= 80);
        rows.push_str(&format!("{} | {}\n", value.label(), value.description()));
    }
    crate::tables::compare::compare(
        "context.txt",
        include_str!("../../../tests/tables/context.txt"),
        &rows,
    );
}

#[test]
fn picking_up_an_existing_turn_reads_only_the_report_in_its_record() {
    let data = crate::project::fixture();
    for saved in [false, true] {
        let mut events = whole_turn("bay", "Low.");
        if saved {
            events.last_mut().unwrap()["context"] = measured();
        }
        let result = events.last_mut().unwrap();
        (result["provider"], result["model"]) = ("local".into(), "tide".into());
        let (dir, engine) = left_behind(&data, Some(Mode::ReadOnly), None, &events);
        sent_to(TIDE, &dir);
        engine.unlock().unwrap();
        // As after a restart, the project says what the chat uses only later.
        let mut agent = Agent::default();
        agent.attach(&dir).unwrap();
        finish(&mut agent);
        assert!(agent.fullness().is_none(), "nobody knows the choice yet");
        for (model, same) in [("local:reef", false), (TIDE, true)] {
            agent.choice.model = Some(model.into());
            assert_eq!(agent.fullness().is_some(), saved && same, "{model}");
        }
    }
}
