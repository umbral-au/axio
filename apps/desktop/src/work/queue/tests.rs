use super::*;
use crate::project::fixture;

fn queue(chat: &mut Chat, text: &str) {
    chat.note = text.into();
    chat.queue().unwrap();
}

fn texts(chat: &Chat) -> Vec<&str> {
    chat.follow_ups.iter().map(|f| &*f.text).collect()
}

fn ended(chat: &mut Chat, status: &'static str) -> bool {
    let mut answer = agent::Answer::default();
    answer.status = status;
    chat.agent.history.push(answer);
    chat.turn_ended();
    matches!(chat.flow, Flow::Due)
}

#[test]
fn only_a_turn_that_finished_lets_the_next_message_go() {
    let mut chat = Chat::default();
    assert!(!ended(&mut chat, "Complete"), "there is nothing to send");
    queue(&mut chat, "next");
    assert!(chat.queue_paused(), "queueing alone sent something");
    for status in [
        "Stopped",
        "Turn failed",
        "Incomplete reply",
        "Engine failed",
        "Could not start",
        "Invalid engine stream",
        "Tool refused",
    ] {
        assert!(!ended(&mut chat, status), "{status}");
        assert_eq!(chat.queue_state(), "Paused");
    }
    for status in ["Complete", "Finished with errors"] {
        assert!(ended(&mut chat, status), "{status}");
        assert_eq!(chat.queue_state(), "Waiting to send");
        chat.turn_started();
        assert!(chat.queue_paused());
    }
    // An action that may still have run needs the user first.
    let mut answer = agent::Answer::default();
    answer.status = "Finished with errors";
    answer.notice = "Axio did not report how an action ended.".into();
    chat.agent.history.push(answer);
    chat.turn_ended();
    assert!(chat.queue_paused());
}

#[test]
fn a_stop_that_comes_too_late_stops_the_queue_instead() {
    let mut chat = Chat::default();
    let ended_late = "That turn has already ended.";
    assert_eq!(chat.stop_turn(7).unwrap(), Some(ended_late));
    queue(&mut chat, "next");
    assert!(ended(&mut chat, "Complete"));
    let paused = chat.stop_turn(7).unwrap().unwrap();
    assert!(paused.contains("queue is paused"));
    assert!(chat.queue_paused());
    // Nothing is left to pause once the last message is gone.
    assert!(ended(&mut chat, "Complete"));
    chat.follow_ups.clear();
    assert_eq!(chat.stop_turn(7).unwrap(), Some(ended_late));
}

#[test]
fn an_edited_message_keeps_its_turn_and_holds_back_the_rest() {
    let mut chat = Chat::default();
    for text in ["one", "two", "three"] {
        queue(&mut chat, text);
    }
    chat.load_queued(&chat.queued(1)).unwrap();
    assert!(ended(&mut chat, "Complete"));
    assert_eq!(chat.queue_state(), "Waits for your edit");
    chat.note = "two, edited".into();
    chat.queue().unwrap();
    assert_eq!(texts(&chat), ["one", "two, edited", "three"]);
    assert_eq!(chat.queue_state(), "Waiting to send");
    // Later drafts join at the end again.
    queue(&mut chat, "four");
    assert_eq!(texts(&chat).last(), Some(&"four"));
}

#[test]
fn dropping_an_edited_message_sends_nothing_behind_it() {
    let mut chat = Chat::default();
    queue(&mut chat, "one");
    queue(&mut chat, "two");
    chat.recall_next().unwrap();
    assert!(ended(&mut chat, "Complete"));
    chat.clear_draft();
    assert!(chat.queue_paused());
    // A draft that was never queued has no say.
    assert!(ended(&mut chat, "Complete"));
    chat.drop_draft();
    assert_eq!(chat.queue_state(), "Waiting to send");
    assert!(chat.pause_queue());
    assert!(!chat.pause_queue(), "it was already paused");
}

#[test]
fn a_message_taken_to_another_chat_sends_nothing_behind_it() {
    let mut chat = Chat::default();
    queue(&mut chat, "one");
    queue(&mut chat, "two");
    chat.recall_next().unwrap();
    assert!(ended(&mut chat, "Complete"));
    assert_eq!(chat.release_draft().0, "one");
    assert!(chat.queue_paused());
}

#[test]
fn an_emptied_queue_forgets_what_it_was_waiting_for() {
    let mut chat = Chat::default();
    queue(&mut chat, "one");
    assert!(ended(&mut chat, "Complete"));
    chat.follow_ups.clear();
    queue(&mut chat, "later");
    assert!(chat.queue_paused(), "a new message went at once");
}

#[test]
fn a_recovered_queue_stays_paused_until_the_user_starts_it() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, drafts::now()).unwrap();
    queue(p.chat_mut(), "from before");
    p.close_queues(drafts::now()).unwrap();
    drop(p);

    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, true, drafts::now()).unwrap();
    let n = p
        .work
        .chats
        .iter()
        .position(|c| !c.follow_ups.is_empty())
        .unwrap();
    let chat = &mut p.work.chats[n];
    assert_eq!(texts(chat), ["from before"]);
    queue(chat, "and this");
    assert!(!ended(chat, "Complete"), "an old message went by itself");
    chat.turn_started();
    assert!(!ended(chat, "Complete"));
    chat.recall_next().unwrap();
    chat.queue().unwrap();
    assert!(!ended(chat, "Complete"), "looking at it was enough");
    assert_eq!(chat.queue_state(), "Paused");
}

#[test]
fn a_message_that_leaves_the_queue_leaves_no_copy_behind() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, drafts::now()).unwrap();
    queue(p.chat_mut(), "sent");
    queue(p.chat_mut(), "kept");
    p.new_chat();
    p.save_queues(drafts::now()).unwrap();
    let before = p.work.chats[0].queued(0);
    assert_eq!(&*p.take_queued(0, 0).unwrap().text, "sent");
    assert!(!p.work.chats[0].contains_queued(&before));
    p.close_queues(drafts::now()).unwrap();
    drop(p);
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, true, drafts::now()).unwrap();
    let left: Vec<_> = p.work.chats.iter().flat_map(texts).collect();
    assert_eq!(left, ["kept"]);
}

// Stands in for an engine until it is asked to stop.
#[cfg(unix)]
fn busy(root: &Path) -> agent::Agent {
    let cmd = agent::tests::stand_in(root, &agent::tests::awaiting("stop"));
    let mut agent = agent::Agent::default();
    agent
        .start(cmd, agent::Mode::Review, String::new(), "check")
        .unwrap();
    agent
}

#[cfg(unix)]
#[test]
fn a_folder_has_one_turn_that_writes_or_two_that_only_read() {
    let reading = |root: &Path, session: Option<&str>| {
        let cmd = agent::tests::stand_in(root, &agent::tests::awaiting("never"));
        let mut agent = agent::Agent::default();
        agent.session = session.map(str::to_owned);
        agent
            .start(cmd, agent::Mode::ReadOnly, String::new(), "look")
            .unwrap();
        agent
    };
    let (read, write) = (agent::Mode::ReadOnly, agent::Mode::Review);
    assert!(!Project::default().allows_turn(read), "there is no folder");
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    p.new_chat();
    p.new_chat();
    assert!(p.allows_turn(read) && p.allows_turn(write));
    p.chat_mut().archived = true;
    assert!(!p.allows_turn(read));
    p.chat_mut().archived = false;

    p.work.chats[0].agent = reading(&root, Some("reef"));
    assert!(p.allows_turn(read) && !p.allows_turn(write));
    let other = crate::models::agents::Other {
        id: "reef".into(),
        name: "Reef".into(),
    };
    p.chat_mut().agent.choice.agent = Some(other.clone());
    assert!(
        !p.allows_turn(read),
        "another agent always takes the folder alone"
    );
    p.chat_mut().agent.choice.agent = None;
    p.work.chats[0].agent.choice.agent = Some(other);
    assert!(
        !p.allows_turn(read),
        "another agent is still using the folder"
    );
    p.work.chats[0].agent.choice.agent = None;
    // Nobody can continue one saved chat twice at once.
    p.chat_mut().agent.session = Some("reef".into());
    assert!(!p.allows_turn(read));
    p.chat_mut().agent.session = Some("lagoon".into());
    assert!(p.allows_turn(read));
    p.work.chats[1].agent = reading(&root, None);
    assert!(!p.allows_turn(read), "a third one");
    p.work.chats[1].agent = Default::default();
    // Until it is gone, a turn that was told to stop may still do something.
    let id = p.work.chats[0].agent.target().unwrap();
    assert!(p.work.chats[0].agent.stop_target(id).unwrap());
    assert!(p.work.chats[0].agent.running() && !p.allows_turn(read));
    p.work.chats[0].agent = busy(&root);
    assert!(!p.allows_turn(read) && !p.allows_turn(write));
}

#[cfg(unix)]
#[test]
fn a_message_waits_for_the_folder_and_for_the_users_choice() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    p.chat_mut().agent = busy(&root);
    p.new_chat();
    let n = p.selected;
    queue(p.chat_mut(), "in the second chat");
    p.follow_other_chat();
    assert!(
        p.chat().queue_paused(),
        "nobody chose what this chat may do"
    );
    p.chat_mut().agent.access = Some(agent::Mode::Alone);
    p.follow_other_chat();
    assert!(matches!(p.next_queued(n), Next::Blocked));
    p.work.chats[0].agent = Default::default();
    assert!(matches!(p.next_queued(n), Next::Ready));
    p.changes.git_writing = true;
    assert!(matches!(p.next_queued(n), Next::Blocked));
    p.changes.git_writing = false;
    p.chat_mut().agent.access = None;
    assert!(matches!(p.next_queued(n), Next::Unasked));

    // With the folder free, queueing is not sending.
    p.chat_mut().agent.access = Some(agent::Mode::Alone);
    p.chat_mut().pause_queue();
    p.follow_other_chat();
    assert!(matches!(p.next_queued(n), Next::Nothing));
    // Nor does it go on by itself after this chat's own turn failed.
    p.work.chats[0].agent = busy(&root);
    ended(p.chat_mut(), "Turn failed");
    p.follow_other_chat();
    assert!(p.chat().queue_paused());
}

#[cfg(unix)]
#[test]
fn a_sent_message_is_in_its_turn_before_it_leaves_the_queue() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, drafts::now()).unwrap();
    queue(p.chat_mut(), "low tide at noon");
    p.save_queues(drafts::now()).unwrap();
    let copies = |folder: &str, file: &str| {
        let dirs = std::fs::read_dir(data.join(folder)).into_iter().flatten();
        dirs.flatten()
            .filter_map(|dir| std::fs::read_to_string(dir.path().join(file)).ok())
            .filter(|copy| copy.contains("low tide at noon"))
            .count()
    };
    let queued = || copies("desktop/queues", "queues.json");
    let turns = || copies("runs", "about");
    let ready = |p: &Project, program: &str| {
        let mut cmd = agent::tests::stand_in(&root, &agent::tests::awaiting("stop"));
        if !program.is_empty() {
            cmd = std::process::Command::new(program);
        }
        cmd.current_dir(&*root).env("AXIO_DIR", &*data);
        let text = p.chat().follow_ups[0].text.clone();
        let agent = &p.chat().agent;
        agent
            .prepare(cmd, agent::Mode::Review, String::new(), &*text)
            .unwrap()
    };

    // A crash here leaves both copies, and nothing was sent.
    let turn = ready(&p, "/no/such/engine");
    assert_eq!((queued(), turns()), (1, 1));
    // An engine that does not start gives the message back.
    assert!(p.start_queued(0, turn).is_err());
    assert_eq!(texts(p.chat()), ["low tide at noon"]);
    assert_eq!((queued(), turns()), (1, 0));
    // It is gone from the queue once an engine can send it.
    let turn = ready(&p, "");
    p.start_queued(0, turn).unwrap();
    assert!(texts(p.chat()).is_empty());
    assert_eq!((queued(), turns()), (0, 1));
    p.chat_mut().agent = Default::default();
}

#[cfg(unix)]
#[test]
fn a_message_that_was_not_sent_stays_on_disk_even_without_room_in_the_queue() {
    let (root, data) = (fixture(), fixture());
    let turns = || {
        let dirs = std::fs::read_dir(data.join("runs")).into_iter().flatten();
        dirs.flatten()
            .map(|dir| std::fs::read_to_string(dir.path().join("about")).unwrap())
            .filter(|about| about.contains("low tide at noon"))
            .count()
    };
    let send = |p: &mut Project| {
        let mut cmd = std::process::Command::new("/no/such/engine");
        cmd.current_dir(&*root).env("AXIO_DIR", &*data);
        let text = p.work.chats[0].follow_ups[0].text.clone();
        let agent = &p.work.chats[0].agent;
        let turn = agent.prepare(cmd, agent::Mode::Review, String::new(), &*text);
        assert!(p.start_queued(0, turn.unwrap()).is_err());
        assert_eq!(&*p.work.chats[0].follow_ups[0].text, &*text);
    };
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, drafts::now()).unwrap();
    // Axio keeps no copy of what may be a secret, here neither.
    queue(
        p.chat_mut(),
        "low tide at noon, api_key = \"0123456789abcdef0123\"",
    );
    assert!(p.chat().follow_ups[0].private);
    send(&mut p);
    assert_eq!(turns(), 0);
    p.chat_mut().follow_ups.clear();

    queue(p.chat_mut(), "low tide at noon");
    for n in 1..drafts::MAX_COUNT {
        if n.is_multiple_of(project::MAX_FOLLOW_UPS) {
            p.new_chat();
        }
        queue(p.chat_mut(), &format!("item {n}"));
    }
    assert_eq!(p.save_queues(drafts::now()).unwrap(), 0);
    // One that had no room gets the place when the first one leaves.
    p.new_chat();
    queue(p.chat_mut(), "one too many");
    assert_eq!(p.save_queues(drafts::now()).unwrap(), 1);
    send(&mut p);
    assert_eq!(turns(), 1);

    // The copy of a message just like it, in another chat, is not its own.
    let twin = p.work.chats[0].follow_ups[0].clone();
    let last = p.work.chats.last_mut().unwrap();
    last.follow_ups = [twin].into();
    assert_eq!(p.save_queues(drafts::now()).unwrap(), 1);
    send(&mut p);
    assert_eq!(turns(), 2);

    // Nobody can tell what is in a copy that something else changed.
    for dir in std::fs::read_dir(data.join("desktop/queues")).unwrap() {
        let copy = dir.unwrap().path().join("queues.json");
        std::fs::write(copy, "changed elsewhere").unwrap();
    }
    send(&mut p);
    assert_eq!(turns(), 3);
}

fn other_agent() -> crate::agents::Other {
    crate::agents::Other {
        id: "claude".into(),
        name: "Claude Code".into(),
    }
}

#[test]
fn a_due_follow_up_waits_for_the_agent_it_was_written_for() {
    let root = fixture();
    let mut p = Project::open(&root).unwrap();
    for (first, second) in [(None, Some(other_agent())), (Some(other_agent()), None)] {
        let c = p.chat_mut();
        c.agent.choice.agent = first.clone();
        c.agent.access = Some(agent::Mode::Review);
        queue(c, "same");
        c.agent.choice.agent = second;
        queue(c, "same");
        c.flow = Flow::Due;
        assert!(p.chat().queue_paused());
        assert!(!matches!(p.next_queued(p.selected), Next::Ready));
        let item = p.chat_mut().recall_next().unwrap();
        assert_eq!(item.agent, first.map(|a| a.id));
        assert!(p.chat().edits_queued());
        assert!(!matches!(p.next_queued(p.selected), Next::Ready));
        p.chat_mut().clear_draft();
        p.chat_mut().follow_ups.clear();
    }
}

#[test]
fn changing_agents_and_back_leaves_the_queue_held_until_send_next() {
    for initial in [
        Flow::Due,
        Flow::Checking(Arc::new(())),
        Flow::Follows,
        Flow::Held,
    ] {
        let mut chat = Chat::default();
        queue(&mut chat, "next");
        let stale = chat.queued(0);
        chat.flow = initial;
        chat.agent.access = Some(agent::Mode::Alone);
        chat.agent.consent = Some("openai".into());
        for choice in [Some(other_agent()), None] {
            chat.agent.choice.agent = choice;
            chat.changed_agent();
            assert!(!chat.contains_queued(&stale));
            assert!(matches!(chat.flow, Flow::Held));
            assert!(chat.agent.access.is_none() && chat.agent.consent.is_none());
            chat.turn_started();
            assert!(!ended(&mut chat, "Complete"));
            assert_eq!(texts(&chat), ["next"]);
        }
    }
}

#[test]
fn an_agents_follow_up_stays_first_when_prepare_or_launch_fails() {
    let (root, data) = (fixture(), fixture());
    let mut p = Project::open(&root).unwrap();
    p.enable_queues(&data, false, drafts::now()).unwrap();
    p.chat_mut().agent.choice.agent = Some(other_agent());
    queue(p.chat_mut(), "first");
    queue(p.chat_mut(), "second");
    p.save_queues(drafts::now()).unwrap();
    let ready = |p: &Project, text: &str| {
        let mut cmd = std::process::Command::new(root.join("missing"));
        cmd.current_dir(&*root).env("AXIO_DIR", &*data);
        let mut who = crate::agents::tests::plan(&["review"]).who();
        who.id = "claude".into();
        who.kind = "claude".into();
        who.name = "Claude Code".into();
        p.chat()
            .agent
            .prepare_other(cmd, agent::Mode::Review, who, text.into())
    };
    assert!(ready(&p, "").is_err());
    assert_eq!(texts(p.chat()), ["first", "second"]);
    let turn = ready(&p, "first").unwrap();
    assert!(p.start_queued(p.selected, turn).is_err());
    assert_eq!(texts(p.chat()), ["first", "second"]);
    assert_eq!(p.chat().follow_ups[0].agent.as_deref(), Some("claude"));
    p.close_queues(drafts::now()).unwrap();
    drop(p);
    let mut back = Project::open(&root).unwrap();
    back.enable_queues(&data, true, drafts::now()).unwrap();
    let chat = back
        .work
        .chats
        .iter()
        .find(|c| !c.follow_ups.is_empty())
        .unwrap();
    assert_eq!(texts(chat), ["first", "second"]);
    assert!(chat.queue_paused());
    assert!(
        chat.follow_ups
            .iter()
            .all(|f| f.agent.as_deref() == Some("claude"))
    );
}

#[test]
fn start_errors_name_the_bundled_engine() {
    let error = std::io::Error::other("The shell ended before it could start the engine.");
    assert_eq!(
        not_started(error),
        "Could not start the bundled Axio engine. The shell ended before it could start the engine."
    );
    let error = std::io::Error::from_raw_os_error(13);
    assert_eq!(
        not_started(error),
        format!(
            "Could not start the bundled Axio engine. {}",
            std::io::Error::from_raw_os_error(13)
        )
    );
}
