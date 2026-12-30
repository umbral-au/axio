use super::*;
use crate::project::fixture;
#[cfg(unix)]
use {serde_json::json, std::fs};

#[test]
fn a_turn_of_another_agent_comes_back_to_that_agent() {
    let data = fixture();
    let sent = run::About {
        mode: Mode::Review,
        prompt: "hello".into(),
        shown: Vec::new(),
        project: data.to_path_buf(),
        session: None,
        used: "Reef".into(),
        started: SystemTime::now(),
        web_search: false,
        agent: Some(crate::agents::tests::plan(&["review"]).who()),
        known: true,
    };
    let mut turn = run::Run::create(&data, &sent, &[]).unwrap().0;
    turn.leave();
    let dir = run::left(&data).unwrap().remove(0);
    let mut agent = Agent::default();
    agent.attach(&dir).unwrap();
    assert!(!agent.unreadable());
    assert_eq!(agent.choice.agent.as_ref().unwrap().id, "reef");
}

#[cfg(unix)]
#[test]
fn the_engine_hears_of_another_agent_only_through_the_folder() {
    let data = fixture();
    let started = json!({"type":"turn.started","session":"s-1","version":1});
    let ready = json!({"type":"agent.ready","agent":{"id":"codex","kind":"codex","name":"Codex"},"models":[{"id":"tide-1","efforts":["low"]}]});
    let script = format!(
        "echo \"$#\" > args; cp \"$run/about\" about; printf '%s\\n' '{started}' '{ready}'"
    );
    let mut agent = Agent {
        session: Some("s-1".into()),
        ..Default::default()
    };
    let plan = crate::agents::tests::plan(&["read"]);
    agent.choice.agent = crate::agents::Other::read(&json!({"id":"reef","name":"Reef"}));
    let mut cmd = Command::new("/bin/sh");
    cmd.current_dir(&*data).env("AXIO_DIR", data.join("data"));
    cmd.args(["-c", &format!("run=\"$AXIO_DIR/runs/$1\"\n{script}")]);
    agent
        .start_other(cmd, Mode::ReadOnly, plan.who(), "go")
        .unwrap();
    // It only reads, but nobody else can check that.
    assert!(!agent.reviewing() && agent.needs_folder());
    let end = Instant::now() + Duration::from_secs(10);
    while agent.running() && Instant::now() < end {
        agent.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        !agent.needs_folder() && !agent.running(),
        "the turn has ended"
    );
    let args = fs::read_to_string(data.join("args")).unwrap();
    assert_eq!(args.trim(), "1", "its id and no session");
    let text = fs::read_to_string(data.join("about")).unwrap();
    assert!(text.contains("\"session\":\"s-1\""), "{text}");
}
#[cfg(unix)]
mod delivery {
    use super::*;
    use crate::agent::tests::harbour;
    use crate::project::Chat;
    const SENT: &str = "0e7c1a52-5b0e-4a1f-9a55-3f0d2c6b8e11";
    /// A chat that sent words and a picture to an agent, whose turn then wrote
    /// `events` and ended. The message left the box when the turn began.
    fn sent(events: &[Value]) -> Chat {
        let dir = fixture();
        let lines: String = events.iter().map(|e| format!("{e}\n")).collect();
        std::fs::write(dir.join("events"), lines).unwrap();
        let cmd = crate::agent::tests::stand_in(&dir, "cat events; exit 1");
        let mut chat = Chat::default();
        let message = Message {
            text: "Which reef is this?".into(),
            pictures: vec![crate::pictures::sample(8)],
        };
        (chat.agent)
            .start_other(cmd, Mode::Review, harbour(), message)
            .unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while chat.agent.running() {
            chat.agent.pump();
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
        chat
    }

    #[test]
    fn an_unreadable_event_cannot_undo_a_delivery_receipt() {
        for state in ["not_arrived", "arrived"] {
            let mut chat = sent(&[
                json!({"type":"turn.started","session":"bay","version":1}),
                json!({"type":"agent.delivery","message":SENT,"state":state}),
                json!({"type":"agent.delivery","message":SENT,"state":"bad"}),
            ]);
            let answer = chat.agent.history.last().unwrap();
            let arrived = state == "arrived";
            let expected = if arrived {
                Delivery::Arrived
            } else {
                Delivery::Unknown
            };
            assert_eq!(answer.other.as_ref().unwrap().message, Some(expected));
            assert_eq!(
                answer
                    .cause
                    .contains("can’t tell whether your message arrived"),
                !arrived
            );
            assert_eq!(chat.take_back(), None);
            chat.follow_ups
                .push_back(crate::project::FollowUp::new("And then?", 1));
            chat.turn_ended();
            assert!(chat.queue_paused());
        }
    }

    #[test]
    fn only_a_message_that_surely_did_not_arrive_comes_back() {
        let ends = |state: &str| {
            let mut events = vec![json!({"type":"turn.started","session":"bay","version":1})];
            if !state.is_empty() {
                events.push(json!({"type":"agent.delivery","message":SENT,"state":state}));
            }
            events.extend([
            json!({"type":"turn.ended","outcome":"failed"}),
            json!({"type":"result","version":1,"session":"bay","turn_outcome":"failed","outcome":"failed","exit_code":1,"cleanup":"complete","cause":"not_signed_in"}),
        ]);
            events
        };
        let mut wrong = ends("not_arrived");
        wrong[1]["message"] = json!("not-this-turn");
        let mut duplicate = ends("not_arrived");
        duplicate.insert(1, ends("arrived")[1].clone());
        for events in [wrong, duplicate] {
            let mut chat = sent(&events);
            let answer = chat.agent.history.last().unwrap();
            assert!(
                !answer.cause.contains("Nothing was sent"),
                "{}",
                answer.cause
            );
            assert_eq!(chat.take_back(), None);
        }
        // Without a first event the agent was never started.
        for events in [ends("not_arrived"), Vec::new()] {
            let mut chat = sent(&events);
            assert_eq!(chat.take_back(), Some(true));
            assert_eq!(chat.note, "Which reef is this?");
            assert_eq!(chat.cursor, chat.note.len());
            assert_eq!(chat.message().unwrap().pictures.len(), 1);
            assert_eq!(chat.recalled, None);
            // Once is enough, also after the user emptied the box.
            chat.clear_draft();
            assert_eq!(chat.take_back(), None);
            assert!(chat.note.is_empty());
        }
        for state in ["arrived", "unknown", ""] {
            let mut chat = sent(&ends(state));
            assert_eq!(chat.take_back(), None, "{state}");
            assert!(!chat.has_draft());
        }

        for state in ["unknown", ""] {
            let mut chat = sent(&ends(state));
            let answer = chat.agent.history.last_mut().unwrap();
            assert!(
                answer
                    .cause
                    .contains("can’t tell whether your message arrived"),
                "{}",
                answer.cause
            );
            assert!(!answer.cause.contains("Nothing was sent"));
            answer.status = "Complete";
            chat.follow_ups
                .push_back(crate::project::FollowUp::new("And then?", 1));
            chat.turn_ended();
            assert!(chat.queue_paused(), "a result cannot prove delivery");
        }
        // What the user wrote since stays, and the other one can be used again.
        let mut chat = sent(&ends("not_arrived"));
        chat.note = "Newer words".into();
        assert_eq!(chat.take_back(), Some(false));
        assert_eq!(
            (&*chat.note, chat.pictures.is_empty()),
            ("Newer words", true)
        );
        assert!(chat.retry_target(chat.agent.latest_id).is_some());

        // It was ahead of what still waits in the queue, which stays paused.
        let mut chat = sent(&ends("not_arrived"));
        chat.follow_ups
            .push_back(crate::project::FollowUp::new("And then?", 1));
        chat.turn_ended();
        assert_eq!(chat.take_back(), Some(true));
        assert!(chat.edits_queued() && chat.queue_paused());
        chat.pictures = Default::default();
        chat.queue().unwrap();
        assert_eq!(&*chat.follow_ups[0].text, "Which reef is this?");

        // Using it again from the conversation makes no second one.
        let mut chat = sent(&ends("not_arrived"));
        chat.take_back();
        chat.pictures = Default::default();
        assert!(chat.queue_for_retry(chat.agent.latest_id).is_err());
        assert!(chat.follow_ups.is_empty());
    }
}
