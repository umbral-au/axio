//! Turns that may search the web, against a loopback server replaying
//! synthetic replies. The pages in them are made up.

use axio_core::{Effect, Found, Steering, Stop};

use super::*;
use crate::provider::anthropic::Messages;

const SEARCH: &[u8] = include_bytes!("../../../../axio-anthropic/tests/fixtures/search.sse");
const WITH_CALL: &[u8] =
    include_bytes!("../../../../axio-anthropic/tests/fixtures/search-with-call.sse");
const RESULT_FIRST: &[u8] =
    include_bytes!("../../../../axio-anthropic/tests/fixtures/search-result-first.sse");
const PAUSED: &[u8] = include_bytes!("../../../../axio-anthropic/tests/fixtures/search-paused.sse");
const WENT_ON: &[u8] =
    include_bytes!("../../../../axio-anthropic/tests/fixtures/search-went-on.sse");
const TEXT: &[u8] = include_bytes!("../../../../axio-anthropic/tests/fixtures/text.sse");

/// Retries without a wait.
const QUICK: Policy = Policy {
    first: Duration::ZERO,
    ..Policy::DEFAULT
};

fn messages(server: &Server) -> Messages {
    let url = server.url().replace("/v1/responses", "/v1/messages");
    let mut provider = Messages::new("fixture-model", Key::new(KEY).unwrap())
        .endpoint(&url)
        .unwrap()
        .retries(QUICK);
    provider.set_web_search(true);
    provider
}

fn tool() -> Tool {
    Tool::new(
        "read_file",
        "Reads a file.",
        json!({"type": "object", "properties": {"path": {"type": "string"}}}),
        Effect::ReadOnly,
    )
    .unwrap()
}

/// The bodies of the next `count` requests.
fn bodies(server: &Server, count: usize) -> Vec<Value> {
    (0..count)
        .map(|_| {
            let (_, body) = split(&server.request());
            server.closed();
            serde_json::from_str(&body).unwrap()
        })
        .collect()
}

fn types(content: &Value) -> Vec<&str> {
    (content.as_array().unwrap().iter())
        .map(|block| block["type"].as_str().unwrap())
        .collect()
}

fn results(ended: &Ended) -> Vec<(&str, Found, usize)> {
    (ended.items.iter())
        .filter_map(|item| match item {
            Item::Search {
                query,
                found,
                sources,
            } => Some((query.as_str(), *found, sources.len())),
            _ => None,
        })
        .collect()
}

/// Runs a turn whose tool answers "one", after `during` saw the steering.
fn run(
    runtime: &Runtime,
    provider: &mut Messages,
    mut during: impl FnMut(&mut Messages, &Steering),
) -> Ended {
    let (turn, _) = turn();
    let steering = turn.steering();
    let provider = std::cell::RefCell::new(provider);
    turn.run_steps(
        "What is new?",
        &[tool()],
        6,
        |request, stream| provider.borrow_mut().step(runtime, request, stream),
        |batch| {
            during(&mut provider.borrow_mut(), &steering);
            batch.report(0, Ok("one".into()))
        },
        |_| Ok(()),
    )
}

/// What a search returned is encrypted, and the API refuses it once it
/// changed. The tools must not change either during a turn, as each
/// thinking signature covers them.
#[test]
fn a_search_beside_a_tool_call_gets_its_result_with_the_next_reply() {
    let server = Server::start(vec![Reply::stream(WITH_CALL), Reply::stream(RESULT_FIRST)]);
    let runtime = Runtime::start(Config::default()).unwrap();
    let mut provider = messages(&server);
    let ended = run(&runtime, &mut provider, |_, _| {});
    assert_eq!(ended.outcome, Ok(()), "{:?}", provider.failure());
    assert_eq!(
        results(&ended),
        [
            ("example notes format", Found::Later, 0),
            ("example notes format", Found::Done, 1)
        ]
    );
    let searches: Vec<_> = (provider.usage().iter())
        .map(|usage| usage.unwrap().searches)
        .collect();
    assert_eq!(searches, [Some(0), Some(1)]);

    let bodies = bodies(&server, 2);
    assert_eq!(
        bodies[0]["tools"][0],
        json!({"type": "web_search_20250305", "name": "web_search", "max_uses": 5})
    );
    assert_eq!(bodies[0]["tools"][1]["name"], "read_file");
    assert_eq!(bodies[1]["tools"], bodies[0]["tools"]);
    let sent = &bodies[1]["messages"];
    assert_eq!(
        sent[1]["content"],
        json!([
            {"type": "thinking", "thinking": "", "signature": "synthetic-signature-mixed"},
            {"type": "server_tool_use", "id": "srvtoolu_two", "name": "web_search",
             "input": {"query": "example notes format"}},
            {"type": "tool_use", "id": "toolu_read", "name": "read_file",
             "input": {"path": "notes.txt"}},
        ])
    );
    assert_eq!(types(&sent[2]["content"]), ["tool_result"]);
    released(runtime);
}

/// The API takes only tool results while a search still waits for its
/// own. A message from the user in between gives that search up, and with
/// it the thinking that came after it.
#[test]
fn a_message_from_the_user_gives_up_a_search_that_waits() {
    let after = concat!(
        "event: content_block_start\n",
        r#"data: {"type":"content_block_start","index":2,"content_block":{"type":"redacted_thinking","data":"c3ludGhldGlj"}}"#,
        "\n\nevent: content_block_stop\n",
        r#"data: {"type":"content_block_stop","index":2}"#,
        "\n\nevent: content_block_start\n",
        r#"data: {"type":"content_block_start","index":3,"content_block":{"type":"tool_use""#,
    );
    let call = concat!(
        "event: content_block_start\n",
        r#"data: {"type":"content_block_start","index":2,"content_block":{"type":"tool_use""#
    );
    let reply = String::from_utf8(WITH_CALL.to_vec()).unwrap();
    let (before, rest) = reply.split_once(call).unwrap();
    let rest = rest.replace("\"index\":2", "\"index\":3");
    let reply = format!("{before}{after}{rest}");
    let server = Server::start(vec![Reply::stream(reply.as_bytes()), Reply::stream(TEXT)]);
    let runtime = Runtime::start(Config::default()).unwrap();
    let mut provider = messages(&server);
    let ended = run(&runtime, &mut provider, |_, steering| {
        steering.push(1, "Only the notes, please.".into());
    });
    assert_eq!(ended.outcome, Ok(()), "{:?}", provider.failure());
    let bodies = bodies(&server, 2);
    assert_eq!(bodies[1]["tools"], bodies[0]["tools"]);
    let sent = &bodies[1]["messages"];
    assert_eq!(types(&sent[1]["content"]), ["thinking", "tool_use"]);
    assert_eq!(types(&sent[2]["content"]), ["tool_result", "text"]);
    released(runtime);
}

#[test]
fn a_paused_reply_goes_on_within_the_same_step() {
    let server = Server::start(vec![Reply::stream(PAUSED), Reply::stream(WENT_ON)]);
    let runtime = Runtime::start(Config::default()).unwrap();
    let mut provider = messages(&server);
    let ended = run(&runtime, &mut provider, |_, _| {});
    assert_eq!(ended.outcome, Ok(()), "{:?}", provider.failure());
    assert_eq!(ended.steps, 1);
    assert_eq!(results(&ended), [("long question", Found::Failed, 0)]);
    assert_eq!(
        ended.items.last(),
        Some(&Item::Message {
            text: "The search did not work.".into()
        })
    );
    // One reply to the user, for which both requests are paid. Each has
    // its own price and size, so they are not added up.
    let usage: Vec<_> = (provider.usage().iter())
        .map(|usage| usage.map(|usage| (usage.input, usage.output, usage.searches)))
        .collect();
    assert_eq!(
        usage,
        [Some((2100, 20, Some(0))), Some((2100, 20, Some(0)))]
    );
    let bodies = bodies(&server, 2);
    let sent = bodies[1]["messages"].as_array().unwrap();
    assert_eq!(sent.len(), 2);
    assert_eq!(
        sent[1],
        json!({"role": "assistant", "content": [
            {"type": "server_tool_use", "id": "srvtoolu_three", "name": "web_search",
             "input": {"query": "long question"}}]})
    );
    released(runtime);
}

#[test]
fn a_reply_the_provider_keeps_pausing_ends_the_turn() {
    let paused = |id: &str| {
        let text = String::from_utf8(PAUSED.to_vec()).unwrap();
        text.replace("srvtoolu_three", id)
    };
    let replies = ["one", "two", "three", "four"].map(|id| Reply::stream(paused(id).as_bytes()));
    let server = Server::start(replies.into());
    let runtime = Runtime::start(Config::default()).unwrap();
    let mut provider = messages(&server);
    let ended = run(&runtime, &mut provider, |_, _| {});
    assert_eq!(ended.outcome, Err(Stop::Provider));
    assert_eq!(provider.failure(), Some(Failure::Incomplete));
    bodies(&server, 4);
    assert!(server.finish().iter().all(|e| !matches!(e, Event::Extra)));
    released(runtime);
}

/// A reply that broke off is sent again on its own, but not once it
/// searched: that search would run, and cost, a second time.
#[test]
fn a_reply_that_broke_off_is_sent_again_only_before_it_searched() {
    let text = String::from_utf8(SEARCH.to_vec()).unwrap();
    let asked = text.find("\"type\":\"server_tool_use\"").unwrap();
    let early = text[..asked].rfind("event: ").unwrap();
    let late = asked + text[asked..].find("event: ").unwrap();

    let server = Server::start(vec![
        Reply::stream(&text.as_bytes()[..early]),
        Reply::stream(SEARCH),
    ]);
    let runtime = Runtime::start(Config::default()).unwrap();
    let mut provider = messages(&server);
    let ended = run(&runtime, &mut provider, |_, _| {});
    assert_eq!(ended.outcome, Ok(()), "{:?}", provider.failure());
    assert_eq!(provider.attempts(), 2);
    bodies(&server, 2);

    let server = Server::start(vec![
        Reply::stream(&text.as_bytes()[..late]),
        Reply::stream(SEARCH),
    ]);
    let mut provider = messages(&server);
    let ended = run(&runtime, &mut provider, |_, _| {});
    assert_eq!(ended.outcome, Err(Stop::Provider));
    assert_eq!(provider.failure(), Some(Failure::Truncated));
    assert_eq!(provider.attempts(), 1);

    // Nor is a reply that broke off while the search of the reply before
    // it ran.
    let result = String::from_utf8(RESULT_FIRST.to_vec()).unwrap();
    let begun = result.find("event: content_block_start").unwrap();
    let server = Server::start(vec![
        Reply::stream(WITH_CALL),
        Reply::stream(&result.as_bytes()[..begun]),
        Reply::stream(RESULT_FIRST),
    ]);
    let mut provider = messages(&server);
    let ended = run(&runtime, &mut provider, |_, _| {});
    assert_eq!(ended.outcome, Err(Stop::Provider));
    assert_eq!(provider.attempts(), 1);

    // Nor is the request that goes on with a paused reply.
    let server = Server::start(vec![
        Reply::stream(PAUSED),
        Reply::status(529, "application/json", "{}"),
        Reply::stream(WENT_ON),
    ]);
    let mut provider = messages(&server);
    let ended = run(&runtime, &mut provider, |_, _| {});
    assert_eq!(ended.outcome, Err(Stop::Provider));
    assert_eq!(provider.attempts(), 1);
    released(runtime);
}

/// A compaction in the middle of a turn: its summary request never
/// searches, what the searches returned is gone, and the turn may use only
/// what is left of its searches.
#[test]
fn a_compaction_keeps_the_count_and_drops_what_was_found() {
    let server = Server::start(vec![
        Reply::stream(WITH_CALL),
        Reply::stream(TEXT),
        Reply::stream(TEXT),
        Reply::stream(TEXT),
    ]);
    let runtime = Runtime::start(Config::default()).unwrap();
    let mut provider = messages(&server);
    let ended = run(&runtime, &mut provider, |provider, _| {
        provider.summarising(true);
        let (summary, _) = turn();
        let ended = summary.run_steps(
            "Summarise.",
            &[],
            1,
            |request, stream| provider.step(&runtime, request, stream),
            |_| unreachable!("no tools"),
            |_| Ok(()),
        );
        assert_eq!(ended.outcome, Ok(()));
        provider.summarising(false);
    });
    assert_eq!(ended.outcome, Ok(()), "{:?}", provider.failure());
    let ended = run(&runtime, &mut provider, |_, _| {});
    assert_eq!(ended.outcome, Ok(()), "{:?}", provider.failure());
    let bodies = bodies(&server, 4);
    assert_eq!(bodies[1].get("tools"), None);
    assert_eq!(bodies[2]["tools"][0]["max_uses"], 4);
    assert_eq!(types(&bodies[2]["messages"][1]["content"]), ["tool_use"]);
    // The next turn starts a new count.
    assert_eq!(bodies[3]["tools"][0]["max_uses"], 5);
    released(runtime);
}

/// Later turns, and other models, get the answer with its links, not the
/// search.
#[test]
fn a_later_turn_sends_the_answer_without_the_search() {
    let server = Server::start(vec![Reply::stream(SEARCH), Reply::stream(TEXT)]);
    let runtime = Runtime::start(Config::default()).unwrap();
    let mut provider = messages(&server);
    let ended = run(&runtime, &mut provider, |_, _| {});
    assert_eq!(ended.outcome, Ok(()), "{:?}", provider.failure());
    let mut history = vec![Entry::Prompt("What is new?".into())];
    history.extend(ended.items.into_iter().map(Entry::Item));
    provider.set_web_search(false);
    let (turn, _) = turn();
    let ended = turn.run_steps(
        Prompt {
            history: &history,
            text: "Thanks.",
            ..Prompt::default()
        },
        &[],
        1,
        |request, stream| provider.step(&runtime, request, stream),
        |_| unreachable!("no tools"),
        |_| Ok(()),
    );
    assert_eq!(ended.outcome, Ok(()), "{:?}", provider.failure());
    let bodies = bodies(&server, 2);
    assert_eq!(bodies[1].get("tools"), None);
    let sent = &bodies[1]["messages"][1]["content"];
    assert_eq!(types(sent), ["text", "text"]);
    let answer = sent[1]["text"].as_str().unwrap();
    assert!(answer.contains("(https://blog.example.com/releases/1.98)"));
    released(runtime);
}

const OPENAI: &[u8] = include_bytes!("../../../../axio-openai/tests/fixtures/search.sse");
const OPENAI_CALL: &[u8] = include_bytes!("../../../../axio-openai/tests/fixtures/search-call.sse");
const OPENAI_TEXT: &[u8] = include_bytes!("../../../../axio-openai/tests/fixtures/text.sse");

fn responses(server: &Server) -> Responses {
    let mut provider = provider(server).reasoning(true).retries(QUICK);
    provider.set_web_search(true);
    provider
}

/// Runs a turn whose tool answers "one", after `during` saw the steering.
fn run_responses(
    runtime: &Runtime,
    provider: &mut Responses,
    mut during: impl FnMut(&mut Responses, &Steering),
) -> Ended {
    let (turn, _) = turn();
    let steering = turn.steering();
    let provider = std::cell::RefCell::new(provider);
    turn.run_steps(
        "What is new?",
        &[tool()],
        12,
        |request, stream| provider.borrow_mut().step(runtime, request, stream),
        |batch| {
            during(&mut provider.borrow_mut(), &steering);
            batch.report(0, Ok("one".into()))
        },
        |_| Ok(()),
    )
}

fn openai_call(n: u32) -> Reply {
    let text = String::from_utf8(OPENAI_CALL.to_vec()).unwrap();
    let text = text.replace("ws_mixed", &format!("ws_{n}"));
    Reply::stream(text.replace("call_read", &format!("call_{n}")).as_bytes())
}

/// OpenAI counts each request on its own, so Axio counts for the turn.
#[test]
fn openai_gets_its_searches_back_and_only_what_is_left_of_the_count() {
    let mut replies: Vec<Reply> = (0..5).map(openai_call).collect();
    replies.push(cited());
    let server = Server::start(replies);
    let runtime = Runtime::start(Config::default()).unwrap();
    let mut provider = responses(&server);
    let ended = run_responses(&runtime, &mut provider, |_, _| {});
    assert_eq!(ended.outcome, Ok(()), "{:?}", provider.failure());
    assert!(links_its_source(&ended), "{:?}", ended.items.last());
    let searches: Vec<_> = (provider.usage().iter())
        .map(|usage| usage.unwrap().searches)
        .collect();
    assert_eq!(
        searches,
        [Some(1), Some(1), Some(1), Some(1), Some(1), Some(0)]
    );
    let bodies = bodies(&server, 6);
    let limits: Vec<_> = bodies.iter().map(|body| &body["max_tool_calls"]).collect();
    assert_eq!(
        limits,
        [5, 4, 3, 2, 1]
            .map(Value::from)
            .iter()
            .chain([&Value::Null])
            .collect::<Vec<_>>()
    );
    assert_eq!(bodies[4]["tools"][0]["type"], "web_search");
    assert_eq!(bodies[5]["tools"][0]["name"], "read_file");
    let sent = bodies[1]["input"].as_array().unwrap();
    assert_eq!(
        types(&bodies[1]["input"]),
        [
            "message",
            "reasoning",
            "web_search_call",
            "function_call",
            "function_call_output"
        ]
    );
    assert_eq!(sent[1]["encrypted_content"], "synthetic-encrypted-mixed");
    assert_eq!(
        sent[2],
        json!({"id": "ws_0", "type": "web_search_call", "status": "completed",
               "action": {"type": "search", "query": "example notes format", "sources": []}})
    );
    let ids: Vec<_> = (bodies[5]["input"].as_array().unwrap().iter())
        .filter(|item| item["type"] == "web_search_call")
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["ws_0", "ws_1", "ws_2", "ws_3", "ws_4"]);
    released(runtime);
}

#[test]
fn a_search_that_openai_was_no_longer_offered_ends_the_reply() {
    let server = Server::start((0..7).map(openai_call).collect());
    let runtime = Runtime::start(Config::default()).unwrap();
    let mut provider = responses(&server);
    let ended = run_responses(&runtime, &mut provider, |_, _| {});
    assert_eq!(ended.outcome, Err(Stop::Provider));
    assert_eq!(provider.failure(), Some(Failure::Searches));
    bodies(&server, 6);
    released(runtime);
}

#[test]
fn a_message_from_the_user_starts_a_new_count_with_openai() {
    let server = Server::start(vec![Reply::stream(OPENAI_CALL), Reply::stream(OPENAI)]);
    let runtime = Runtime::start(Config::default()).unwrap();
    let mut provider = responses(&server);
    let ended = run_responses(&runtime, &mut provider, |_, steering| {
        steering.push(1, "And the release.".into());
    });
    assert_eq!(ended.outcome, Ok(()), "{:?}", provider.failure());
    let bodies = bodies(&server, 2);
    assert_eq!(bodies[1]["max_tool_calls"], 5);
    released(runtime);
}

#[test]
fn openai_forgets_searches_at_a_compaction_and_in_the_next_turn() {
    let server = Server::start(vec![
        Reply::stream(OPENAI_CALL),
        Reply::stream(OPENAI_TEXT),
        Reply::stream(OPENAI),
        Reply::stream(OPENAI_TEXT),
    ]);
    let runtime = Runtime::start(Config::default()).unwrap();
    let mut provider = responses(&server);
    let ended = run_responses(&runtime, &mut provider, |provider, _| {
        provider.summarising(true);
        assert_eq!(ask(&runtime, provider).outcome, Ok(()));
        provider.summarising(false);
    });
    assert_eq!(ended.outcome, Ok(()), "{:?}", provider.failure());
    let mut history = vec![Entry::Prompt("What is new?".into())];
    history.extend(ended.items.into_iter().map(Entry::Item));
    let (turn, _) = turn();
    let ended = turn.run_steps(
        Prompt {
            history: &history,
            text: "Thanks.",
            ..Prompt::default()
        },
        &[],
        1,
        |request, stream| provider.step(&runtime, request, stream),
        |_| unreachable!("no tools"),
        |_| Ok(()),
    );
    assert_eq!(ended.outcome, Ok(()), "{:?}", provider.failure());
    let bodies = bodies(&server, 4);
    assert_eq!(bodies[1].get("tools"), None);
    assert_eq!(bodies[2]["max_tool_calls"], 4);
    assert_eq!(
        types(&bodies[2]["input"]),
        ["message", "function_call", "function_call_output"]
    );
    assert_eq!(bodies[3]["max_tool_calls"], 5);
    assert!(!types(&bodies[3]["input"]).contains(&"web_search_call"));
    let answer = bodies[3]["input"].as_array().unwrap().iter().rev().nth(1);
    let answer = answer.unwrap()["content"].as_str().unwrap();
    assert!(answer.ends_with("[example.org](https://www.example.org/notes_%28all%29)"));
    released(runtime);
}

/// OpenAI refuses a search whose reasoning is missing, so the two go back
/// together or not at all.
#[test]
fn openai_gets_no_search_without_the_reasoning_before_it() {
    let text = String::from_utf8(OPENAI_CALL.to_vec()).unwrap();
    let bare = text.replace(r#","encrypted_content":"synthetic-encrypted-mixed""#, "");
    let server = Server::start(vec![
        Reply::stream(bare.as_bytes()),
        Reply::stream(OPENAI_TEXT),
    ]);
    let runtime = Runtime::start(Config::default()).unwrap();
    let mut provider = responses(&server);
    let ended = run_responses(&runtime, &mut provider, |_, _| {});
    assert_eq!(ended.outcome, Ok(()), "{:?}", provider.failure());
    let bodies = bodies(&server, 2);
    assert_eq!(
        types(&bodies[1]["input"]),
        ["message", "function_call", "function_call_output"]
    );
    released(runtime);
}

#[test]
fn openai_is_not_asked_again_after_a_search() {
    let text = String::from_utf8(OPENAI.to_vec()).unwrap();
    let asked = text.find("\"type\":\"web_search_call\"").unwrap();
    let early = text[..asked].rfind("event: ").unwrap();
    let late = asked + text[asked..].find("event: ").unwrap();
    let runtime = Runtime::start(Config::default()).unwrap();
    for (cut, attempts) in [(early, 2), (late, 1)] {
        let server = Server::start(vec![
            Reply::stream(&text.as_bytes()[..cut]),
            Reply::stream(OPENAI),
        ]);
        let mut provider = responses(&server);
        let ended = run_responses(&runtime, &mut provider, |_, _| {});
        assert_eq!(ended.outcome.is_ok(), attempts == 2);
        assert_eq!(provider.attempts(), attempts);
    }
    released(runtime);
}
