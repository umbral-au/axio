use super::*;
use crate::agent::tests::{begun, ended, feed, finish, left_behind, whole_turn};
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

#[test]
fn only_the_latest_report_for_this_chat_and_model_is_shown() {
    let mut one = Agent::default();
    let two = Agent::default();
    assert!(one.fullness().is_none());
    let mut answer = begun();
    step(&mut answer, measured(), "turn");
    step(&mut answer, Value::Null, "compaction");
    one.history.push(answer);
    assert_eq!(one.fullness().unwrap().label(), "Context 34%");
    assert!(two.fullness().is_none());
    one.choice.model = Some("local:tide".into());
    assert!(one.fullness().is_none(), "the old model's window leaked");
    one.choice.model = None;
    let context = json!({"tokens":160000,"window":200000,"percent":80,"estimated":false});
    let events = ended("completed", Value::Null, json!({"context":context}));
    feed(one.history.last_mut().unwrap(), &events);
    assert_eq!(one.fullness().unwrap().label(), "Context 80% · High");
    one.history.push(begun());
    assert!(one.fullness().is_none(), "a turn ended without a report");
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
        let mut agent = Agent::default();
        let mut before = Answer::default();
        before.report(Fullness::reported(&measured()));
        agent.history.push(before);
        let (dir, engine) = left_behind(&data, Some(Mode::ReadOnly), None, &events);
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
        let (dir, engine) = left_behind(&data, Some(Mode::ReadOnly), None, &events);
        engine.unlock().unwrap();
        let mut agent = Agent::default();
        agent.choice.model = Some("local:tide".into());
        agent.attach(&dir).unwrap();
        finish(&mut agent);
        assert_eq!(agent.fullness().is_some(), saved);
        agent.choice.model = Some("local:reef".into());
        assert!(agent.fullness().is_none());
    }
}
