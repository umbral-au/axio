use super::*;
use crate::agent::tests::{begun, ended, feed};
use serde_json::json;

#[test]
fn an_agent_just_below_the_warning_never_rounds_up_to_it() {
    let mut answer = begun();
    answer.other = Some(Other::default());
    feed(
        &mut answer,
        &[json!({"type":"agent.usage","context":{"used":799,"window":1000}})],
    );
    assert_eq!(answer.usage, "79% of its context used");
}

#[test]
fn the_agents_latest_numbers_replace_its_earlier_ones() {
    let mut answer = begun();
    answer.other = Some(Other::default());
    feed(
        &mut answer,
        &[
            json!({"type":"agent.usage","input":333,"output":8,"cached":71,"context":{"used":2000,"window":4000}}),
        ],
    );
    assert_eq!(answer.context.unwrap().label(), "Context 50%");
    assert_eq!(answer.turn_usage.input, Some(333));
    assert_eq!(answer.turn_usage.cached, Some(71));
    feed(
        &mut answer,
        &[json!({"type":"agent.usage","output":9,"context":{"used":90}})],
    );
    assert!(answer.context.is_none());
    assert_eq!(answer.turn_usage.input, None);
    assert_eq!(answer.turn_usage.output, Some(9));
    for (used, window) in [(2, 0), (3, 2), (u64::MAX, 100)] {
        feed(
            &mut answer,
            &[json!({"type":"agent.usage","context":{"used":used,"window":window}})],
        );
        assert!(answer.context.is_none());
        assert!(answer.usage.is_empty());
    }
}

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
    let answer = one.history.last_mut().unwrap();
    let context = json!({"tokens":160000,"window":200000,"percent":80,"estimated":true});
    feed(
        answer,
        &ended("completed", Value::Null, json!({"context":context})),
    );
    let last = one.fullness().unwrap();
    assert_eq!(last.label(), "Context ~80% · High");
    assert!(last.high());
    one.history.push(begun());
    assert!(one.fullness().is_none(), "no report for the new turn");
}

#[test]
fn unknown_or_inconsistent_counts_never_turn_into_a_percentage() {
    for context in [
        Value::Null,
        json!({"tokens":1,"window":null,"percent":null,"estimated":true}),
        json!({"tokens":1,"window":0,"percent":0,"estimated":false}),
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
    feed(
        &mut answer,
        &ended("completed", Value::Null, json!({"context":null})),
    );
    assert!(answer.context.is_none());
}

#[test]
fn totals_are_reported_once_and_never_added_up_by_desktop() {
    let mut answer = begun();
    let counts = json!({"input_tokens":40,"output_tokens":13,"total_tokens":53,"cached_tokens":4,
        "cache_write_tokens":12,"reasoning_tokens":6,"web_searches":1});
    let result = json!({
        "usage":{"input_tokens":30,"output_tokens":10,"cache_write_tokens":10,"reasoning_tokens":5},
        "session_usage":counts,
        "session_cost":{"source":"estimate","usd":1.23456}
    });
    feed(&mut answer, &ended("completed", Value::Null, result));
    assert_eq!(
        answer.session_usage,
        Totals {
            input: Some(40),
            output: Some(13),
            total: Some(53),
            cached: Some(4),
            written: Some(12),
            thinking: Some(6),
            searches: Some(1),
        }
    );
    assert_eq!(answer.session_cost, Some(1.23456));
    assert_eq!(answer.turn_usage.written, Some(10));
    assert_eq!(answer.turn_usage.thinking, Some(5));
    assert_eq!(answer.usage, "30 tokens in · 10 out");
    let mut missing = begun();
    feed(
        &mut missing,
        &ended(
            "completed",
            Value::Null,
            json!({
                "session_usage":{"input_tokens":-1,"cached_tokens":0,"reasoning_tokens":"2"},
                "session_cost":{"source":"agent","usd":5}
            }),
        ),
    );
    assert_eq!(
        missing.session_usage,
        Totals {
            cached: Some(0),
            ..Totals::default()
        }
    );
    assert_eq!(missing.session_cost, None);
}

#[test]
fn context_table() {
    let mut rows = String::new();
    for (tokens, window, percent, estimated) in [
        (68400, 200000, 34, false),
        (68400, 200000, 34, true),
        (799, 1000, 79, false),
        (800, 1000, 80, false),
        (1000, 1000, 100, true),
        (u64::MAX, u64::MAX, 100, false),
    ] {
        let mut answer = begun();
        step(
            &mut answer,
            json!({"tokens":tokens,"window":window,"percent":percent,"estimated":estimated}),
            "turn",
        );
        let value = answer.context.unwrap();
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
    use crate::agent::tests::{finish, left_behind, whole_turn};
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
