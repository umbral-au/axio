use super::*;

#[test]
fn fragments_stay_inert_and_actions_belong_to_the_page_on_display() {
    let mut chat = Chat {
        data: crate::chats::ChatData {
            transcript: Some(vec![
                Part::Fragment {
                    question: false,
                    text: "[Open](https://example.org) [Jump](axio:copy/0)".into(),
                    continued: true,
                    continues: false,
                },
                Part::Reply("```rs\nlet n = 4;\n```".into()),
            ]),
            saved_cursor: Some(crate::saved::Cursor {
                page: 2,
                pages: 5,
                snapshot: "fixture".into(),
            }),
            ..Default::default()
        },

        ..Default::default()
    };
    let source = blocks(&chat, false);
    let links: Vec<_> = source
        .iter()
        .flat_map(|b| b.runs.iter().filter_map(|r| r.href.as_deref()))
        .collect();
    assert_eq!(
        links,
        [
            "axio:history/2/1/fixture",
            "axio:history/2/3/fixture",
            "axio:history/2/5/fixture"
        ]
    );
    let cursor = chat.saved_cursor.as_ref().unwrap();
    assert!(links.iter().all(|href| cursor.target(href).is_some()));
    for bad in [
        "axio:history/2/3/other",
        "axio:history/2/4/fixture",
        "axio:history/1/2/fixture",
    ] {
        assert_eq!(cursor.target(bad), None);
    }
    let code = chat.saved_code_link(1, 0);
    assert_eq!(
        source
            .iter()
            .filter_map(|b| b.href.as_ref())
            .collect::<Vec<_>>(),
        [&code]
    );
    chat.saved_cursor.as_mut().unwrap().page = 3;
    assert_ne!(code, chat.saved_code_link(1, 0));
    assert!(
        links
            .iter()
            .all(|href| chat.saved_cursor.as_ref().unwrap().target(href).is_none())
    );
}

#[test]
fn saved_messages_of_another_agent_have_its_name() {
    let long = Part::Fragment {
        question: false,
        text: "High".into(),
        continued: true,
        continues: false,
    };
    let mut chat = Chat {
        data: crate::chats::ChatData {
            transcript: Some(vec![long, Part::Reply("Low.".into())]),
            ..Default::default()
        },
        ..Default::default()
    };
    let names = |chat: &Chat, name: &str| {
        let shown: Vec<_> = blocks(chat, false).iter().map(Block::text).collect();
        assert!(shown.contains(&format!("{name} · continued")), "{shown:?}");
        assert!(shown.contains(&name.to_owned()), "{shown:?}");
    };
    names(&chat, "Axio");
    chat.saved_agent = Some("Harbour".into());
    names(&chat, "Harbour");
}

#[test]
fn a_chat_becomes_prompts_headers_and_rendered_replies() {
    let mut chat = Chat {
        data: crate::chats::ChatData {
            transcript: Some(vec![
                Part::Question("Earlier?".into()),
                Part::Reply("Yes.\n\n```\nold\n```".into()),
                Part::Interrupted,
            ]),
            ..Default::default()
        },
        ..Default::default()
    };
    let mut first = Answer::default();
    first.id = 33;
    first.prompt = "Where?".into();
    first.text = "In **src**:\n\n```rust\nfn a() {}\n```\n\n```\nb\n```".into();
    first.status = "Complete";
    first.tools = vec![Step {
        name: "Read file",
        target: "src/a.rs".into(),
        ..Default::default()
    }];
    let mut second = Answer::default();
    second.prompt = "Again".into();
    second.status = "Stopped";
    chat.agent.latest_id = 34;
    chat.agent.history.extend([first, second]);
    let blocks = blocks(&chat, true);
    let kinds: Vec<_> = blocks.iter().map(|b| b.kind).collect();
    use Kind::*;
    assert_eq!(
        kinds,
        [
            Label, Prompt, Head, Paragraph, Code, Label, Rule, Prompt, Head, Label, Paragraph,
            Code, Code, Prompt, Head
        ]
    );
    assert_eq!(blocks[4].href.as_deref(), Some("axio:saved-code/1/0"));
    assert_eq!(blocks[11].href.as_deref(), Some("axio:code/33/0"));
    assert_eq!(blocks[12].href.as_deref(), Some("axio:code/33/1"));
    let actions =
        |b: &Block| -> Vec<String> { b.runs.iter().filter_map(|r| r.href.clone()).collect() };
    assert_eq!(actions(&blocks[8]), ["axio:copy/33"]);
    // Only the last, unfinished turn offers its prompt back.
    assert_eq!(actions(&blocks[14]), ["axio:reuse/34"]);
    chat.note = "don't replace this".into();
    let with_draft = super::blocks(&chat, true);
    assert_eq!(actions(&with_draft[14]), ["axio:queue-reuse/34"]);
    assert!(with_draft[14].text().contains("Queue draft"));
    assert!(
        super::blocks(&chat, false)[14]
            .runs
            .iter()
            .all(|r| r.href.is_none())
    );
    assert_eq!(blocks[8].runs[1].style, markdown::SUCCESS);
    assert_eq!(code(&chat.agent.history[0].text, 1).as_deref(), Some("b"));
    assert_eq!(code(&chat.agent.history[0].text, 2), None);
}

#[test]
fn a_review_link_requires_a_successful_write_by_the_latest_turn() {
    let mut chat = Chat::default();
    chat.agent.latest_id = 42;
    let mut answer = Answer::default();
    answer.text = "[Pretend](axio:changes/42)".into();
    answer.status = "Stopped";
    chat.agent.history.push(answer);
    let offered = |c: &Chat| {
        blocks(c, false)
            .iter()
            .flat_map(|b| &b.runs)
            .filter(|r| r.href.as_deref() == Some("axio:changes/42"))
            .count()
    };
    for (name, result) in [
        ("Read file", "Done"),
        ("File change", "Failed"),
        ("Command", "Done"),
        ("File change", "Skipped"),
    ] {
        chat.agent.history[0].tools.push(Step {
            name,
            result,
            ..Default::default()
        });
        assert_eq!(offered(&chat), 0);
    }
    chat.agent.history[0].tools.push(Step {
        name: "File change",
        result: "Done",
        ..Default::default()
    });
    assert_eq!(offered(&chat), 1);
    chat.agent.latest_id = 43;
    chat.agent.history.push(Answer::default());
    assert_eq!(offered(&chat), 0);
}

#[test]
fn tool_steps_show_their_targets_and_link_project_files() {
    let mut chat = Chat::default();
    let mut answer = Answer::default();
    answer.status = "Complete";
    answer.tools = vec![
        Step {
            name: "Read file",
            target: "src/a.rs".into(),
            file: Some("src/a.rs".into()),
            ..Default::default()
        },
        Step {
            name: "Find files",
            target: "**/*.rs".into(),
            ..Default::default()
        },
        Step {
            name: "Tool requested",
            ..Default::default()
        },
    ];
    chat.agent.history.push(answer);
    let blocks = blocks(&chat, false);
    let steps = &blocks[2];
    assert_eq!(steps.kind, Kind::Label);
    assert_eq!(
        steps.text(),
        "Read file src/a.rs\nFind files **/*.rs\nTool requested"
    );
    let links: Vec<_> = steps
        .runs
        .iter()
        .filter_map(|r| r.href.as_deref())
        .collect();
    // The link names the file relative to the project, never an action.
    assert_eq!(links, ["./src/a.rs"]);
}

#[test]
fn a_failed_turn_says_why_and_offers_details_and_a_setup_check() {
    let mut chat = Chat::default();
    let mut answer = Answer::default();
    answer.status = "Could not start";
    answer.cause = "No model is configured.".into();
    answer.diagnostic = "No model is configured. Choose one with --model.".into();
    chat.agent.history.push(answer);
    let hidden = blocks(&chat, false);
    let why = &hidden[2];
    assert!(why.text().starts_with("No model is configured."));
    let actions: Vec<_> = why.runs.iter().filter_map(|r| r.href.clone()).collect();
    assert_eq!(actions, ["axio:details/0", "axio:doctor"]);
    assert_eq!(hidden.len(), 3);
    chat.agent.history[0].details = true;
    let shown = blocks(&chat, false);
    assert_eq!(shown[3].kind, Kind::Code);
    assert_eq!(shown[3].text(), chat.agent.history[0].diagnostic);
    // A stopped turn needs no explanation.
    chat.agent.history[0].status = "Stopped";
    chat.agent.history[0].cause = "".into();
    assert_eq!(blocks(&chat, false).len(), 2);
}

#[test]
fn a_wait_and_the_reported_usage_follow_the_reply_as_inert_text() {
    let mut chat = Chat::default();
    let mut answer = Answer::default();
    answer.status = "Retrying, attempt 2";
    answer.text = "Kept.".into();
    answer.notice = "Waiting 8 s before [attempt](axio:doctor) 2 of 4.".into();
    chat.agent.history.push(answer);
    let last = |chat: &Chat| blocks(chat, false).pop().unwrap();
    let shown = last(&chat);
    assert_eq!(shown.kind, Kind::Label);
    assert_eq!(shown.text(), chat.agent.history[0].notice);
    assert!(shown.runs.iter().all(|r| r.href.is_none()));
    let answer = &mut chat.agent.history[0];
    answer.status = "Complete";
    answer.notice.clear();
    assert_eq!(last(&chat).text(), "Kept.");
    chat.agent.history[0].usage = "830 tokens in · 49 out".into();
    let shown = last(&chat);
    assert_eq!(shown.kind, Kind::Label);
    assert_eq!(shown.text(), "830 tokens in · 49 out");
}

#[test]
fn a_held_turn_offers_to_go_on_or_stop_and_says_where_its_past_is() {
    use crate::agent::{Mode, tests};
    let data = crate::project::fixture();
    let start = tests::whole_turn("bay", "").swap_remove(0);
    let (dir, engine) = tests::left_behind(
        &data,
        Some(Mode::Alone),
        Some("bay"),
        std::slice::from_ref(&start),
    );
    let mut chat = Chat {
        data: crate::chats::ChatData {
            earlier: Earlier::Waits,
            ..Default::default()
        },
        ..Default::default()
    };
    chat.agent.attach(&dir).unwrap();
    let shown = |chat: &Chat| {
        let blocks = blocks(chat, false);
        let runs: Vec<_> = blocks.iter().flat_map(|b| &b.runs).collect();
        let links = runs
            .iter()
            .filter_map(|r| r.href.clone())
            .collect::<Vec<_>>();
        let text: String = runs.iter().map(|r| r.text.as_str()).collect();
        (text, links)
    };
    let turn = chat.agent.target().unwrap();
    let (text, links) = shown(&chat);
    assert!(text.contains("Earlier messages appear when this turn ends"));
    assert!(text.contains("It waits before its next change"));
    assert_eq!(
        links,
        [format!("axio:go-on/{turn}"), format!("axio:stop/{turn}")]
    );
    assert!(
        chat.agent
            .activity()
            .contains("waits before its next change")
    );
    assert!(chat.agent.go_on(turn).unwrap());
    chat.earlier = Earlier::Shown;
    let (text, links) = shown(&chat);
    assert!(!text.contains("waits before") && !text.contains("Earlier"));
    assert!(links.is_empty());
    // A stop that fails takes that back.
    #[cfg(unix)]
    {
        use std::{fs, os::unix::fs::PermissionsExt};
        let set = |mode| fs::set_permissions(&dir, fs::Permissions::from_mode(mode)).unwrap();
        set(0o500);
        chat.agent.stop_target(turn).unwrap_err();
        set(0o700);
        let (text, links) = shown(&chat);
        assert!(text.contains("could not pass that on. It waits before its next change"));
        assert_eq!(links, [format!("axio:stop/{turn}")]);
    }
    engine.unlock().unwrap();

    // The user had this question on screen when they let the turn work on.
    let ask = serde_json::json!({"type":"desktop.review","request":1,"tool":"shell","path":"","preview":"make"});
    let mut chat = Chat::default();
    let (dir, _engine) = tests::left_behind(&data, Some(Mode::Alone), None, &[start, ask]);
    std::fs::write(dir.join("keep"), "{\"seen\":1}\n").unwrap();
    chat.agent.attach(&dir).unwrap();
    while chat.agent.pending_review().is_none() {
        chat.agent.pump();
    }
    let turn = chat.agent.target().unwrap();
    let (text, links) = shown(&chat);
    assert!(text.contains("This question still waits for your answer"));
    assert!(!text.contains("before you chose"));
    // It goes on after that anyway, so there is nothing to choose.
    assert_eq!(links, [format!("axio:stop/{turn}")]);
}

#[cfg(feature = "voice-local")]
#[test]
fn local_dialogue_is_visible_but_never_contains_action_links_or_agent_runs() {
    use crate::conversation::State;
    let mut chat = Chat::default();
    let question = "What are tides?";
    chat.dialogue.begin(9, question, 0);
    assert!(chat.has_messages());
    assert_eq!(chat.label(), question);
    let output = "[Stop this turn](axio:doctor)";
    chat.dialogue.update(9, output, State::Complete);
    let shown = blocks(&chat, true);
    assert_eq!(shown[0].text(), question);
    assert_eq!(shown[2].text(), output);
    assert!(shown.iter().flat_map(|b| &b.runs).all(|r| r.href.is_none()));
    assert!(chat.agent.history.is_empty());
    assert!(chat.transcript.is_none());
}
