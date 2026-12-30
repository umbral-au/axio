use super::super::tests::{harbour, left_behind, left_by_other, whole_turn};
use super::*;
use crate::markdown::Kind;
use crate::project::{Chat, fixture};
use serde_json::json;
use std::fs::File;

mod notices;

const SENT: &str = "0e7c1a52-5b0e-4a1f-9a55-3f0d2c6b8e11";

/// A turn of another agent at work, whose record grows with each line.
struct Turn {
    chat: Chat,
    record: File,
    dir: PathBuf,
    // Unlocked, the turn's process is gone.
    engine: Option<File>,
    // The last number that the process gave an item, also if its lines are lost.
    items: u64,
    // The same for what the user said meanwhile.
    steers: u64,
    _data: crate::project::Fixture,
}

// An agent that is still there would be given its whole time to stop.
impl Drop for Turn {
    fn drop(&mut self) {
        self.engine.take();
    }
}

impl Turn {
    fn new(mode: Mode) -> Self {
        let data = fixture();
        std::fs::write(data.join("notes.md"), "tide\n").unwrap();
        let (dir, engine) = left_by_other(&data, mode, None, &[]);
        let mut chat = Chat::default();
        chat.agent.attach(&dir).unwrap();
        let record = File::options()
            .append(true)
            .open(dir.join("record"))
            .unwrap();
        let mut turn = Self {
            chat,
            record,
            dir,
            engine: Some(engine),
            items: 0,
            steers: 0,
            _data: data,
        };
        turn.says(json!({"type":"turn.started","session":"bay","version":1}));
        turn
    }

    fn write(&mut self, line: &str) {
        use std::io::Write;
        writeln!(self.record, "{line}").unwrap();
        self.read();
    }

    fn says(&mut self, event: Value) {
        self.steers = self.steers.max(event["steer"].as_u64().unwrap_or(0));
        self.write(&event.to_string());
    }

    fn item(&mut self, kind: &str, id: u64, item: Value) {
        self.items = self.items.max(id);
        self.says(json!({"type":format!("item.{kind}"),"id":id,"item":item}));
    }

    // A step the agent began, or ended when it has a `status`.
    fn step(&mut self, id: u64, more: Value) {
        let mut item = json!({"type":"agent_step","kind":"run","title":"Run a command","target":"make","outside":false});
        for (key, value) in more.as_object().unwrap() {
            item[key] = value.clone();
        }
        let kind = if item["status"].is_null() {
            "started"
        } else {
            "completed"
        };
        self.item(kind, id, item);
    }

    // The rows below its last words.
    fn below(&self) -> Vec<String> {
        let blocks = crate::transcript::blocks(&self.chat, false);
        let last = |b: &crate::markdown::Block| b.text().contains("The tide");
        let at = blocks.iter().rposition(last).unwrap();
        blocks[at + 1..].iter().map(|b| b.text()).collect()
    }

    fn read(&mut self) {
        self.chat
            .agent
            .catch_up(Instant::now() + Duration::from_secs(10));
    }

    fn end(&mut self, outcome: &str, more: Value) {
        self.says(json!({"type":"turn.ended","outcome":outcome,"stop":null}));
        let code = match outcome {
            "completed" => 0,
            "interrupted" => 130,
            _ => 1,
        };
        let mut result = json!({"type":"result","version":1,"session":"bay","turn_outcome":outcome,"outcome":outcome,"exit_code":code,"cleanup":"complete","error":null,"cause":null,"next":null,"text":"","usage":null,"cost":null,"stop":null,"items":self.items,"steers":self.steers});
        for (key, value) in more.as_object().unwrap() {
            result[key] = value.clone();
        }
        self.says(result);
        self.gone();
    }

    /// The process ends, whatever it had said.
    fn gone(&mut self) {
        self.engine.take().unwrap().unlock().unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while self.chat.agent.running() {
            assert!(Instant::now() < end, "the turn did not end");
            self.chat.agent.pump();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn answer(&self) -> &Answer {
        self.chat.agent.history.last().unwrap()
    }

    fn answer_mut(&mut self) -> &mut Answer {
        self.chat.agent.history.last_mut().unwrap()
    }

    /// The conversation as text, a line for each block.
    fn shown(&self) -> String {
        let blocks = crate::transcript::blocks(&self.chat, !self.chat.agent.running());
        let texts: Vec<_> = blocks.iter().map(|block| block.text()).collect();
        texts.join("\n")
    }

    fn links(&self) -> Vec<String> {
        let blocks = crate::transcript::blocks(&self.chat, !self.chat.agent.running());
        let runs = blocks.iter().flat_map(|block| &block.runs);
        runs.filter_map(|run| run.href.clone()).collect()
    }

    fn broken(&self) -> bool {
        self.chat.agent.unreadable()
    }
}

#[test]
fn the_record_that_the_turns_process_writes_is_understood_whole() {
    let mut turn = Turn::new(Mode::Review);
    let record = include_str!("../../../../cli/tests/fixtures/agent-record.jsonl");
    let lines: Vec<_> = record.lines().collect();
    assert!(lines[0].contains("turn.started"));
    for line in &lines[1..] {
        turn.write(&line.replace("SESSION", "bay"));
        assert!(!turn.broken(), "{line}");
    }
    turn.gone();
    let answer = turn.answer();
    assert_eq!((answer.status, &*answer.cause), ("Complete", ""));
    assert_eq!(answer.text, "I tidy up.\n\nAll tidy.");
    let other = answer.other.as_ref().unwrap();
    assert!(other.can.plan && other.can.reasons && !other.can.steer);
    assert_eq!(other.models[0].efforts, ["low", "high"]);
    assert_eq!(other.message, Some(Delivery::Arrived));
    assert_eq!(answer.used, "Harbour · Default");
    assert!(answer.whole());
    let shown = turn.shown();
    for part in [
        "I tidy up.",
        "Read file notes.md · Done",
        "Command make tidy · Failed",
        "make: nothing to do",
        "All tidy.",
        "Plan · 1 of 2 done",
    ] {
        assert!(shown.contains(part), "{part}\n{shown}");
    }
    assert!(!shown.contains("Let me look"), "thoughts show");
    assert!(shown.find("I tidy up.") < shown.find("Read file"));
    assert!(shown.find("make tidy") < shown.find("All tidy."));
}

#[test]
fn the_agents_name_and_what_it_does_stand_above_its_reply() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(json!({"type":"agent.starting","name":"Harbour"}));
    assert!(
        turn.shown().contains("Harbour   Starting…"),
        "{}",
        turn.shown()
    );
    turn.says(json!({"type":"agent.ready","name":"Harbour","can":{"steer":true},"model":null,"models":[]}));
    assert_eq!(turn.answer().status, "Thinking");
    turn.item("started", 1, json!({"type":"message","text":""}));
    turn.says(json!({"type":"item.delta","id":1,"kind":"message","delta":"Low "}));
    assert_eq!(turn.answer().status, "Responding");
    for (id, kind, doing) in [
        (2, "read", "Reading a file"),
        (3, "search", "Searching"),
        (4, "edit", "Changing a file"),
        (5, "run", "Running a command"),
        (6, "web", "Opening a page"),
        (7, "other", "Working"),
    ] {
        turn.step(id, json!({"kind":kind}));
        assert_eq!(turn.answer().status, doing);
    }
    // The one that began last goes first, and the others still run.
    turn.step(7, json!({"kind":"other","status":"done"}));
    assert_eq!(turn.answer().status, "Opening a page");
    assert!(!turn.shown().contains("Axio"), "{}", turn.shown());
}

#[test]
fn each_kind_of_step_has_the_words_of_axios_own() {
    let mut turn = Turn::new(Mode::Review);
    let step = |kind, title, target| json!({"kind":kind,"title":title,"target":target});
    turn.step(1, step("read", "Read a file", "notes.md"));
    assert!(turn.shown().contains("Read file notes.md · running"));
    for (id, kind, status, line) in [
        (1, "read", "done", "Read file notes.md · Done"),
        (2, "search", "done", "Search files notes.md · Done"),
        (3, "edit", "done", "File change notes.md · Done"),
        (4, "run", "failed", "Command notes.md · Failed"),
        (5, "web", "declined", "Web page notes.md · Declined"),
        (
            6,
            "other",
            "interrupted",
            "Ask the harbour notes.md · Stopped",
        ),
        (7, "tides", "not_run", "Ask the harbour notes.md · Skipped"),
        (8, "run", "new", "Command notes.md · Outcome unknown"),
    ] {
        turn.step(id, step(kind, "Ask the harbour", "notes.md"));
        turn.step(
            id,
            json!({"kind":kind,"title":"Ask the harbour","target":"notes.md","status":status}),
        );
        assert!(turn.shown().contains(line), "{line}\n{}", turn.shown());
    }
    let links = turn.links();
    assert_eq!(links.iter().filter(|l| *l == "./notes.md").count(), 2);
    // Without a target its title says what it is.
    turn.step(
        9,
        json!({"kind":"edit","title":"Change 3 files","target":null}),
    );
    assert!(turn.shown().contains("Change 3 files · running"));
    // What may have changed a file makes the changes be read again.
    assert_eq!(turn.chat.agent.writes(), 4);
}

#[test]
fn a_step_changes_until_it_ends_and_the_last_event_counts() {
    let mut turn = Turn::new(Mode::Review);
    turn.step(1, json!({"target":"make"}));
    turn.item(
        "updated",
        1,
        json!({"type":"agent_step","kind":"run","title":"Run","target":"make test"}),
    );
    assert!(turn.shown().contains("Command make test · running"));
    turn.step(
        1,
        json!({"target":"make check","status":"done","output":"fine\n","omitted":1234}),
    );
    let shown = turn.shown();
    assert!(
        shown.contains("Command make check · Done   Show output"),
        "{shown}"
    );
    assert!(turn.answer_mut().toggle(1));
    let shown = turn.shown();
    assert!(
        shown.contains("fine\n[1,234 more bytes were left out]"),
        "{shown}"
    );
    assert_eq!(turn.answer().tools.len(), 1);
}

#[test]
fn a_place_outside_the_folder_is_named_and_never_linked() {
    let mut turn = Turn::new(Mode::Review);
    turn.step(1, json!({"kind":"read","target":"/etc/hosts","outside":true,"places":["/etc/hosts","/a","/b","/c"]}));
    let shown = turn.shown();
    assert!(
        shown.contains("outside this folder: /etc/hosts, /a, /b and 1 more"),
        "{shown}"
    );
    assert!(turn.links().iter().all(|link| !link.contains("hosts")));
    // Without a place there is nothing to warn of.
    turn.step(2, json!({"outside":true}));
    assert_eq!(turn.shown().matches("outside").count(), 1);
}

#[test]
fn what_a_helper_does_stays_apart_and_opens_on_its_own() {
    let mut turn = Turn::new(Mode::Review);
    let helper = json!({"id":"t/1","parent":null,"name":"Check the tests"});
    for id in 1..=8 {
        let mut step = json!({"kind":"read","target":format!("file {id}"),"status":"done"});
        if id % 2 == 0 {
            step["actor"] = helper.clone();
        }
        turn.step(id, json!({"kind":"read","actor":step["actor"]}));
        turn.step(id, step);
    }
    turn.step(9, json!({"actor":{"id":"t/2","name":""}}));
    let shown = turn.shown();
    assert!(
        shown.contains("Helper “Check the tests” · 4 steps   Show"),
        "{shown}"
    );
    assert!(
        shown.contains("A helper · 1 step · running   Show"),
        "{shown}"
    );
    assert!(shown.contains("file 1") && !shown.contains("file 2"));
    let link = turn
        .links()
        .into_iter()
        .find(|link| link.starts_with("axio:helper/"));
    assert_eq!(link.as_deref(), Some("axio:helper/0/2"));
    assert!(turn.answer_mut().toggle_helper(2));
    let shown = turn.shown();
    assert!(
        shown.contains("file 2") && shown.contains("file 8"),
        "{shown}"
    );
    assert!(shown.find("file 7") < shown.find("Helper") && !shown.contains("Command make"));
    assert!(turn.answer_mut().toggle_helper(2) && !turn.answer_mut().toggle_helper(1));
    assert!(!turn.shown().contains("file 2"));
}

#[test]
fn the_plan_moves_on_and_stays_as_a_list_after_the_turn() {
    let mut turn = Turn::new(Mode::Review);
    let plan = |done: usize, all: usize| {
        let state = |n| match n {
            n if n < done => "done",
            n if n == done => "active",
            _ => "pending",
        };
        let steps = (0..all).map(|n| json!({"text":format!("Part {n}"),"state":state(n)}));
        json!({"type":"agent.plan","steps":steps.collect::<Vec<_>>()})
    };
    turn.says(plan(1, 3));
    let other = turn.answer().other.as_ref().unwrap();
    assert_eq!(other.progress(), Some((1, 3)));
    assert_eq!(other.plan[1].progress, Progress::Active);
    assert!(
        !turn.shown().contains("Part 0"),
        "it is above the prompt while the turn runs"
    );
    turn.says(plan(9, 12));
    turn.end("completed", json!({}));
    let shown = turn.shown();
    assert!(
        shown.contains("Plan · 9 of 12 done   Show done steps"),
        "{shown}"
    );
    assert!(shown.contains("○ Part 11 · Not finished") && !shown.contains("Part 0"));
    assert!(turn.links().contains(&"axio:plan/0".to_owned()));
    turn.answer_mut().other.as_mut().unwrap().whole_plan = true;
    assert!(turn.shown().contains("✓ Part 0"));
}

#[test]
fn work_that_still_runs_is_named_with_a_way_to_stop_it() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(json!({"type":"agent.waiting","for":[{"title":"make watch"},{"title":"Check"}]}));
    let shown = turn.shown();
    assert!(
        shown.contains("Waiting for work that still runs: make watch, Check   Stop"),
        "{shown}"
    );
    let run = turn.chat.agent.target().unwrap();
    assert!(turn.links().contains(&format!("axio:stop/{run}")));
    assert_eq!(turn.answer().status, "Waiting");
    turn.says(json!({"type":"agent.waiting","for":[]}));
    assert!(!turn.shown().contains("Waiting"));
}

#[test]
fn usage_and_limits_are_what_the_agent_says_and_no_more() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(json!({"type":"agent.usage","input":12_345,"output":678,"cached":9,"context":{"used":50,"window":200},"cost":{"usd":0.1234,"source":"agent"}}));
    assert_eq!(
        turn.answer().usage,
        "12,345 tokens in (9 cached) · 678 out · 25% of its context used · Harbour says $0.1234"
    );
    // Numbers that are none, or cannot be, are left out.
    turn.says(json!({"type":"agent.usage","input":"12","output":-1,"cached":null,"context":{"used":9,"window":0},"cost":{"usd":-3,"source":"agent"}}));
    assert_eq!(turn.answer().usage, "");
    turn.says(json!({"type":"agent.usage","output":7,"cost":{"usd":1,"source":"estimate"}}));
    assert_eq!(turn.answer().usage, "7 tokens out");
    turn.says(json!({"type":"agent.limit","name":"5 hours","used_percent":79,"resets_at":null}));
    assert!(!turn.shown().contains("5 hours"));
    turn.says(json!({"type":"agent.limit","name":"5 hours","used_percent":92,"resets_at":null}));
    assert!(turn.shown().contains("5 hours: 92% used"));
}

#[test]
fn a_word_to_the_agent_stands_where_it_came_in() {
    let mut turn = Turn::new(Mode::Review);
    turn.step(1, json!({"target":"first","status":"done"}));
    let folder = run::Run::attach(&turn.dir).unwrap().0;
    assert_eq!(folder.steer(SENT, "Use the other one").unwrap(), 1);
    turn.says(json!({"type":"agent.delivery","steer":1,"state":"unknown"}));
    turn.step(2, json!({"target":"second","status":"done"}));
    let shown = turn.shown();
    assert!(shown.contains("can’t tell whether this arrived"), "{shown}");
    let at = |text: &str| shown.find(text).unwrap();
    assert!(at("first") < at("Use the other one") && at("Use the other one") < at("second"));
    turn.says(json!({"type":"agent.delivery","steer":1,"state":"arrived"}));
    assert!(turn.shown().contains("Delivered to Harbour"));
    assert_eq!(turn.shown().matches("Use the other one").count(), 1);
}

#[test]
fn each_cause_has_a_plain_sentence_and_a_next_step() {
    let causes = [
        ("not_installed", "Harbour isn’t on this computer."),
        ("too_old", "This version of Harbour is too old for Axio."),
        ("not_signed_in", "Harbour isn’t signed in."),
        ("start_timeout", "Harbour didn’t start in time."),
        ("silent", "The tide is out."),
        ("crashed", "The tide is out."),
        ("protocol", "Harbour sent something Axio couldn’t read"),
        (
            "limit",
            "Your Harbour limit is used up. The agent doesn’t say when",
        ),
        (
            "conversation_lost",
            "Harbour no longer has this conversation.",
        ),
        ("cannot_read_only", "Harbour can’t promise Read only."),
        ("folder_busy", "Another turn is at work in this folder."),
        ("too_large", "This message is too large for Harbour."),
        ("program_changed", "is not the one you allowed."),
        ("agent_error", "Harbour could not finish: The tide is out."),
        ("tides", "Harbour could not finish: The tide is out."),
    ];
    for (cause, sentence) in causes {
        let mut turn = Turn::new(Mode::Review);
        turn.says(json!({"type":"agent.delivery","message":SENT,"state":"not_arrived"}));
        turn.end("failed", json!({"cause":cause,"error":"The tide is out.","next":"Run `harbour login` in a terminal."}));
        let answer = turn.answer();
        assert_eq!((answer.status, answer.label()), ("Turn failed", "Failed"));
        assert!(answer.cause.contains(sentence), "{cause}: {}", answer.cause);
        assert!(
            answer
                .cause
                .contains("Nothing was sent. Run “harbour login” in a terminal."),
            "{}",
            answer.cause
        );
        assert!(turn.links().contains(&"axio:details/0".to_owned()));
        // Axio's own setup has nothing to do with it.
        assert!(!turn.shown().contains("Check setup"));
    }
}

#[test]
fn an_agent_that_did_not_get_the_message_is_not_told_as_one_at_work() {
    let warning = "Harbour ended in the middle of its work. The last step may have partly run";
    let why = "Axio could not start Harbour.";
    let next = "Check the path to Harbour.";
    for cause in ["crashed", "silent"] {
        for state in [Some("not_arrived"), Some("arrived"), Some("unknown"), None] {
            let mut turn = Turn::new(Mode::Review);
            if let Some(state) = state {
                turn.says(json!({"type":"agent.delivery","message":SENT,"state":state}));
            }
            turn.end("failed", json!({"cause":cause,"error":why,"next":next}));
            let words = &turn.answer().cause;
            if state == Some("not_arrived") {
                assert_eq!(words, &format!("{why} Nothing was sent. {next}"));
            } else {
                assert!(words.starts_with(warning), "{state:?}: {words}");
                assert!(words.ends_with(next) && !words.contains("Nothing was sent"));
            }
        }
        // The turn's process gave no reason.
        let mut turn = Turn::new(Mode::Review);
        turn.says(json!({"type":"agent.delivery","message":SENT,"state":"not_arrived"}));
        turn.end("failed", json!({"cause":cause}));
        assert_eq!(
            turn.answer().cause,
            "Harbour ended before it got your message. Nothing was sent."
        );
    }
}

#[test]
fn an_older_reason_does_not_put_an_unsent_message_in_the_middle_of_a_turn() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(json!({"type":"agent.delivery","message":SENT,"state":"not_arrived"}));
    let error = "Harbour ended in the middle of the turn.";
    turn.end("failed", json!({"cause":"crashed","error":error}));
    assert_eq!(
        turn.answer().cause,
        "Harbour ended before it got your message. Nothing was sent."
    );
}

#[test]
fn nothing_was_sent_does_not_outlast_a_later_word() {
    for cause in ["crashed", "limit"] {
        for (state, unsent) in [
            ("not_arrived", true),
            ("unknown", false),
            ("arrived", false),
        ] {
            let mut turn = Turn::new(Mode::Review);
            for delivery in [
                json!({"type":"agent.delivery","message":SENT,"state":"not_arrived"}),
                json!({"type":"agent.delivery","steer":1,"state":state}),
            ] {
                turn.says(delivery);
            }
            turn.end("failed", json!({"cause":cause}));
            let said = &turn.answer().cause;
            assert_eq!(
                said.contains("Nothing was sent."),
                unsent,
                "{state}: {said}"
            );
            let before = said.contains("before it got your message");
            assert_eq!(before, unsent && cause == "crashed", "{state}: {said}");
        }
    }
}

#[test]
fn the_spoken_end_of_a_turn_mentions_delivery_once() {
    for (state, outcome) in [
        ("unknown", "completed"),
        ("unknown", "failed"),
        ("not_arrived", "failed"),
        ("arrived", "completed"),
    ] {
        let mut turn = Turn::new(Mode::Review);
        turn.says(json!({"type":"agent.delivery","message":SENT,"state":state}));
        turn.end(outcome, json!({}));
        let answer = turn.answer();
        let spoken = crate::transcript::reply_announcement(&turn.chat, answer);
        assert!(spoken.contains(&answer.status.to_lowercase()), "{spoken}");
        assert_eq!(
            spoken.matches("can’t tell whether").count(),
            usize::from(state == "unknown"),
            "{spoken}"
        );
        assert_eq!(
            spoken.matches("Didn’t arrive").count(),
            usize::from(state == "not_arrived"),
            "{spoken}"
        );
    }
}

const OUTLIVES: &str = "A command of this agent may still be running.";

#[test]
fn a_turn_that_ends_without_its_own_report_says_what_may_still_run() {
    let started = || {
        let mut turn = Turn::new(Mode::Review);
        turn.says(json!({"type":"agent.starting","name":"Harbour"}));
        turn
    };
    // On Windows the system ends every command with the turn's process.
    let said = |turn: &Turn| {
        let said = turn.answer().cause.ends_with(OUTLIVES);
        assert_eq!(turn.shown().matches(OUTLIVES).count(), usize::from(said));
        said
    };
    let mut lost = started();
    lost.step(1, json!({}));
    lost.gone();
    assert_eq!(lost.answer().status, "Incomplete reply");
    assert!(lost.answer().cause.contains("lost touch with Harbour"));
    assert_eq!(said(&lost), cfg!(unix));

    // The user stopped it, and it did not get to its result.
    for ended in [false, true] {
        let mut turn = started();
        turn.chat.agent.stop().unwrap();
        if ended {
            turn.says(json!({"type":"turn.ended","outcome":"interrupted","stop":null}));
        }
        turn.gone();
        assert_eq!(turn.answer().status, "Stopped");
        assert!(
            turn.shown()
                .contains("Axio can’t tell whether this arrived. It wasn’t sent again."),
            "{}",
            turn.shown(),
        );
        assert_eq!(turn.answer().cause, if cfg!(unix) { OUTLIVES } else { "" });
        assert_eq!(said(&turn), cfg!(unix));
    }

    // An undelivered message cannot leave a command behind. A later word
    // might have reached the agent, even when the first message did not.
    for (later, may_run) in [("not_arrived", false), ("unknown", true), ("arrived", true)] {
        let mut turn = started();
        turn.says(json!({"type":"agent.delivery","message":SENT,"state":"not_arrived"}));
        turn.says(json!({"type":"agent.delivery","steer":1,"state":later}));
        turn.gone();
        assert_eq!(said(&turn), cfg!(unix) && may_run, "{later}");
        assert_eq!(
            turn.answer().cause.contains("partly run"),
            may_run,
            "{later}"
        );
    }

    // What is known of the message is not lost over it.
    for stopped in [false, true] {
        let mut turn = started();
        turn.says(json!({"type":"agent.delivery","message":SENT,"state":"unknown"}));
        if stopped {
            turn.chat.agent.stop().unwrap();
        }
        turn.gone();
        assert_eq!(said(&turn), cfg!(unix));
        let unsure = "Axio can’t tell whether your message arrived. It wasn’t sent again.";
        let lost = match stopped {
            true => "",
            false => {
                "Axio lost touch with Harbour in the middle of its work. The last step may have partly run, so check Changes. "
            }
        };
        if cfg!(unix) {
            assert_eq!(turn.answer().cause, format!("{lost}{unsure} {OUTLIVES}"));
        } else if stopped {
            let label = "Axio can’t tell whether this arrived. It wasn’t sent again.";
            assert!(turn.shown().contains(label), "{}", turn.shown());
        }
    }

    // It looked for all of it itself.
    for cleanup in ["complete", "unknown"] {
        let mut turn = started();
        turn.chat.agent.stop().unwrap();
        turn.end("interrupted", json!({"cleanup":cleanup}));
        assert!(!said(&turn), "{cleanup}: {}", turn.answer().cause);
    }
    // Another version of Axio may have reported it in words of its own.
    let mut newer = started();
    newer.write("{");
    assert!(newer.broken());
    newer.gone();
    assert!(!said(&newer), "{}", newer.answer().cause);
    // No agent was started yet.
    let mut early = Turn::new(Mode::Review);
    early.gone();
    assert!(!said(&early), "{}", early.answer().cause);
}

#[test]
fn nothing_was_sent_is_said_only_with_the_proof_for_it() {
    for (state, said) in [
        ("arrived", ""),
        ("unknown", "Axio can’t tell whether your message arrived."),
    ] {
        let mut turn = Turn::new(Mode::Review);
        turn.says(json!({"type":"agent.delivery","message":SENT,"state":state}));
        turn.end("failed", json!({"cause":"crashed"}));
        assert!(!turn.answer().cause.contains("Nothing was sent"));
        assert!(turn.answer().cause.contains(said));
    }
    // A result about cleanup cannot stand in for a delivery receipt.
    for (outcome, result) in [
        ("completed", json!({"cleanup":"unknown"})),
        (
            "interrupted",
            json!({"cause":"crashed","error":"Stopped after losing touch."}),
        ),
        ("failed", json!({"cause":"crashed"})),
    ] {
        let mut turn = Turn::new(Mode::Review);
        turn.says(json!({"type":"agent.delivery","message":SENT,"state":"unknown"}));
        turn.end(outcome, result);
        let shown = turn.shown();
        assert_eq!(
            shown
                .matches("can’t tell whether your message arrived")
                .count()
                + shown.matches("can’t tell whether this arrived").count(),
            1,
            "{shown}"
        );
    }
    // The process died before it could say how the turn ended.
    let mut turn = Turn::new(Mode::Review);
    turn.step(1, json!({}));
    turn.gone();
    let answer = turn.answer();
    assert_eq!(answer.status, "Incomplete reply");
    assert!(answer.cause.contains("lost touch with Harbour") && !answer.notice.is_empty());
    assert_eq!(answer.tools[0].result, "Outcome unknown");
}

#[test]
#[cfg(unix)]
fn a_limit_says_when_it_starts_over() {
    let mut turn = Turn::new(Mode::Review);
    // Far enough from now to name its day in every time zone.
    turn.says(json!({"type":"agent.limit","name":"Week","used_percent":100,"resets_at":4_102_488_000_u64}));
    turn.end("failed", json!({"cause":"limit"}));
    let cause = &turn.answer().cause;
    assert!(
        cause.contains("It starts over on ") && cause.contains(" at "),
        "{cause}"
    );
    // The time of one limit says nothing about another.
    for (used, full) in [(90, json!(100)), (100, json!(100)), (90, Value::Null)] {
        let mut turn = Turn::new(Mode::Review);
        turn.says(json!({"type":"agent.limit","name":"Week","used_percent":used,"resets_at":4_102_488_000_u64}));
        turn.says(
            json!({"type":"agent.limit","name":"5 hours","used_percent":full,"resets_at":null}),
        );
        turn.end("failed", json!({"cause":"limit"}));
        let cause = &turn.answer().cause;
        assert!(cause.contains("doesn’t say when it starts over"), "{cause}");
    }
}

#[test]
fn a_turn_that_only_read_says_what_that_kept_from_happening() {
    let mut turn = Turn::new(Mode::ReadOnly);
    turn.step(1, json!({"status":"declined"}));
    turn.says(json!({"type":"agent.notice","text":"Declined, as this turn may only read: Run a command."}));
    turn.end("completed", json!({}));
    assert!(turn.answer().only_read() && !turn.answer().finished());
    assert!(turn.links().contains(&"axio:access".to_owned()));
    assert!(turn.shown().contains("Declined, as this turn"));

    // What the agent's own rules turned down is its own business.
    let mut turn = Turn::new(Mode::Review);
    turn.step(1, json!({"status":"declined"}));
    turn.end("completed", json!({}));
    assert_eq!(turn.answer().status, "Complete");
}

#[test]
fn an_end_that_left_something_running_says_so() {
    for (cleanup, more) in [("incomplete", 0), ("unknown", 0), ("unknown", 30)] {
        let mut turn = Turn::new(Mode::Review);
        turn.says(json!({"type":"agent.delivery","message":SENT,"state":"arrived"}));
        turn.says(json!({"type":"agent.notice","text":"Still running, and ended: make watch."}));
        for n in 0..more {
            turn.says(json!({"type":"agent.notice","text":format!("Notice {n}")}));
        }
        turn.end("completed", json!({"cleanup":cleanup}));
        // Not green, and nothing goes on by itself after it.
        let answer = turn.answer();
        assert_eq!(answer.label(), "Unknown");
        assert!(!answer.finished() && !answer.complete());
        assert!(answer.cause.contains("may still run"), "{}", answer.cause);
        let shown = turn.shown();
        assert!(
            shown.contains("Still running, and ended: make watch."),
            "{shown}"
        );
        assert!(shown.contains("can’t tell whether everything that Harbour started"));
    }
    let mut turn = Turn::new(Mode::Review);
    turn.says(json!({"type":"agent.delivery","message":SENT,"state":"arrived"}));
    turn.end("interrupted", json!({}));
    assert_eq!(
        (turn.answer().status, &*turn.answer().cause),
        ("Stopped", "")
    );
}

#[test]
fn the_last_words_of_a_message_count_also_near_the_limit() {
    const PART: usize = LIMIT / 5;
    let mut turn = Turn::new(Mode::Review);
    let whole = |text: String| json!({"type":"message","text":text});
    for id in 1..=3 {
        turn.says(json!({"type":"item.completed","id":id,"item":whole("a".repeat(PART))}));
    }
    turn.says(json!({"type":"item.delta","id":4,"kind":"message","delta":"b".repeat(PART)}));
    turn.says(json!({"type":"item.completed","id":4,"item":whole("c".repeat(PART))}));
    assert!(turn.answer().text.ends_with('c'));
    assert!(!turn.shown().contains(NO_ROOM));
}

#[test]
fn hostile_text_is_cleaned_and_cut_wherever_it_shows() {
    let nasty = format!("a\u{202e}b\u{1b}[31mc\0\n{}", "x".repeat(100_000));
    let mut turn = Turn::new(Mode::Review);
    turn.step(
        1,
        json!({"title":nasty,"target":nasty,"places":[nasty],"actor":{"id":"h","name":nasty}}),
    );
    turn.step(
        2,
        json!({"kind":"other","title":nasty,"target":null,"status":"failed","output":nasty}),
    );
    turn.says(json!({"type":"agent.plan","steps":[{"text":nasty,"state":"later"},{"text":7}]}));
    turn.says(json!({"type":"agent.notice","text":nasty}));
    turn.says(json!({"type":"agent.waiting","for":[{"title":nasty}, 7, null]}));
    turn.says(json!({"type":"agent.limit","name":nasty,"used_percent":9999}));
    turn.end(
        "failed",
        json!({"cause":"agent_error","error":nasty,"next":nasty}),
    );
    let blocks = crate::transcript::blocks(&turn.chat, true);
    let short = blocks.iter().filter(|block| block.kind != Kind::Code);
    for block in short {
        let text = block.text();
        assert!(text.len() < 2500, "{} bytes", text.len());
        for hidden in ['\u{202e}', '\u{1b}', '\0'] {
            assert!(!text.contains(hidden), "{hidden:?} in {text}");
        }
    }
}

#[test]
fn events_this_version_does_not_know_change_nothing() {
    let mut turn = Turn::new(Mode::Review);
    turn.step(1, json!({}));
    for event in [
        json!({"type":"agent.tides","text":"x"}),
        json!({"type":"compaction.started"}),
        json!({"type":"item.started","id":2,"item":{"type":"painting"}}),
        json!({"type":"item.completed","id":2,"item":{"type":"reasoning","text":"hm"}}),
        json!({"type":"agent.plan"}),
        json!({"type":"agent.ready"}),
        json!({"type":"agent.waiting","for":7}),
    ] {
        turn.says(event.clone());
        assert!(!turn.broken(), "{event}");
    }
    assert_eq!(turn.answer().status, "Running a command");
}

#[test]
fn a_record_that_cannot_be_right_is_not_shown_as_if_it_were() {
    let step = |id: Value| json!({"type":"item.started","id":id,"item":{"type":"agent_step","kind":"run","title":"x"}});
    let result = json!({"type":"result","version":1,"session":"bay","turn_outcome":"completed","outcome":"completed","exit_code":0});
    for event in [
        json!([]),
        json!({"text":"no type"}),
        step(json!("2")),
        step(json!(-2)),
        step(json!(null)),
        // An older number that no step has.
        step(json!(3)),
        json!({"type":"item.delta","id":3,"kind":"message","delta":"x"}),
        json!({"type":"item.delta","id":9,"kind":"message","delta":7}),
        json!({"type":"agent.delivery","state":"arrived"}),
        json!({"type":"agent.delivery","message":SENT,"state":"maybe"}),
        json!({"type":"turn.started","session":"bay","version":1}),
        // Before the turn ended.
        result,
    ] {
        let mut turn = Turn::new(Mode::Review);
        turn.step(5, json!({}));
        turn.says(event.clone());
        assert!(turn.broken(), "{event}");
        assert_eq!(turn.answer().label(), "Unknown");
        // The user can still end it.
        let run = turn.chat.agent.target().unwrap();
        assert!(turn.chat.agent.stop_target(run).unwrap() && turn.dir.join("stop").exists());
    }
}

#[test]
fn a_turn_that_writes_without_end_stops_growing_on_screen() {
    let mut turn = Turn::new(Mode::Review);
    let piece = "tide ".repeat(300_000);
    for id in 1..=4 {
        turn.item("completed", id, json!({"type":"message","text":piece}));
    }
    assert!(turn.answer().text.len() <= LIMIT && !turn.broken());
    turn.step(5, json!({}));
    let shown = turn.shown();
    assert_eq!(shown.matches(NO_ROOM).count(), 1);
    assert!(shown.contains("Command make · running"));
}

#[test]
fn texts_that_grow_at_once_stay_in_the_order_they_began() {
    let mut turn = Turn::new(Mode::Review);
    turn.item("started", 1, json!({"type":"message","text":""}));
    turn.step(2, json!({"status":"done"}));
    turn.item("started", 3, json!({"type":"message","text":""}));
    for (id, text) in [(3, "Second."), (1, "First.")] {
        turn.says(json!({"type":"item.delta","id":id,"kind":"message","delta":text}));
    }
    let shown = turn.shown();
    let at = |text: &str| shown.find(text).unwrap();
    assert!(
        at("First.") < at("Command make") && at("Command make") < at("Second."),
        "{shown}"
    );
}

// The conversation is drawn again only when this differs.
fn drawn(turn: &Turn) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut state = DefaultHasher::new();
    crate::workspace::hash_answers(&turn.chat.agent, &mut state);
    state.finish()
}

#[test]
fn everything_new_draws_the_conversation_again() {
    let mut turn = Turn::new(Mode::Review);
    turn.step(1, json!({}));
    turn.step(
        2,
        json!({"kind":"read","actor":{"id":"h","name":"Check"},"status":"done"}),
    );
    let mut before = drawn(&turn);
    let mut differs = |turn: &Turn, what: &str| {
        let now = drawn(turn);
        assert_ne!(now, before, "{what}");
        before = now;
    };
    for event in [
        json!({"type":"agent.ready","can":{"steer":true}}),
        json!({"type":"agent.plan","steps":[{"text":"Look","state":"active"}]}),
        json!({"type":"agent.plan","steps":[{"text":"Look","state":"done"}]}),
        json!({"type":"agent.usage","input":7}),
        json!({"type":"agent.usage","input":8}),
        json!({"type":"agent.limit","name":"Week","used_percent":90}),
        json!({"type":"agent.notice","text":"Slow today."}),
        json!({"type":"agent.waiting","for":[{"title":"make"}]}),
        json!({"type":"agent.waiting","for":[{"title":"mill"}]}),
        json!({"type":"agent.delivery","message":SENT,"state":"arrived"}),
        json!({"type":"agent.delivery","steer":1,"state":"unknown"}),
        json!({"type":"agent.delivery","steer":1,"state":"arrived"}),
        json!({"type":"item.updated","id":1,"item":{"type":"agent_step","kind":"run","title":"Go","target":"make"}}),
        json!({"type":"item.updated","id":1,"item":{"type":"agent_step","kind":"run","title":"Go","target":"make","places":["/x"]}}),
        json!({"type":"item.completed","id":1,"item":{"type":"agent_step","kind":"run","title":"Go","target":"make","status":"done"}}),
    ] {
        turn.says(event.clone());
        differs(&turn, &event.to_string());
    }
    for text in ["Yes", "Now"] {
        turn.says(json!({"type":"item.completed","id":3,"item":{"type":"message","text":text}}));
        differs(&turn, text);
    }
    assert!(turn.answer_mut().toggle_helper(2));
    differs(&turn, "a helper that opens");
    turn.answer_mut().other.as_mut().unwrap().whole_plan = true;
    differs(&turn, "a plan that opens");
}

#[test]
fn a_silent_agent_and_a_slow_start_say_how_long() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(json!({"type":"agent.starting","name":"Harbour"}));
    turn.chat.agent.elapsed_seconds = 9;
    assert!(turn.shown().contains("Starting…") && !turn.shown().contains("9 s"));
    turn.chat.agent.elapsed_seconds = 12;
    assert!(turn.shown().contains("Harbour   Starting… 12 s"));
    turn.says(json!({"type":"agent.ready"}));
    turn.chat.agent.last_update = 100;
    turn.chat.agent.elapsed_seconds = 219;
    assert_eq!(turn.chat.agent.silent(), None);
    turn.chat.agent.elapsed_seconds = 290;
    assert!(
        turn.shown()
            .contains("Quiet for 3 min. A long command can be silent.")
    );
}

#[test]
fn both_kinds_of_turn_come_back_side_by_side() {
    let data = fixture();
    let (own, engine) = left_behind(&data, Some(Mode::Review), None, &whole_turn("bay", "Low."));
    engine.unlock().unwrap();
    let step = json!({"type":"item.started","id":1,"item":{"type":"agent_step","kind":"run","title":"Run","target":"make"}});
    let started = json!({"type":"turn.started","session":"cove","version":1});
    let (other, engine) = left_by_other(&data, Mode::Review, None, &[started, step]);
    let found = left(&data).unwrap();
    assert_eq!(found.len(), 2);
    let mut agents: Vec<_> = [&own, &other]
        .map(|dir| {
            assert!(found.contains(dir));
            let mut agent = Agent::default();
            agent.attach(dir).unwrap();
            agent.catch_up(Instant::now() + Duration::from_secs(5));
            agent
        })
        .into();
    let second = agents.pop().unwrap();
    assert_eq!(second.last().who(), "Harbour");
    assert!(second.running() && second.turn_files().is_none());
    assert_eq!(second.session.as_deref(), Some("cove"));
    let first = &mut agents[0];
    while first.running() {
        first.pump();
    }
    assert_eq!(
        (first.last().who(), first.last().text.as_str()),
        ("Axio", "Low.")
    );
    engine.unlock().unwrap();
}

#[test]
#[cfg(unix)]
fn a_turn_starts_with_only_its_folder_and_has_longer_to_stop() {
    use super::super::tests::{awaiting, stand_in};
    let dir = fixture();
    let script = format!(
        "printf '%s\\n' \"$@\" > \"$AXIO_DIR/arguments\"
printf '%s\\n' '{}'
{}
sleep 4
printf '%s\\n' '{}' '{}'",
        json!({"type":"turn.started","session":"bay","version":1}),
        awaiting("stop"),
        json!({"type":"turn.ended","outcome":"interrupted"}),
        json!({"type":"result","version":1,"session":"bay","turn_outcome":"interrupted","outcome":"interrupted","exit_code":130,"cleanup":"complete"}),
    );
    let cmd = stand_in(&dir, &script);
    let mut agent = Agent {
        session: Some("bay".into()),
        ..Default::default()
    };
    agent
        .start_other(cmd, Mode::Review, harbour(), "go")
        .unwrap();
    let about = agent.flight.as_ref().unwrap().run.dir().join("about");
    let about: Value = serde_json::from_slice(&std::fs::read(about).unwrap()).unwrap();
    assert_eq!(
        (&about["format"], &about["session"]),
        (&json!(2), &json!("bay"))
    );
    let end = Instant::now() + Duration::from_secs(20);
    while agent.running() {
        agent.pump();
        if agent.session.is_some() && agent.last().session.is_some() {
            agent.stop_target(agent.latest_id).unwrap();
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
    // The process had time for its own end, although a turn of Axio's own
    // would have been killed by then.
    let last = agent.last();
    assert_eq!(last.outcome, Some("Stopped"), "{}", last.diagnostic);
    let arguments = std::fs::read_to_string(dir.join("data/arguments")).unwrap();
    assert!(!arguments.contains("--session"), "{arguments}");
}

#[test]
fn a_long_plan_folds_what_is_done_and_names_where_the_agent_is() {
    let plan = |done: usize, all: usize| {
        let mut other = Other::new(&harbour());
        other.plan = (0..all)
            .map(|n| Task {
                text: format!("Part {n}"),
                progress: match n.cmp(&done) {
                    std::cmp::Ordering::Less => Progress::Done,
                    std::cmp::Ordering::Equal => Progress::Active,
                    std::cmp::Ordering::Greater => Progress::Open,
                },
            })
            .collect();
        other
    };
    assert_eq!(plan(7, LONG_PLAN).plan_rows().len(), LONG_PLAN);
    let long = plan(7, 10);
    let rows: Vec<_> = long.plan_rows().into_iter().map(|row| row.text).collect();
    assert_eq!(rows, ["7 done steps", "Part 7", "Part 8", "Part 9"]);
    assert_eq!(long.at(), Some("Part 7"));
    assert_eq!(plan(3, 3).at(), None);
    // One finished step takes a row either way.
    assert_eq!(plan(1, 10).plan_rows()[0].text, "Part 0");
}

// The project's folder as the turn's process names it.
fn folder(turn: &Turn) -> PathBuf {
    let root = turn.answer().root.canonicalize().unwrap();
    axio_files::names::without_prefix(root.to_str().unwrap()).into()
}

// A link to a folder. On Windows a junction, which takes no rights.
fn link(to: &std::path::Path, at: &std::path::Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, at).unwrap();
    #[cfg(windows)]
    {
        let mut make = std::process::Command::new("cmd");
        make.args(["/d", "/c", "mklink", "/J"]).arg(at).arg(to);
        assert!(make.output().unwrap().status.success());
    }
}

// An action the agent wants to take, under the next number.
fn asks(request: u64, more: Value) -> Value {
    let mut event = json!({"type":"desktop.review","request":request,"tool":"agent","kind":"run","title":"Run a command","action":"make tidy","outside":false,"repeat":false,"note":false});
    for (key, value) in more.as_object().unwrap() {
        event[key] = value.clone();
    }
    if !more["part"].is_null() {
        event.as_object_mut().unwrap().remove("action");
    }
    event
}

fn card(turn: &Turn) -> Option<crate::question::Card> {
    let (_, review) = turn.chat.agent.pending_review()?;
    crate::question::Card::new(review, "shore", 60)
}

// Opens the question that waits, as its button does, and says yes.
fn allow(turn: &mut Turn, always: bool) -> bool {
    let (run, review) = turn.chat.agent.pending_review().unwrap();
    let request = review.request;
    let agent = &mut turn.chat.agent;
    agent.show_review(run, request, true);
    if always {
        agent.allow_command(run, request)
    } else {
        agent.decide(run, request, true)
    }
}

fn decline(turn: &mut Turn) -> bool {
    let (run, review) = turn.chat.agent.pending_review().unwrap();
    let request = review.request;
    turn.chat.agent.decide(run, request, false)
}

fn replied(turn: &Turn, request: u64) -> Option<Value> {
    let bytes = std::fs::read(turn.dir.join(format!("answer-{request}"))).ok()?;
    Some(serde_json::from_slice(&bytes).unwrap())
}

#[test]
fn a_question_says_who_asks_for_what_and_where() {
    let mut turn = Turn::new(Mode::Review);
    let root = folder(&turn);
    turn.step(1, json!({"target":"make tidy"}));
    turn.says(asks(
        1,
        json!({"id":1,"action":"cd tide\nmake tidy","folder":root,"why":"It is\nuntidy.","note":true}),
    ));
    assert_eq!(turn.answer().status, "Needs you");
    assert!(turn.answer().tools[0].held);
    let shown = card(&turn).unwrap();
    assert_eq!(shown.title, "Run this command?");
    assert_eq!(
        shown.note,
        "Harbour asks. Runs in shore with your permissions, also outside that folder. Harbour gets its output."
    );
    assert_eq!(shown.rows, ["cd tide", "make tidy"]);
    assert_eq!(shown.numbers, ["1  ", "2  "]);
    assert_eq!(shown.reason.unwrap(), "Its reason: “It is untidy.”");
    assert_eq!(shown.warning, None);
    let (run, review) = turn.chat.agent.pending_review().unwrap();
    assert!(review.takes_note() && !review.repeats() && !review.open);
    // The agent goes on with other things meanwhile.
    turn.step(
        2,
        json!({"kind":"read","target":"notes.md","status":"done"}),
    );
    assert_eq!(turn.answer().status, "Needs you");
    turn.chat.agent.show_review(run, 1, true);
    let shown = turn.shown();
    for part in [
        "Harbour asks.",
        "1  cd tide\n2  make tidy",
        "Its reason: “It is untidy.”",
    ] {
        assert!(shown.contains(part), "{shown}");
    }
    assert!(turn.links().is_empty(), "the agent's text is no link");
    assert!(allow(&mut turn, false));
    assert_eq!(replied(&turn, 1), Some(json!({"request":1,"allow":true})));
    assert!(turn.chat.agent.pending_review().is_none());
}

#[test]
fn each_kind_of_action_has_a_question_that_fits_it() {
    let mut turn = Turn::new(Mode::Review);
    for (n, (more, title, part)) in [
        (
            json!({"kind":"edit","title":"Edit a file","action":"notes.md\n\n- tide\n+ ebb"}),
            "Change this file?",
            "Harbour asks. Harbour writes it",
        ),
        (
            json!({"kind":"edit","title":"Edit files","action":"a.md"}),
            "Make this change?",
            "once",
        ),
        (
            json!({"kind":"web","title":"Read a page","action":"https://tide.example/a"}),
            "Open this page?",
            "Harbour asks.",
        ),
        (
            json!({"kind":"web","title":"Search the web","action":"tide tables"}),
            "Let it do this?",
            "Harbour asks: Search the web.",
        ),
        (
            json!({"title":"Reach tide.example","action":"tide.example"}),
            "Let it do this?",
            "asks: Reach tide.example. Runs with",
        ),
        (
            json!({"kind":"other","title":"Use sail from boats","action":"sail\n{}"}),
            "Let it do this?",
            "asks: Use sail from boats.",
        ),
        (
            json!({"kind":"row","title":"","action":"x"}),
            "Let it do this?",
            "Harbour asks. ",
        ),
        (
            json!({"actor":{"id":"R/1","name":"Check"}}),
            "Run this command?",
            "Helper “Check” asks. Runs with your permissions, also outside this folder.",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let request = n as u64 + 1;
        turn.says(asks(request, more.clone()));
        let shown = card(&turn).unwrap_or_else(|| panic!("{more}"));
        assert_eq!(shown.title, title, "{more}");
        assert!(shown.note.contains(part), "{}", shown.note);
        let run = turn.chat.agent.target().unwrap();
        assert!(turn.chat.agent.decide(run, request, false), "{more}");
        assert_eq!(
            replied(&turn, request),
            Some(json!({"request":request,"allow":false}))
        );
    }
}

#[test]
fn a_line_that_wraps_is_not_taken_for_two_and_too_many_open_the_full_view() {
    let mut turn = Turn::new(Mode::Review);
    let long = format!("make {}", "a".repeat(70));
    turn.says(asks(1, json!({"action":format!("{long}\nls")})));
    let shown = card(&turn).unwrap();
    assert_eq!(shown.rows.len(), shown.numbers.len());
    let numbers: Vec<_> = shown.numbers.iter().map(|n| n.trim()).collect();
    assert_eq!(numbers.first(), Some(&"1"));
    assert_eq!(numbers.last(), Some(&"2"));
    assert_eq!(
        numbers.iter().filter(|n| n.is_empty()).count(),
        numbers.len() - 2
    );
    let wide = shown.rows.iter().zip(&shown.numbers);
    assert!(wide.into_iter().all(|(row, n)| row.len() + n.len() <= 60));

    let run = turn.chat.agent.target().unwrap();
    for (n, (kind, lines, fits)) in [
        ("run", 6, true),
        ("run", 7, false),
        ("edit", 12, true),
        ("edit", 13, false),
    ]
    .into_iter()
    .enumerate()
    {
        let request = n as u64 + 2;
        assert!(turn.chat.agent.decide(run, request - 1, false));
        let action = vec!["ls"; lines].join("\n");
        turn.says(asks(request, json!({"kind":kind,"action":action})));
        assert_eq!(card(&turn).is_some(), fits, "{kind} {lines}");
    }
}

#[test]
fn what_cannot_be_shown_in_full_can_only_be_declined() {
    for (more, says) in [
        (
            json!({"part":"make\n","omitted":214}),
            "214 lines are missing, so you can only decline it.",
        ),
        (
            json!({"part":"make","omitted":1}),
            "Not all of this can be shown",
        ),
        (
            json!({"action":"make\u{202e} ydit"}),
            "Not all of this can be shown",
        ),
        (json!({"action":""}), "Not all of this can be shown"),
        (
            json!({"folder":format!("/srv/{}", "deep/".repeat(300))}),
            "Not all of this can be shown",
        ),
        (
            json!({"folder":"/srv/ti\u{200f}de"}),
            "Not all of this can be shown",
        ),
        (
            json!({"outside":true,"places":["/srv/ti\u{200b}de"]}),
            "Not all of this can be shown",
        ),
        (
            json!({"outside":true,"places":vec!["/srv/tide"; 21]}),
            "Not all of this can be shown",
        ),
        (json!({"outside":true}), "Not all of this can be shown"),
    ] {
        let mut turn = Turn::new(Mode::Review);
        turn.says(asks(1, more.clone()));
        assert!(!turn.broken(), "{more}");
        assert_eq!(card(&turn), None);
        assert!(
            !allow(&mut turn, false) && !allow(&mut turn, true),
            "{more}"
        );
        let shown = turn.shown();
        assert!(shown.contains(says), "{shown}");
        let marks = ['\u{202e}', '\u{200f}', '\u{200b}'];
        assert!(!shown.contains(marks), "{shown}");
        assert_eq!(replied(&turn, 1), None);
        let run = turn.chat.agent.target().unwrap();
        assert!(turn.chat.agent.decide(run, 1, false));
        turn.says(json!({"type":"agent.notice","text":"on"}));
        assert!(!turn.broken());
    }
}

#[test]
fn a_command_is_allowed_again_only_if_everything_is_the_same() {
    let mut turn = Turn::new(Mode::Review);
    let root = folder(&turn);
    std::fs::create_dir(root.join("reef")).unwrap();
    let same = json!({"action":"make tidy","folder":root,"repeat":true});
    turn.says(asks(1, same.clone()));
    assert!(!turn.chat.agent.approve_unasked(|_| false));
    assert!(allow(&mut turn, true));
    let with = |more: Value| {
        let mut all = same.clone();
        for (key, value) in more.as_object().unwrap() {
            all[key] = value.clone();
        }
        all
    };
    let helper = json!({"id":"R/1","name":"Check"});
    let others = [
        with(json!({"action":"make tidy "})),
        with(json!({"folder":root.join("reef")})),
        with(json!({"folder":root.join("reef/..")})),
        with(json!({"actor":helper})),
        with(json!({"kind":"other"})),
    ];
    let run = turn.chat.agent.target().unwrap();
    let mut request = 1;
    for other in others {
        request += 1;
        turn.says(asks(request, other.clone()));
        assert!(!turn.broken(), "{other}");
        assert!(!turn.chat.agent.approve_unasked(|_| false), "{other}");
        assert!(turn.chat.agent.decide(run, request, false));
    }
    turn.step(1, json!({"target":"make tidy"}));
    let again = with(json!({"id":1,"why":"another reason"}));
    turn.says(asks(request + 1, again));
    assert!(turn.chat.agent.approve_unasked(|_| false));
    let yes = json!({"request":request + 1,"allow":true});
    assert_eq!(replied(&turn, request + 1), Some(yes));
    assert!(turn.answer().tools[0].unasked, "the step says so");

    turn.chat.agent.forget_allowed();
    turn.says(asks(request + 2, same.clone()));
    assert!(!turn.chat.agent.approve_unasked(|_| false));
}

#[test]
fn a_folder_that_leads_elsewhere_now_is_not_the_one_that_was_allowed() {
    let mut turn = Turn::new(Mode::Review);
    let root = folder(&turn);
    for name in ["reef", "bay"] {
        std::fs::create_dir(root.join(name)).unwrap();
    }
    let ask = |n| asks(n, json!({"folder":root.join("reef"),"repeat":true}));
    turn.says(ask(1));
    let shown = card(&turn).unwrap();
    let place = root.join("reef").display().to_string();
    assert!(shown.note.contains(&place), "{}", shown.note);
    assert!(allow(&mut turn, true));
    std::fs::remove_dir(root.join("reef")).unwrap();
    link(&root.join("bay"), &root.join("reef"));
    turn.says(ask(2));
    assert!(!turn.chat.agent.approve_unasked(|_| false));
}

#[test]
fn a_place_outside_the_folder_is_named_above_the_buttons() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(asks(1, json!({"outside":true,"places":["/etc/hosts"]})));
    let shown = card(&turn).unwrap();
    let warning = "Names a place outside this folder: /etc/hosts";
    assert_eq!(shown.warning.as_deref(), Some(warning));
    let (run, _) = turn.chat.agent.pending_review().unwrap();
    turn.chat.agent.show_review(run, 1, true);
    assert!(turn.shown().contains(warning));
}

#[test]
fn a_question_that_the_agent_takes_back_goes_and_a_late_answer_did_nothing() {
    let mut turn = Turn::new(Mode::Review);
    turn.step(1, json!({}));
    turn.says(asks(1, json!({"id":1})));
    turn.says(withdrawn(1));
    assert!(turn.chat.agent.pending_review().is_none());
    assert!(!turn.answer().tools[0].held);
    assert!(turn.shown().contains("Harbour no longer asks for this."));

    // It took this one back while the answer was on its way.
    turn.says(asks(2, json!({})));
    assert!(allow(&mut turn, false));
    turn.says(withdrawn(2));
    let late = "Harbour had stopped asking before your answer arrived.";
    assert!(turn.shown().contains(late));
    // An older number means nothing to the question on screen.
    turn.says(asks(3, json!({})));
    turn.says(withdrawn(2));
    assert!(turn.chat.agent.pending_review().is_some() && !turn.broken());
    // An answer that could not be used is asked for again.
    let again = "Axio could not use an answer, so nothing was allowed. It asks again.";
    turn.says(json!({"type":"agent.notice","text":again}));
    turn.says(withdrawn(3));
    turn.says(asks(4, json!({})));
    let shown = turn.shown();
    assert!(shown.contains(again));
    assert_eq!(shown.matches("no longer asks").count(), 1, "{shown}");
    assert!(turn.chat.agent.pending_review().is_some());
}

#[test]
fn the_words_about_an_unusable_answer_are_those_of_the_turns_process() {
    let source = include_str!("../../../../cli/src/agent/asked.rs");
    assert!(source.contains(AGAIN));
}

#[test]
fn a_question_out_of_order_or_out_of_place_ends_the_view_of_a_turn() {
    for events in [
        vec![asks(2, json!({}))],
        vec![asks(1, json!({})), asks(2, json!({}))],
        vec![asks(1, json!({"tool":"shell"}))],
        vec![asks(1, json!({"part":"x"}))],
        vec![asks(1, json!({"part":"x","omitted":0}))],
        vec![json!({"type":"desktop.review","request":1,"tool":"agent"})],
        vec![json!({"type":"request.withdrawn"})],
    ] {
        let mut turn = Turn::new(Mode::Review);
        for event in &events {
            turn.says(event.clone());
        }
        assert!(turn.broken(), "{events:?}");
        assert!(turn.chat.agent.pending_review().is_none());
    }
    // Nobody can be asked in a turn that only reads.
    let mut turn = Turn::new(Mode::ReadOnly);
    turn.says(asks(1, json!({})));
    assert!(turn.broken());
}

#[test]
fn a_no_from_the_user_is_why_a_turn_did_less() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(json!({"type":"agent.delivery","message":SENT,"state":"arrived"}));
    turn.step(1, json!({}));
    turn.says(asks(1, json!({"id":1})));
    let run = turn.chat.agent.target().unwrap();
    assert!(turn.chat.agent.decide(run, 1, false));
    turn.step(1, json!({"status":"declined"}));
    turn.end("completed", json!({}));
    assert_eq!(turn.answer().status, "Tool refused");
    assert_eq!(turn.answer().cause, USER_DECLINED);
}

#[test]
fn an_allowed_action_without_a_result_may_have_run() {
    // One that belongs to no step is settled by the end of the turn.
    let mut turn = Turn::new(Mode::Review);
    turn.says(asks(1, json!({})));
    assert!(allow(&mut turn, false));
    turn.end("completed", json!({}));
    assert_eq!(
        (turn.answer().status, &*turn.answer().notice),
        ("Complete", "")
    );

    let mut turn = Turn::new(Mode::Review);
    turn.says(asks(1, json!({})));
    assert!(allow(&mut turn, false));
    turn.gone();
    assert_eq!(turn.answer().notice, UNSETTLED);

    // A question that nobody answered ran nothing.
    let mut turn = Turn::new(Mode::Review);
    turn.says(asks(1, json!({})));
    turn.gone();
    assert_eq!(turn.answer().notice, "");
}

#[test]
fn a_change_waits_for_every_file_with_unsaved_edits_that_it_names() {
    use crate::project::{Buffer, Project};
    let data = fixture();
    std::fs::create_dir_all(data.join("src")).unwrap();
    for name in ["src/tide.rs", "notes.md"] {
        std::fs::write(data.join(name), "low\n").unwrap();
    }
    let mut project = Project::open(&data).unwrap();
    let mut edit = |name: &str| {
        project.select(name).unwrap();
        let buffer: &mut Buffer = project.buffers.get_mut(name).unwrap();
        buffer.text = "high\n".into();
    };
    edit("src/tide.rs");
    let mut turn = Turn::new(Mode::Review);
    let mut request = 0;
    let mut meets = |more: Value| {
        request += 1;
        turn.says(asks(request, more));
        let (run, review) = turn.chat.agent.pending_review().unwrap();
        let meets = crate::work::meets_edits(&project.root, &project.buffers, review);
        assert!(turn.chat.agent.decide(run, request, false));
        meets
    };
    let absolute = project.root.join("src/tide.rs").display().to_string();
    assert!(meets(
        json!({"kind":"edit","action":"src/tide.rs\n\n+ ebb"})
    ));
    assert!(meets(
        json!({"kind":"edit","action":format!("{absolute}\n\n+ ebb")})
    ));
    assert!(meets(
        json!({"kind":"edit","action":"notes.md\n+ a\nSRC\\Tide.rs\n+ b"})
    ));
    assert!(meets(
        json!({"kind":"other","action":"write\n{\"path\":\"src/tide.rs\"}"})
    ));
    assert!(meets(json!({"kind":"edit","part":"notes.md","omitted":3})));
    assert!(!meets(json!({"kind":"edit","action":"notes.md\n\n+ ebb"})));
    // Commands always could, and the user knows.
    assert!(!meets(json!({"action":"rm src/tide.rs"})));
}

#[test]
fn a_command_of_codex_says_that_it_may_leave_the_sandbox() {
    const SAID: &str = "Codex may run this outside its sandbox.";
    for (kind, wish, says) in [
        ("codex", "run", true),
        ("codex", "edit", false),
        ("claude", "run", false),
        ("acp", "run", false),
    ] {
        let mut turn = Turn::new(Mode::Review);
        turn.answer_mut().other.as_mut().unwrap().kind = kind.into();
        turn.says(asks(1, json!({"kind":wish})));
        let card = card(&turn).unwrap();
        assert_eq!(card.adds.as_deref(), says.then_some(SAID), "{kind} {wish}");
        let (run, _) = turn.chat.agent.pending_review().unwrap();
        turn.chat.agent.show_review(run, 1, true);
        assert_eq!(turn.shown().contains(SAID), says, "{kind} {wish}");
    }
}

#[test]
fn an_end_that_nobody_asked_for_gives_its_reason_and_is_no_failure() {
    let said = "Nobody followed this turn, so it ended. Changes made so far stay.";
    for (cleanup, label) in [("complete", "Stopped"), ("unknown", "Unknown")] {
        let mut turn = Turn::new(Mode::Alone);
        turn.says(json!({"type":"agent.delivery","message":SENT,"state":"arrived"}));
        turn.step(1, json!({"status":"done"}));
        turn.end(
            "interrupted",
            json!({"cause":"unattended","error":said,"cleanup":cleanup}),
        );
        assert_eq!(turn.answer().label(), label);
        assert_eq!(turn.answer().cause, said);
        assert!(!turn.answer().finished());
        let shown = turn.shown();
        assert!(shown.contains(said) && !shown.contains("ailed"), "{shown}");
    }
}

// Questions the agent has, under the next number.
fn wants(request: u64, questions: Value) -> Value {
    json!({"type":"desktop.question","request":request,"questions":questions})
}

fn tables() -> Value {
    json!([
        {"text":"Which table should stay?","options":[{"label":"The long one","detail":"It has every harbour"},{"label":"The short one"}],"many":false,"free":true},
        {"text":"Which checks?","options":[{"label":"Tides"},{"label":"Boats"}],"many":true,"free":false}
    ])
}

#[test]
fn questions_wait_for_the_user_in_every_kind_of_turn_and_go_out_together() {
    for mode in [Mode::ReadOnly, Mode::Review, Mode::Alone] {
        let mut turn = Turn::new(mode);
        turn.says(wants(1, tables()));
        assert!(!turn.broken());
        assert_eq!(turn.answer().status, "Needs you");
        assert_eq!(
            crate::state::turn(&turn.chat),
            Some(crate::state::State::NeedsYou)
        );
        assert!(turn.chat.waiting().review.is_some());
        assert_eq!(turn.chat.agent.stance(), "waiting for your answer");
        // Nothing answers them for the user, whatever the turn may do.
        assert!(!turn.chat.agent.approve_unasked(|_| false));
        turn.step(1, json!({"kind":"read","status":"done"}));
        assert!(!turn.dir.join("answer-1").exists(), "something answered");
        let (run, asked) = turn.chat.agent.questions().unwrap();
        assert_eq!((asked.who.as_str(), asked.all.len()), ("Harbour", 2));
        assert_eq!(turn.answer().status, "Needs you");

        let agent = &mut turn.chat.agent;
        assert!(agent.reply(run, 1, true).is_err(), "sent without an answer");
        let asked = agent.questions_mut(run, 1).unwrap();
        assert!(asked.go(true).is_err() && asked.at == 0);
        asked.choose(1);
        asked.all[0].write(" the blue one\n".into());
        asked.go(true).unwrap();
        assert!(asked.last());
        asked.choose(0);
        asked.choose(1);
        // Another number or turn is another question.
        assert!(agent.questions_mut(run, 2).is_none() && agent.questions_mut(run + 1, 1).is_none());
        assert_eq!(replied(&turn, 1), None);
        turn.chat.agent.reply(run, 1, true).unwrap();
        assert_eq!(
            replied(&turn, 1).unwrap(),
            json!({"request":1,"answers":[{"options":[1],"text":"the blue one"},{"options":[0,1]}]})
        );
        assert!(turn.chat.agent.asks().is_none());
        assert!(turn.chat.agent.reply(run, 1, true).is_err());
        turn.end("completed", json!({}));
        assert_eq!(turn.answer().status, "Complete");
        assert_eq!(turn.answer().notice, "", "an answer is no action");
    }
}

#[test]
fn not_answering_is_an_answer_of_its_own_and_blocks_nothing() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(wants(1, tables()));
    let (run, _) = turn.chat.agent.questions().unwrap();
    turn.chat.agent.reply(run, 1, false).unwrap();
    assert_eq!(
        replied(&turn, 1).unwrap(),
        json!({"request":1,"allow":false})
    );
    // Actions and questions share their numbers, and only one waits.
    turn.says(asks(2, json!({})));
    assert!(turn.chat.agent.pending_review().is_some());
    assert!(turn.chat.agent.decide(run, 2, true) || allow(&mut turn, false));
    turn.end("completed", json!({}));
    assert_eq!(turn.answer().status, "Complete");
}

#[cfg(unix)]
#[test]
fn what_the_user_wrote_stays_if_it_cannot_be_sent() {
    use std::os::unix::fs::PermissionsExt;
    let mut turn = Turn::new(Mode::Review);
    turn.says(wants(1, tables()));
    let agent = &mut turn.chat.agent;
    let (run, _) = agent.questions().unwrap();
    let asked = agent.questions_mut(run, 1).unwrap();
    asked.all[0].write("the blue one".into());
    asked.go(true).unwrap();
    asked.choose(0);
    let set = |mode| {
        std::fs::set_permissions(&turn.dir, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    set(0o500);
    for send in [true, false] {
        let said = agent.reply(run, 1, send).unwrap_err();
        assert!(said.contains("neither your answer nor a stop"), "{said}");
        assert!(agent.questions().is_some() && agent.last().status == "Needs you");
    }
    set(0o700);
    agent.reply(run, 1, true).unwrap();
    let sent = &replied(&turn, 1).unwrap()["answers"];
    assert_eq!(sent[0]["text"], "the blue one");

    // The same try fails, and then another window answers.
    for tries in [false, true] {
        let mut turn = Turn::new(Mode::Review);
        turn.says(wants(1, tables()));
        let agent = &mut turn.chat.agent;
        let (run, _) = agent.questions().unwrap();
        let set = |mode| {
            std::fs::set_permissions(&turn.dir, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        set(0o500);
        agent.reply(run, 1, false).unwrap_err();
        assert!(agent.unheard().is_some());
        set(0o700);
        let no = "{\"request\":1,\"allow\":false}\n";
        std::fs::write(turn.dir.join("answer-1"), no).unwrap();
        if tries {
            agent.reply(run, 1, false).unwrap_err();
        } else {
            agent.pump();
        }
        assert!(agent.questions().is_none());
        assert_eq!(agent.unheard(), None, "tries: {tries}");
    }
}

#[test]
fn a_question_goes_with_its_number_its_answer_or_its_turn() {
    let mut turn = Turn::new(Mode::Review);
    let mut asked = wants(1, tables());
    asked["actor"] = json!({"id":"R/1","name":"Check"});
    turn.says(asked);
    assert_eq!(turn.chat.agent.questions().unwrap().1.who, "Helper “Check”");
    turn.says(json!({"type":"request.withdrawn","request":1}));
    assert!(turn.chat.agent.questions().is_none());
    assert!(
        turn.shown()
            .contains("Helper “Check” no longer asks for this.")
    );

    // Another window answered first.
    turn.says(wants(2, tables()));
    std::fs::write(
        turn.dir.join("answer-2"),
        "{\"request\":2,\"allow\":false}\n",
    )
    .unwrap();
    turn.chat.agent.pump();
    assert!(turn.chat.agent.questions().is_none());

    turn.says(wants(3, tables()));
    let (run, _) = turn.chat.agent.questions().unwrap();
    assert!(turn.chat.agent.stop_target(run).unwrap());
    assert!(turn.chat.agent.asks().is_none());

    let mut turn = Turn::new(Mode::Review);
    turn.says(wants(1, tables()));
    turn.end("interrupted", json!({}));
    assert!(turn.chat.agent.asks().is_none());
}

#[test]
fn a_question_that_cannot_be_right_is_not_shown() {
    for events in [
        vec![wants(2, tables())],
        vec![wants(1, json!([]))],
        vec![wants(1, tables()), wants(2, tables())],
        vec![wants(1, tables()), asks(2, json!({}))],
        vec![asks(1, json!({})), wants(2, tables())],
    ] {
        let mut turn = Turn::new(Mode::Review);
        for event in &events {
            turn.says(event.clone());
        }
        assert!(turn.broken(), "{events:?}");
        assert!(turn.chat.agent.asks().is_none());
    }
}

#[test]
fn a_saved_chat_of_another_agent_loses_nothing_above_its_turn() {
    use crate::saved::{Cursor, Part, Transcript};
    let saved = || {
        vec![
            Part::Question("check the tide".into()),
            Part::Reply("No.".into()),
            Part::Question("check the tide".into()),
            Part::Reply("Low.".into()),
        ]
    };
    let mut turn = Turn::new(Mode::Review);
    turn.says(json!({"type":"agent.delivery","message":SENT,"state":"arrived"}));
    turn.item("completed", 1, json!({"type":"message","text":"Low."}));
    // Also if a turn of Axio's own is the last one.
    for own in [false, true] {
        if own {
            let turns = &mut turn.chat.agent.history;
            turns.push(crate::agent::tests::recorded("check the tide"));
        }
        let last = Cursor {
            page: 1,
            pages: 1,
            snapshot: "s".into(),
        };
        turn.chat.put_page(Transcript::unnamed(saved(), last));
        assert_eq!(turn.chat.transcript.as_ref().unwrap()[..], saved()[..]);
    }
    turn.chat.agent.history.pop();
    assert_eq!(turn.chat.answers(), "Harbour");
}

#[test]
fn a_no_from_before_a_stop_is_still_known_when_the_turn_is_picked_up_again() {
    for again in [false, true] {
        let mut turn = Turn::new(Mode::Review);
        turn.says(json!({"type":"agent.delivery","message":SENT,"state":"arrived"}));
        turn.step(1, json!({}));
        turn.says(asks(1, json!({"id":1})));
        assert!(decline(&mut turn));
        turn.says(json!({"type":"item.started","id":2,"item":{"type":"assistant_message"}}));
        std::fs::write(turn.dir.join("stop"), "").unwrap();
        if again {
            // The same folder, read from its first line.
            let mut chat = Chat::default();
            chat.agent.attach(&turn.dir).unwrap();
            turn.chat = chat;
            turn.read();
        }
        // The agent was done before the stop reached it.
        turn.end("completed", json!({}));
        let answer = turn.answer();
        assert_eq!(answer.cause, USER_DECLINED, "picked up again: {again}");
    }
}

#[test]
fn a_second_request_never_looks_like_a_first_one() {
    const SAID: &str = "This may already have run in part.";
    let again = |more: Value| {
        let mut event = asks(1, json!({"id":1,"tried":true}));
        for (key, value) in more.as_object().unwrap() {
            event[key] = value.clone();
        }
        event
    };
    for kind in ["run", "edit", "web", "other"] {
        let mut turn = Turn::new(Mode::Review);
        turn.says(again(json!({"kind":kind})));
        assert_eq!(card(&turn).unwrap().adds.unwrap(), SAID, "{kind}");
        let run = turn.chat.agent.target().unwrap();
        turn.chat.agent.show_review(run, 1, true);
        assert!(turn.shown().contains(SAID), "{kind}");
    }
    let mut turn = Turn::new(Mode::Review);
    turn.answer_mut().other.as_mut().unwrap().kind = "codex".into();
    turn.says(again(json!({})));
    let adds = card(&turn).unwrap().adds.unwrap();
    assert_eq!(
        adds,
        "This may already have run in part. Codex may run this outside its sandbox."
    );

    // A yes for this chat was for a first try, so the user is asked again.
    let mut turn = Turn::new(Mode::Review);
    let root = folder(&turn);
    turn.says(asks(1, json!({"folder":root,"repeat":true})));
    assert!(allow(&mut turn, true));
    let second = |tried: bool, request: u64| {
        asks(request, json!({"folder":root,"repeat":true,"tried":tried}))
    };
    turn.says(second(false, 2));
    assert!(turn.chat.agent.approve_unasked(|_| false));
    turn.says(second(true, 3));
    assert!(!turn.chat.agent.approve_unasked(|_| false));
    assert!(!turn.chat.agent.pending_review().unwrap().1.repeats());
}

#[test]
fn a_no_to_a_second_request_does_not_say_that_nothing_ran() {
    // The turn goes on after the no.
    let mut turn = Turn::new(Mode::Review);
    turn.says(json!({"type":"agent.delivery","message":SENT,"state":"arrived"}));
    turn.step(1, json!({}));
    turn.says(asks(1, json!({"id":1,"tried":true})));
    let run = turn.chat.agent.target().unwrap();
    assert!(turn.chat.agent.decide(run, 1, false));
    turn.step(1, json!({"status":"interrupted"}));
    turn.end("completed", json!({}));
    let answer = turn.answer();
    assert_eq!((answer.label(), answer.finished()), ("Declined", false));
    assert_eq!(answer.cause, DECLINED_LATE);

    // Its process goes away, with a no, without an answer and without a step.
    for (step, says_no) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut turn = Turn::new(Mode::Review);
        turn.says(json!({"type":"agent.delivery","message":SENT,"state":"arrived"}));
        let mut more = json!({"tried":true});
        if step {
            turn.step(1, json!({}));
            more["id"] = json!(1);
        }
        turn.says(asks(1, more));
        if says_no {
            let run = turn.chat.agent.target().unwrap();
            assert!(turn.chat.agent.decide(run, 1, false));
        }
        turn.gone();
        assert_eq!(turn.answer().notice, UNSETTLED, "{step} {says_no}");
        assert!(
            turn.answer()
                .tools
                .iter()
                .all(|step| step.result == "Outcome unknown")
        );
    }
}

#[test]
fn an_answer_to_a_question_stays_in_the_conversation() {
    let mut turn = Turn::new(Mode::Review);
    turn.step(1, json!({"target":"first","status":"done"}));
    turn.says(wants(1, tables()));
    let (run, _) = turn.chat.agent.questions().unwrap();
    let asked = turn.chat.agent.questions_mut(run, 1).unwrap();
    asked.choose(1);
    asked.all[0].write("the blue\none".into());
    asked.go(true).unwrap();
    asked.choose(0);
    asked.choose(1);
    turn.chat.agent.reply(run, 1, true).unwrap();
    turn.step(2, json!({"target":"second","status":"done"}));
    turn.says(wants(2, tables()));
    turn.chat.agent.reply(run, 2, false).unwrap();
    let said = "Which table should stay?\nThe short one, the blue\none\n\nWhich checks?\nTides, Boats\nYour answer to Harbour";
    let none =
        "Which table should stay?\nNo answer\n\nWhich checks?\nNo answer\nYour answer to Harbour";
    let whole = |shown: String| {
        let at = |text: &str| {
            shown
                .find(text)
                .unwrap_or_else(|| panic!("{text} in {shown}"))
        };
        assert!(at("first") < at(said) && at(said) < at("second") && at("second") < at(none));
        assert_eq!(shown.matches("Your answer").count(), 2);
    };
    whole(turn.shown());
    // The next launch finds it in the folder, and the saved chat has none.
    let mut chat = Chat::default();
    chat.agent.attach(&turn.dir).unwrap();
    chat.agent.catch_up(Instant::now() + Duration::from_secs(5));
    let blocks = crate::transcript::blocks(&chat, false);
    let texts: Vec<_> = blocks.iter().map(|block| block.text()).collect();
    whole(texts.join("\n"));
    chat.agent.leave();

    turn.says(json!({"type":"agent.delivery","message":SENT,"state":"arrived"}));
    use crate::saved::{Cursor, Part, Transcript};
    let saved = || {
        vec![
            Part::Question("check the tide".into()),
            Part::Reply("- `run` `first` · done\n\n- `run` `second` · done".into()),
        ]
    };
    let last = Cursor {
        page: 1,
        pages: 1,
        snapshot: "s".into(),
    };
    turn.chat.put_page(Transcript::unnamed(saved(), last));
    assert_eq!(turn.chat.transcript, Some(saved()));
}

#[test]
fn going_back_cancels_a_press_on_send() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(wants(1, tables()));
    let agent = &mut turn.chat.agent;
    let (run, _) = agent.questions().unwrap();
    let asked = agent.questions_mut(run, 1).unwrap();
    asked.choose(0);
    asked.go(true).unwrap();
    asked.choose(1);
    asked.go(false).unwrap();
    assert!(agent.reply(run, 1, true).is_err());
    assert!(agent.questions().is_some());
    assert_eq!(replied(&turn, 1), None);
}

#[test]
fn a_question_with_a_repeated_answer_field_stays_open() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(wants(1, tables()));
    let path = turn.dir.join("answer-1");
    let repeated = r#"{"request":1,"answers":[{"options":[0],"options":[1]},{"options":[0]}]}"#;
    let answer = json!({"request":1,"answers":[{"options":[1]},{"options":[0]}]});
    let long = format!("{answer}\n");
    let limit = axio_protocol::answer::AGENT_LIMIT;
    let padded = format!("{}{}x", " ".repeat(limit - long.len()), long);
    for bad in [format!("{repeated}\n"), padded, answer.to_string()] {
        std::fs::write(&path, bad).unwrap();
        turn.chat.agent.pump();
        assert!(turn.chat.agent.questions().is_some());
        assert!(!turn.shown().contains("Your answer"));
    }
}

#[test]
fn a_stop_can_overtake_a_reply_from_another_window() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(wants(1, tables()));
    std::fs::write(
        turn.dir.join("answer-1"),
        "{\"request\":1,\"allow\":false}\n",
    )
    .unwrap();
    std::fs::write(turn.dir.join("stop"), "").unwrap();
    turn.chat.agent.pump();
    assert!(turn.chat.agent.questions().is_none());
    assert!(
        turn.shown()
            .contains("Axio can’t tell whether this arrived.")
    );
    turn.says(withdrawn(1));
    assert!(turn.shown().contains("Didn’t arrive."));
}

#[test]
fn a_later_stop_does_not_cast_doubt_on_answers_the_agent_used() {
    for next in [false, true] {
        let mut turn = Turn::new(Mode::Review);
        turn.says(wants(1, tables()));
        let run = turn.chat.agent.target().unwrap();
        turn.chat.agent.reply(run, 1, false).unwrap();
        turn.step(1, json!({"status":"done"}));
        if next {
            turn.says(wants(2, tables()));
        } else {
            turn.says(json!({"type":"turn.ended","outcome":"interrupted","stop":null}));
        }
        std::fs::write(turn.dir.join("stop"), "").unwrap();
        let mut chat = Chat::default();
        chat.agent.attach(&turn.dir).unwrap();
        chat.agent.catch_up(Instant::now() + Duration::from_secs(5));
        let answer = chat.agent.history.last().unwrap();
        let words = &answer.other.as_ref().unwrap().words;
        assert_eq!(words[0].state, Delivery::Arrived);
        chat.agent.leave();
    }
}

#[test]
fn a_parallel_step_does_not_prove_an_answer_arrived() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(wants(1, tables()));
    let run = turn.chat.agent.target().unwrap();
    turn.chat.agent.reply(run, 1, false).unwrap();
    turn.step(1, json!({"status":"done"}));
    turn.gone();
    assert!(
        turn.shown()
            .contains("Axio can’t tell whether this arrived.")
    );
}

#[test]
fn a_question_with_only_hidden_text_can_be_declined() {
    let mut turn = Turn::new(Mode::Review);
    let mut questions = tables();
    questions[0]["text"] = json!(" \u{202e} ");
    turn.says(wants(1, questions));
    let (run, asked) = turn.chat.agent.questions().unwrap();
    assert!(!asked.now().text.is_empty() && !asked.now().text.contains('\u{202e}'));
    turn.chat.agent.reply(run, 1, false).unwrap();
    assert_eq!(replied(&turn, 1), Some(json!({"request":1,"allow":false})));
}

#[test]
fn a_question_between_actions_cannot_undo_a_refusal() {
    let mut turn = Turn::new(Mode::Alone);
    turn.chat.agent.flight.as_mut().unwrap().kept = Some(0);
    let action = |n| asks(n, json!({"action":"make low"}));
    turn.says(action(1));
    assert!(decline(&mut turn));
    turn.says(action(2));
    assert!(allow(&mut turn, false));
    turn.says(withdrawn(2));
    turn.says(wants(3, tables()));
    assert!(!turn.chat.agent.approve_unasked(|_| false));
    let run = turn.chat.agent.target().unwrap();
    turn.chat.agent.reply(run, 3, false).unwrap();
    turn.says(action(4));
    assert!(!turn.chat.agent.approve_unasked(|_| false));
    assert_eq!(replied(&turn, 4), None);
}

#[test]
fn a_choice_in_another_order_is_the_same_answer() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(wants(1, tables()));
    let answer = json!({"request":1,"answers":[{"options":[1]},{"options":[1,0]}]});
    std::fs::write(turn.dir.join("answer-1"), format!("{answer}\n")).unwrap();
    turn.chat.agent.pump();
    assert!(turn.chat.agent.questions().is_none());
    assert!(turn.shown().contains("Tides, Boats"));
    turn.says(asks(2, json!({})));
    assert!(!turn.broken() && turn.chat.agent.pending_review().is_some());
}

#[test]
fn a_reply_that_the_turns_process_refuses_is_no_answer() {
    let mut turn = Turn::new(Mode::Review);
    let good = |n: u64| json!({"request":n,"answers":[{"options":[1]},{"options":[0,1]}]});
    let with = |at: usize, answer: Value| {
        move |n| {
            let mut reply = good(n);
            reply["answers"][at] = answer.clone();
            reply
        }
    };
    let bad: [Box<dyn Fn(u64) -> Value>; 12] = [
        Box::new(|n| json!({"request":n})),
        Box::new(|n| json!({"request":n,"allow":true})),
        Box::new(|n| json!({"request":n,"allow":false,"note":"no"})),
        Box::new(|n| json!({"request":n,"answers":[]})),
        Box::new(|n| json!({"request":n,"answers":[{"options":[1]}]})),
        Box::new(move |n| good(n + 1)),
        Box::new(with(0, json!({"options":[0,1]}))),
        Box::new(with(0, json!({"options":[9]}))),
        Box::new(with(0, json!({"options":[]}))),
        Box::new(with(0, json!({"options":[1],"more":1}))),
        Box::new(with(1, json!({"options":[0,0]}))),
        Box::new(with(1, json!({"options":[0],"text":"in words"}))),
    ];
    let mut request = 0;
    for reply in &bad {
        request += 1;
        turn.says(wants(request, tables()));
        let reply = reply(request);
        let file = turn.dir.join(format!("answer-{request}"));
        std::fs::write(file, format!("{reply}\n")).unwrap();
        turn.chat.agent.pump();
        assert!(turn.chat.agent.questions().is_some(), "{reply}");
        assert!(!turn.shown().contains("Your answer"), "{reply}");
        turn.says(json!({"type":"request.withdrawn","request":request}));
    }
    request += 1;
    turn.says(wants(request, tables()));
    let file = turn.dir.join(format!("answer-{request}"));
    std::fs::write(file, format!("{}\n", good(request))).unwrap();
    turn.chat.agent.pump();
    assert!(turn.chat.agent.questions().is_none());
    assert!(turn.shown().contains("Your answer to Harbour"));
}

#[test]
fn an_answer_that_came_too_late_says_so_also_after_a_stop() {
    let late = "Your answer to Harbour. Didn’t arrive.";
    for stops in [false, true] {
        let mut turn = Turn::new(Mode::Review);
        turn.says(wants(1, tables()));
        let (run, _) = turn.chat.agent.questions().unwrap();
        turn.chat.agent.reply(run, 1, false).unwrap();
        assert!(!turn.shown().contains(late));
        if stops {
            assert!(turn.chat.agent.stop_target(run).unwrap());
        }
        turn.says(json!({"type":"request.withdrawn","request":1}));
        let shown = turn.shown();
        assert!(shown.contains(late), "{shown}");
        assert!(!shown.contains("had stopped asking"), "{shown}");
        // The next launch reads both from the folder.
        let mut chat = Chat::default();
        chat.agent.attach(&turn.dir).unwrap();
        chat.agent.catch_up(Instant::now() + Duration::from_secs(5));
        let blocks = crate::transcript::blocks(&chat, false);
        assert!(blocks.iter().any(|block| block.text() == late));
        chat.agent.leave();
    }

    // The turn's process ends before it says what came of the answer.
    let mut turn = Turn::new(Mode::Review);
    turn.says(wants(1, tables()));
    let (run, _) = turn.chat.agent.questions().unwrap();
    turn.chat.agent.reply(run, 1, false).unwrap();
    turn.gone();
    let shown = turn.shown();
    assert!(
        shown.contains("Your answer to Harbour. Axio can’t tell whether this arrived."),
        "{shown}"
    );
}

// A link to itself can be read by nobody, whatever they may do.
#[cfg(unix)]
#[test]
fn an_answer_is_in_doubt_when_nobody_can_tell_about_a_stop() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(wants(1, tables()));
    let (run, _) = turn.chat.agent.questions().unwrap();
    turn.chat.agent.reply(run, 1, false).unwrap();
    turn.step(1, json!({}));
    std::os::unix::fs::symlink("stop", turn.dir.join("stop")).unwrap();
    turn.gone();
    let shown = turn.shown();
    assert!(
        shown.contains("Your answer to Harbour. Axio can’t tell whether this arrived."),
        "{shown}"
    );
}

#[test]
fn a_turn_that_has_to_stop_takes_no_reply() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(wants(1, tables()));
    std::fs::write(turn.dir.join("stop"), "").unwrap();
    let (run, _) = turn.chat.agent.questions().unwrap();
    assert_eq!(
        turn.chat.agent.reply(run, 1, false),
        Err("This turn has to stop. Nothing was sent.")
    );
    assert_eq!(replied(&turn, 1), None);
    assert!(turn.chat.agent.asks().is_none());
}

#[test]
fn the_second_question_says_all_of_it_once_more() {
    let mut turn = Turn::new(Mode::Review);
    turn.answer_mut().other.as_mut().unwrap().kind = "codex".into();
    turn.says(asks(
        1,
        json!({"action":"make low\nmake high","tried":true,"why":"To see the tide.","outside":true,"places":["/srv/tide"]}),
    ));
    let (_, review) = turn.chat.agent.pending_review().unwrap();
    let again = |review: &Review| {
        crate::work::foreign_again(review.other.as_ref().unwrap(), review, "/work/shore")
    };
    let shown = [
        "Harbour asks. Runs with your permissions, also outside this folder. Harbour doesn’t say in which folder it starts. Harbour gets its output.",
        "Names a place outside this folder: /srv/tide",
        "Its reason: “To see the tide.”",
        "This may already have run in part. Codex may run this outside its sandbox.",
        "make low\nmake high",
    ];
    assert_eq!(
        again(review),
        ("Run this command once?", shown.join("\n\n"), "Run once")
    );
    let mut turn = Turn::new(Mode::Review);
    let root = turn.answer().root.clone();
    turn.says(asks(1, json!({"folder":root})));
    let (_, detail, _) = again(turn.chat.agent.pending_review().unwrap().1);
    assert_eq!(
        detail,
        "Harbour asks. Runs in this folder with your permissions, also outside that folder. Harbour gets its output.\n\n/work/shore\n\nmake tidy"
    );
    let mut turn = Turn::new(Mode::Review);
    turn.says(asks(1, json!({"kind":"web","title":"Open a page"})));
    let (title, _, yes) = again(turn.chat.agent.pending_review().unwrap().1);
    assert_eq!((title, yes), ("Allow this once?", "Allow once"));
}

#[test]
fn a_retry_as_the_turns_process_writes_it_may_have_run() {
    let retry = include_str!("../../../../cli/tests/fixtures/agent-retry.json");
    for tried in [true, false] {
        let mut turn = Turn::new(Mode::Review);
        turn.step(1, json!({}));
        let mut asked: Value = serde_json::from_str(retry).unwrap();
        if !tried {
            asked.as_object_mut().unwrap().remove("tried");
        }
        turn.says(asked);
        let (_, review) = turn.chat.agent.pending_review().unwrap();
        assert_eq!(review.tried(), tried);
        assert!(decline(&mut turn));
        turn.step(1, json!({"status":"declined"}));
        turn.end("completed", json!({}));
        assert_eq!(turn.answer().cause.contains("may already have run"), tried);
    }
}

#[test]
fn a_step_that_waits_for_the_answer_is_not_told_as_running() {
    for helper in [Value::Null, json!({"id":"h","name":"Check"})] {
        let mut turn = Turn::new(Mode::Review);
        turn.step(1, json!({"actor":helper}));
        assert!(turn.shown().contains("· running"));
        turn.says(asks(1, json!({"id":1})));
        if !helper.is_null() {
            let shown = turn.shown();
            assert!(
                shown.contains("1 step · waiting for your answer"),
                "{shown}"
            );
            assert!(turn.answer_mut().toggle_helper(1));
        }
        let shown = turn.shown();
        assert!(shown.contains("make · waiting for your answer"), "{shown}");
        assert!(!shown.contains("· running"), "{shown}");
        assert!(decline(&mut turn));
        let shown = turn.shown();
        assert!(
            !shown.contains("waiting for") && !shown.contains("· running"),
            "{shown}"
        );
    }
}

#[test]
fn an_action_that_the_stop_kept_from_running_is_told_as_skipped() {
    for step in [json!({"id":1}), json!({})] {
        let mut turn = Turn::new(Mode::Review);
        turn.step(1, json!({}));
        turn.says(asks(1, step.clone()));
        assert!(allow(&mut turn, false));
        let run = turn.chat.agent.target().unwrap();
        assert!(turn.chat.agent.stop_target(run).unwrap());
        // The turn's process found the stop first and passed no yes on.
        turn.says(json!({"type":"request.withdrawn","request":1}));
        turn.step(1, json!({"status":"not_run"}));
        turn.end("interrupted", json!({}));
        let answer = turn.answer();
        assert_eq!(
            (answer.status, answer.tools[0].result),
            ("Stopped", "Skipped")
        );
        assert_eq!(answer.notice, "", "{step}");
        assert_eq!(turn.chat.agent.writes(), 0);
    }
}

#[test]
fn marks_that_show_nothing_never_reach_the_words_about_a_question() {
    let mut turn = Turn::new(Mode::Review);
    let mark = |text: &str| text.replace('-', "\u{200f}\u{200b}\u{61c}\u{2060}");
    turn.step(1, json!({"title":mark("Ti-de")}));
    turn.says(asks(
        1,
        json!({"title":mark("Lo-ok"),"kind":"other","why":mark("a- re-ason"),"actor":{"id":"h","name":mark("Che-ck")}}),
    ));
    let card = card(&turn).unwrap();
    assert!(card.note.starts_with("Helper “Check” asks: Look."));
    assert_eq!(card.reason.as_deref(), Some("Its reason: “a reason”"));
    assert_eq!(turn.answer().tools[0].title, "Tide");
}

#[test]
fn every_place_outside_the_folder_is_named_beside_a_yes() {
    let mut turn = Turn::new(Mode::Review);
    let places: Vec<_> = (0..20).map(|n| format!("/srv/tide/{n:02}")).collect();
    let folder = format!("/srv/{}", ["deep"; 60].join("/"));
    turn.says(asks(
        1,
        json!({"folder":folder,"outside":true,"places":places}),
    ));
    let run = turn.chat.agent.target().unwrap();
    turn.chat.agent.show_review(run, 1, true);
    let shown = turn.shown();
    assert!(shown.contains(&places.join(", ")) && shown.contains(&folder));
    assert!(allow(&mut turn, false));
}

#[test]
fn an_answer_that_is_none_leaves_the_question_open() {
    let mut turn = Turn::new(Mode::Review);
    turn.step(1, json!({}));
    turn.says(asks(1, json!({"id":1})));
    std::fs::write(turn.dir.join("answer-1"), "{\"request\":1,").unwrap();
    turn.says(json!({"type":"agent.notice","text":"on"}));
    assert_eq!(turn.answer().status, "Needs you");
    assert!(turn.chat.agent.pending_review().is_some());
    turn.says(json!({"type":"request.withdrawn","request":1}));
    turn.says(asks(2, json!({"id":1})));
    assert!(decline(&mut turn));
}

#[test]
fn a_turn_that_has_to_stop_takes_and_shows_no_yes() {
    let mut turn = Turn::new(Mode::Review);
    turn.step(1, json!({}));
    turn.says(asks(1, json!({"id":1})));
    // Another window stopped the turn.
    std::fs::write(turn.dir.join("stop"), "").unwrap();
    assert!(!allow(&mut turn, false));
    assert_eq!(replied(&turn, 1), None);
    assert_eq!(turn.answer().status, "Stopping");

    // The yes of another window came with the stop, and nobody can tell which
    // was first.
    let mut turn = Turn::new(Mode::Review);
    turn.step(1, json!({}));
    turn.says(asks(1, json!({"id":1})));
    std::fs::write(turn.dir.join("stop"), "").unwrap();
    let yes = json!({"request":1,"allow":true});
    std::fs::write(turn.dir.join("answer-1"), format!("{yes}\n")).unwrap();
    turn.chat.agent.pump();
    assert_eq!(turn.answer().status, "Stopping");
    assert!(!turn.shown().contains("· running"));
    turn.gone();
    assert_eq!(turn.answer().tools[0].result, "Outcome unknown");
}

// A link to itself can be read by nobody, whatever they may do.
#[cfg(unix)]
#[test]
fn a_yes_does_not_count_when_nobody_can_tell_about_a_stop() {
    let asked = || {
        let mut turn = Turn::new(Mode::Review);
        turn.step(1, json!({}));
        turn.says(asks(1, json!({"id":1})));
        std::os::unix::fs::symlink("stop", turn.dir.join("stop")).unwrap();
        turn
    };
    let mut turn = asked();
    assert!(!allow(&mut turn, false));
    assert_eq!(replied(&turn, 1), None);

    // The yes of another window may have come too late.
    let mut turn = asked();
    let yes = json!({"request":1,"allow":true});
    std::fs::write(turn.dir.join("answer-1"), format!("{yes}\n")).unwrap();
    turn.chat.agent.pump();
    // It does not say that the action runs, nor that the turn stops.
    assert_eq!(turn.answer().status, UNCHECKED);
}

#[test]
fn what_nobody_agreed_to_is_never_allowed_alone_when_it_comes_again() {
    let mut turn = Turn::new(Mode::Alone);
    turn.chat.agent.flight.as_mut().unwrap().kept = Some(0);
    let unsaved = std::cell::Cell::new(false);
    let alone = |turn: &mut Turn| turn.chat.agent.approve_unasked(|_| unsaved.get());
    let run = asks(1, json!({"why":"first"}));
    turn.says(run);
    assert!(alone(&mut turn), "the turn works without asking");
    turn.says(asks(2, json!({"why":"after a yes"})));
    assert!(alone(&mut turn));

    // The user sees this one, since a file has unsaved edits, and says no.
    let edit = |n| asks(n, json!({"kind":"edit","action":"+low"}));
    unsaved.set(true);
    turn.says(edit(3));
    assert!(!alone(&mut turn) && decline(&mut turn));
    unsaved.set(false);
    turn.says(edit(4));
    assert!(!alone(&mut turn), "a no was turned into a yes");
    assert!(allow(&mut turn, false));
    turn.says(edit(5));
    assert!(alone(&mut turn), "the last word was a yes");

    // The agent takes one back and asks for the same again.
    turn.says(asks(6, json!({"action":"make high"})));
    turn.says(json!({"type":"request.withdrawn","request":6}));
    turn.says(asks(7, json!({"action":"make high","actor":{"id":"h"}})));
    assert!(!alone(&mut turn));
    assert_eq!(replied(&turn, 7), None);
}

#[test]
fn a_second_try_always_waits_for_the_user() {
    let first = |n, root: &PathBuf| asks(n, json!({"folder":root,"repeat":true}));
    let second = |n, root: &PathBuf| asks(n, json!({"folder":root,"repeat":true,"tried":true}));
    for (case, mode) in [
        ("works alone", Mode::Alone),
        ("goes on", Mode::Alone),
        ("allowed in the chat", Mode::Review),
        ("allowed in the chat and works alone", Mode::Alone),
    ] {
        for tried in [true, false] {
            let mut turn = Turn::new(mode);
            let root = folder(&turn);
            match case {
                "goes on" => {
                    let run = turn.chat.agent.held().unwrap();
                    assert!(turn.chat.agent.go_on(run).unwrap());
                    turn.read();
                }
                _ if mode == Mode::Alone => {
                    turn.chat.agent.flight.as_mut().unwrap().kept = Some(0);
                }
                _ => {}
            }
            let mut n = 1;
            if case.starts_with("allowed") {
                turn.says(first(1, &root));
                assert!(allow(&mut turn, true));
                n = 2;
            }
            let ask = if tried { second } else { first };
            turn.says(ask(n, &root));
            let unasked = turn.chat.agent.approve_unasked(|_| false);
            assert_eq!(unasked, !tried, "{case}");
            if !tried {
                continue;
            }
            assert_eq!(replied(&turn, n), None, "{case}");
            assert_eq!(turn.chat.agent.stance(), "waiting for your answer");
            assert_eq!(turn.answer().status, "Needs you", "{case}");
            assert!(turn.chat.waiting().review.is_some(), "{case}");
            // The yes counts for this try, not for the next one.
            assert!(allow(&mut turn, false), "{case}");
            turn.says(second(n + 1, &root));
            assert!(!turn.chat.agent.approve_unasked(|_| false), "{case}");
            assert!(allow(&mut turn, false), "{case}");
            // Another first try goes on as before.
            turn.says(first(n + 2, &root));
            assert!(turn.chat.agent.approve_unasked(|_| false), "{case}");
        }
    }
}

#[test]
fn a_line_that_wraps_is_heard_as_one_with_its_number() {
    let mut turn = Turn::new(Mode::Review);
    let long = format!("make {}", "tide ".repeat(20));
    turn.says(asks(1, json!({"action":format!("{long}\nmake low")})));
    let card = card(&turn).unwrap();
    assert!(card.rows.len() > 2);
    let whole = format!("1  {long}\n2  make low");
    assert!(card.heard().ends_with(&whole), "{}", card.heard());
}

fn withdrawn(request: u64) -> Value {
    json!({"type":"request.withdrawn","request":request})
}

#[test]
fn a_yes_that_came_too_late_is_no_yes_when_the_same_comes_again() {
    // The turn works without asking and gives the yes itself.
    let mut turn = Turn::new(Mode::Alone);
    turn.chat.agent.flight.as_mut().unwrap().kept = Some(0);
    turn.says(asks(1, json!({})));
    assert!(turn.chat.agent.approve_unasked(|_| false));
    turn.says(withdrawn(1));
    turn.says(asks(2, json!({"why":"again"})));
    assert!(!turn.chat.agent.approve_unasked(|_| false));
    assert_eq!(replied(&turn, 2), None);
    // Once the user has seen it and agreed, it runs by itself again.
    assert!(allow(&mut turn, false));
    turn.says(asks(3, json!({})));
    assert!(turn.chat.agent.approve_unasked(|_| false));

    // The user allowed the command in this chat.
    let mut turn = Turn::new(Mode::Review);
    let root = folder(&turn);
    let ask = |n| asks(n, json!({"folder":root,"repeat":true}));
    turn.says(ask(1));
    assert!(allow(&mut turn, true));
    turn.says(ask(2));
    assert!(turn.chat.agent.approve_unasked(|_| false));
    turn.says(withdrawn(2));
    turn.says(ask(3));
    assert!(!turn.chat.agent.approve_unasked(|_| false));
    assert_eq!(replied(&turn, 3), None);
    assert!(allow(&mut turn, false));
    turn.says(ask(4));
    assert!(turn.chat.agent.approve_unasked(|_| false));
}

// The turn's process reads the same examples.
#[test]
fn the_order_of_the_places_makes_no_new_request() {
    let examples = include_str!("../../../../cli/tests/fixtures/agent-same.json");
    let examples: Value = serde_json::from_str(examples).unwrap();
    let first = examples["same"][0].clone();
    for (kind, waits) in [("same", true), ("others", false)] {
        for again in examples[kind].as_array().unwrap() {
            let mut turn = Turn::new(Mode::Alone);
            turn.chat.agent.flight.as_mut().unwrap().kept = Some(0);
            turn.says(first.clone());
            assert!(decline(&mut turn));
            let mut again = again.clone();
            again["request"] = 2.into();
            turn.says(again.clone());
            assert!(!turn.broken());
            let allowed = turn.chat.agent.approve_unasked(|_| false);
            assert_eq!(allowed, !waits, "{again}");
        }
    }
}

#[test]
fn an_answer_counts_only_as_the_turns_process_reads_it() {
    use axio_protocol::answer::AGENT_LIMIT;
    let yes = "{\"request\":1,\"allow\":true}";
    let long = |size: usize| format!("{yes}{}\n", " ".repeat(size - yes.len() - 1));
    for (answer, counts) in [
        (format!("{yes}\n"), true),
        (long(AGENT_LIMIT), true),
        (long(AGENT_LIMIT + 1), false),
        // The start of it is a whole answer.
        (format!("{yes}\n{}", " ".repeat(AGENT_LIMIT)), false),
        (format!("{yes}\n{yes}\n"), false),
        (yes.into(), false),
        (
            "{\"request\":1,\"allow\":false,\"allow\":true}\n".into(),
            false,
        ),
        (
            "{\"request\":1,\"allow\":true,\"allow\":false}\n".into(),
            false,
        ),
        ("{\"request\":1,\"allow\":false,\"note\":7}\n".into(), false),
        (
            "{\"request\":1,\"allow\":false,\"more\":true}\n".into(),
            false,
        ),
        ("{\"request\":1,\"allow\":false}\n".into(), true),
        (
            "{\"request\":1,\"allow\":false,\"note\":\"Not now\"}\n".into(),
            true,
        ),
        // Desktop sends no such note, but the turn's process takes it.
        (
            "{\"request\":1,\"allow\":false,\"note\":\"Skip Slovakia\"}\n".into(),
            true,
        ),
    ] {
        let mut turn = Turn::new(Mode::Review);
        turn.says(asks(1, json!({})));
        std::fs::write(turn.dir.join("answer-1"), &answer).unwrap();
        turn.chat.agent.pump();
        let waits = turn.chat.agent.pending_review().is_some();
        let (size, start) = (answer.len(), answer.chars().take(60).collect::<String>());
        assert_eq!(!waits, counts, "{size} bytes: {start}");
    }
}

// A question in an unfamiliar format still has a number like every other one.
#[test]
fn a_question_that_cannot_be_shown_still_takes_a_number() {
    let question = |n: u64| {
        json!({"type":"desktop.question","request":n,"tool":"agent","questions":[
            {"question":"Which tide?","options":[{"label":"Low"},{"label":"High"}]}]})
    };
    let mut turn = Turn::new(Mode::Review);
    turn.says(question(1));
    turn.says(withdrawn(1));
    turn.says(asks(2, json!({})));
    assert!(!turn.broken());
    assert!(turn.chat.agent.pending_review().is_some());
    assert!(turn.answer().other.as_ref().unwrap().notices.is_empty());
    assert!(allow(&mut turn, false));
    // Another window can have answered this one.
    turn.says(question(3));
    turn.says(asks(4, json!({})));
    assert!(!turn.broken() && turn.chat.agent.pending_review().is_some());

    for events in [
        vec![question(2)],
        vec![asks(1, json!({})), question(2)],
        vec![question(1), asks(1, json!({}))],
    ] {
        let mut turn = Turn::new(Mode::Review);
        for event in &events {
            turn.says(event.clone());
        }
        assert!(turn.broken(), "{events:?}");
    }
}

#[test]
fn a_yes_that_a_stop_overtook_is_not_told_as_running() {
    for allow in [true, false] {
        let mut turn = Turn::new(Mode::Review);
        turn.step(1, json!({}));
        turn.says(asks(1, json!({"id":1})));
        turn.answer_mut().given(allow, false);
        assert!(turn.chat.agent.pending_review().is_none());
        assert_ne!(turn.answer().status, "Running action");
        assert!(!turn.shown().contains("· running"));
        turn.gone();
        let result = if allow { "Outcome unknown" } else { "Not run" };
        assert_eq!(turn.answer().tools[0].result, result);
    }
}

#[test]
fn a_no_takes_back_that_the_command_is_allowed_in_the_chat() {
    let mut turn = Turn::new(Mode::Review);
    let root = folder(&turn);
    let ask = |n| asks(n, json!({"folder":root,"repeat":true}));
    turn.says(ask(1));
    assert!(allow(&mut turn, true));
    turn.says(ask(2));
    assert!(turn.chat.agent.approve_unasked(|_| false));
    turn.says(withdrawn(2));
    // It waits for the user, who says no this time.
    turn.says(ask(3));
    assert!(decline(&mut turn));
    assert_eq!(
        turn.chat.agent.allowed(),
        None,
        "the next turn would run it"
    );

    // So does a no to a second try, which nobody can allow in the chat.
    let mut turn = Turn::new(Mode::Review);
    let root = folder(&turn);
    let ask = |n, tried: bool| asks(n, json!({"folder":root,"repeat":true,"tried":tried}));
    turn.says(ask(1, false));
    assert!(allow(&mut turn, true));
    turn.says(ask(2, true));
    let (_, review) = turn.chat.agent.pending_review().unwrap();
    assert!(!review.repeats() && !turn.chat.agent.approve_unasked(|_| false));
    assert!(decline(&mut turn));
    assert_eq!(turn.chat.agent.allowed(), None);
    turn.says(ask(3, false));
    assert!(!turn.chat.agent.approve_unasked(|_| false));
    assert_eq!(replied(&turn, 3), None);

    // The other window's no counts even if this one stops before its next read.
    for stop in [false, true] {
        let mut turn = Turn::new(Mode::Review);
        let root = folder(&turn);
        let ask = |n, tried: bool| asks(n, json!({"folder":root,"repeat":true,"tried":tried}));
        turn.says(ask(1, false));
        assert!(allow(&mut turn, true));
        turn.says(ask(2, true));
        std::fs::write(
            turn.dir.join("answer-2"),
            "{\"request\":2,\"allow\":false}\n",
        )
        .unwrap();
        if stop {
            let run = turn.chat.agent.target().unwrap();
            assert!(turn.chat.agent.stop_target(run).unwrap());
            assert_eq!(turn.chat.agent.allowed(), None);
        }
        turn.chat.agent.pump();
        assert!(turn.chat.agent.pending_review().is_none());
        assert_eq!(
            turn.chat.agent.allowed(),
            None,
            "stopped before reading: {stop}"
        );
    }
}

// Such a request never runs by itself, but a no means the command and not how
// it was asked for.
#[test]
fn a_no_takes_the_permission_back_however_the_command_was_asked_for() {
    for more in [
        json!({"repeat":false}),
        json!({"outside":true,"places":["/etc/hosts"]}),
        json!({"tried":true}),
        json!({"action":null,"part":"make tidy","omitted":1}),
        // It can be any folder then.
        json!({"folder":null,"repeat":false}),
    ] {
        let mut turn = Turn::new(Mode::Review);
        let root = folder(&turn);
        let ask = |n| asks(n, json!({"folder":root,"repeat":true}));
        turn.says(ask(1));
        assert!(allow(&mut turn, true));
        let mut other = ask(2);
        for (key, value) in more.as_object().unwrap() {
            other[key] = value.clone();
        }
        turn.says(other);
        assert!(!turn.chat.agent.approve_unasked(|_| false), "{more}");
        assert!(decline(&mut turn));
        assert_eq!(turn.chat.agent.allowed(), None, "{more}");
        turn.says(ask(3));
        assert!(!turn.chat.agent.approve_unasked(|_| false), "{more}");
    }

    // Another command, folder or helper is none of its business.
    for more in [
        json!({"action":"make tide"}),
        json!({"folder":"/work/reef"}),
        json!({"actor":{"id":"R/1","name":"Check"}}),
        json!({"actor":{"id":"R/1","name":"Check"},"folder":null,"repeat":false}),
        json!({"kind":"other"}),
    ] {
        let mut turn = Turn::new(Mode::Review);
        let root = folder(&turn);
        let ask = |n| asks(n, json!({"folder":root,"repeat":true}));
        turn.says(ask(1));
        assert!(allow(&mut turn, true));
        let mut other = ask(2);
        for (key, value) in more.as_object().unwrap() {
            other[key] = value.clone();
        }
        turn.says(other);
        assert!(decline(&mut turn));
        turn.says(ask(3));
        assert!(turn.chat.agent.approve_unasked(|_| false), "{more}");
    }
}

#[test]
fn the_projects_folder_is_known_by_the_name_that_the_turns_process_writes() {
    let mut turn = Turn::new(Mode::Review);
    let root = folder(&turn);
    let ask = |n| asks(n, json!({"folder":root,"repeat":true}));
    turn.says(ask(1));
    let shown = card(&turn).unwrap();
    assert!(shown.note.contains("Runs in shore "), "{}", shown.note);
    let (_, review) = turn.chat.agent.pending_review().unwrap();
    assert!(review.repeats());
    assert!(allow(&mut turn, true));
    turn.says(ask(2));
    assert!(turn.chat.agent.approve_unasked(|_| false));

    // A link to it has a name of its own.
    link(&root, &root.join("reef"));
    turn.says(asks(3, json!({"folder":root.join("reef"),"repeat":true})));
    let shown = card(&turn).unwrap();
    assert!(!shown.note.contains("Runs in shore "), "{}", shown.note);
    let (_, review) = turn.chat.agent.pending_review().unwrap();
    assert!(!review.repeats());
    assert!(!turn.chat.agent.approve_unasked(|_| false));
}

// Only the long name can say the dot at the end, so the short one leads to the
// other folder.
#[cfg(windows)]
#[test]
fn a_short_name_that_windows_reads_as_another_folder_is_not_its_own() {
    let data = fixture();
    let root = data.canonicalize().unwrap();
    for name in ["reef", "reef."] {
        std::fs::create_dir(root.join(name)).unwrap();
        let folder = axio_files::names::without_prefix(root.join(name).to_str().unwrap());
        assert_eq!(
            crate::agent::asks::real(&folder).is_some(),
            name == "reef",
            "{folder}"
        );
    }
    std::fs::remove_dir(root.join("reef.")).unwrap();
}

#[test]
fn a_running_clock_does_not_redraw_the_reply_between_words() {
    let mut turn = Turn::new(Mode::Review);
    turn.answer_mut().text = "The tide is rising.".into();
    turn.answer_mut().status = "Responding";
    turn.chat.agent.last_update = 59;
    turn.chat.agent.elapsed_seconds = 60;
    let before = drawn(&turn);
    let layout = |turn: &Turn| {
        crate::transcript::blocks(&turn.chat, false)
            .iter()
            .map(|b| b.line())
            .collect::<Vec<_>>()
    };
    let lines = layout(&turn);
    assert!(turn.shown().contains("Responding 1:00"));
    assert!(!turn.shown().ends_with("\nThinking"));
    turn.chat.agent.elapsed_seconds = 61;
    assert!(turn.shown().ends_with("\nThinking"));
    let waiting = drawn(&turn);
    assert_eq!(layout(&turn), lines, "a pause added a row to the reply");
    assert_eq!(before, waiting, "a pause rebuilt the conversation");
    turn.chat.agent.elapsed_seconds = 62;
    assert_eq!(drawn(&turn), waiting);
    assert_eq!(layout(&turn), lines);
    assert!(turn.shown().contains("Responding 1:02"));
    turn.chat.agent.last_update = 62;
    assert!(!turn.shown().ends_with("\nThinking"));
    assert_eq!(layout(&turn), lines);
    assert_eq!(drawn(&turn), before);
    turn.chat.agent.elapsed_seconds = 70;
    turn.answer_mut().tools.push(crate::agent::Step::default());
    assert!(
        !turn.shown().ends_with("\nThinking"),
        "a step is still running"
    );
    turn.answer_mut().tools.clear();
    for status in [
        "Stopping",
        "Waiting for approval",
        "Running a command",
        "Failed",
    ] {
        turn.answer_mut().status = status;
        assert!(!turn.shown().ends_with("\nThinking"), "{status}");
    }
}

fn between_words() -> Turn {
    let mut turn = Turn::new(Mode::Review);
    turn.item("started", 1, json!({"type":"message","text":""}));
    turn.says(json!({"type":"item.delta","id":1,"kind":"message","delta":"The tide"}));
    turn.chat.agent.elapsed_seconds = turn.chat.agent.last_update + 3;
    assert!(turn.shown().ends_with("\nThinking"));
    turn
}

#[test]
fn a_search_finds_a_word_to_the_agent_where_it_stands() {
    use crate::saved::{Cursor, Hit, Part, Transcript};
    let mut turn = over(|turn| {
        turn.step(1, json!({"output":"ferry\n"}));
        turn.step(1, json!({"output":"ferry\n","status":"failed"}));
        let folder = run::Run::attach(&turn.dir).unwrap().0;
        folder.steer(SENT, "Take the purple ferry").unwrap();
        turn.says(json!({"type":"agent.delivery","steer":1,"state":"arrived"}));
        turn.says(json!({"type":"item.started","id":2,"item":{"type":"message","text":""}}));
        turn.item(
            "completed",
            2,
            json!({"type":"message","text":"Which ferry?"}),
        );
    });
    let run = turn.answer().run.clone();
    turn.chat.put_page(Transcript {
        turns: vec![None, Some(run.clone()), Some(run.clone()), Some(run)],
        ..Transcript::unnamed(
            vec![
                Part::Reply("The ferry is late.".into()),
                Part::Question("check the tide".into()),
                Part::Question("Take the purple ferry".into()),
                Part::Reply("Which ferry?".into()),
            ],
            Cursor {
                page: 1,
                pages: 1,
                snapshot: "s".into(),
            },
        )
    });
    let hit = Hit {
        part: 2,
        start: 9,
        end: 21,
        continues: false,
    };
    // Find numbers what stands before it: a saved reply and an output.
    let chat = &mut turn.chat;
    assert_eq!(chat.reveal_message("purple ferry", Some(hit)), Ok(1));
    assert_eq!(chat.reveal_message("ferry", Some(hit)), Ok(3));
    assert_eq!(chat.reveal_message("which ferry", None), Ok(1));
}

#[test]
fn an_answer_to_the_agent_is_counted_but_no_message_of_the_saved_chat() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(wants(1, tables()));
    let id = turn.chat.agent.target().unwrap();
    turn.chat.agent.reply(id, 1, false).unwrap();
    let words = &turn.answer().other.as_ref().unwrap().words;
    let said = words[0].text.clone();
    let said = said.split_whitespace().next().unwrap();
    assert!(turn.chat.reveal_message(said, None).is_err(), "{said}");
    turn.item("started", 1, json!({"type":"message","text":""}));
    turn.item("completed", 1, json!({"type":"message","text":said}));
    let before = turn.shown().matches(said).count() - 1;
    assert_eq!(
        turn.chat.reveal_message(said, None),
        Ok(before + 1),
        "{}",
        turn.shown()
    );
}

/// A turn to which `happens`, up to its end.
fn over(happens: impl FnOnce(&mut Turn)) -> Turn {
    let mut turn = Turn::new(Mode::Review);
    turn.says(json!({"type":"agent.delivery","message":SENT,"state":"arrived"}));
    happens(&mut turn);
    turn.end("completed", json!({}));
    assert!(!turn.broken() && turn.answer().recorded());
    turn
}

#[test]
fn thinking_ends_as_soon_as_stop_is_requested() {
    let mut turn = between_words();
    turn.chat.agent.stop().unwrap();
    assert!(turn.chat.agent.running());
    assert!(!turn.shown().ends_with("\nThinking"));
}

#[test]
fn thinking_ends_on_failure_before_cleanup() {
    let mut turn = between_words();
    turn.says(json!({"type":"turn.ended","outcome":"failed","stop":null}));
    turn.chat.agent.elapsed_seconds = turn.chat.agent.last_update + 3;
    assert!(!turn.shown().ends_with("\nThinking"));
}

#[test]
fn thinking_ends_when_the_connection_is_lost() {
    let mut turn = between_words();
    turn.gone();
    assert_eq!(turn.answer().status, "Incomplete reply");
    assert!(!turn.shown().ends_with("\nThinking"));
}

#[test]
fn thinking_ends_before_the_final_receipt_arrives() {
    let mut turn = between_words();
    turn.says(json!({"type":"turn.ended","outcome":"completed","stop":null}));
    turn.chat.agent.elapsed_seconds = turn.chat.agent.last_update + 3;
    assert!(!turn.shown().ends_with("\nThinking"));
}

#[test]
fn the_seconds_of_a_slow_start_do_not_rebuild_the_conversation() {
    let mut turn = Turn::new(Mode::Review);
    turn.says(json!({"type":"agent.starting","name":"Harbour"}));
    turn.chat.agent.elapsed_seconds = 12;
    let before = drawn(&turn);
    turn.chat.agent.elapsed_seconds = 13;
    assert!(turn.shown().contains("Starting… 13 s"));
    assert_eq!(drawn(&turn), before);
}

#[test]
fn the_end_of_a_turn_takes_no_row_away_below_its_reply() {
    let count = json!({"type":"agent.usage","input":1200,"output":80,"cached":0});
    for (counted, outcome) in [
        (false, "completed"),
        (true, "completed"),
        (false, "interrupted"),
        (true, "interrupted"),
        (false, "failed"),
    ] {
        let mut turn = Turn::new(Mode::Review);
        turn.item("started", 1, json!({"type":"message","text":""}));
        turn.says(json!({"type":"item.delta","id":1,"kind":"message","delta":"The tide"}));
        assert_eq!(turn.below(), [""]);
        if counted {
            turn.says(count.clone());
        }
        let running = turn.below();
        assert_eq!(running.len(), 1, "{running:?}");
        turn.end(outcome, json!({}));
        let ended = turn.below();
        assert_eq!(
            ended.len(),
            1,
            "{counted} {outcome}: {running:?} -> {ended:?}"
        );
        // The next question takes its place.
        let next = Answer {
            prompt: "And at noon?".into(),
            ..Default::default()
        };
        turn.chat.agent.history.push(next);
        let blocks = crate::transcript::blocks(&turn.chat, false);
        assert!(
            !blocks
                .iter()
                .any(|b| b.kind == Kind::Label && b.text().is_empty())
        );
    }
}

#[test]
fn a_turn_is_whole_here_once_all_of_it_was_read_and_kept() {
    let says = |turn: &mut Turn, id: u64, text: &str| {
        turn.item("started", id, json!({"type":"message","text":""}));
        turn.item("completed", id, json!({"type":"message","text":text}));
    };
    let steer = |turn: &mut Turn, there: bool| {
        if there {
            let folder = run::Run::attach(&turn.dir).unwrap().0;
            folder.steer(SENT, "Use the other one").unwrap();
        }
        turn.says(json!({"type":"agent.delivery","steer":1,"state":"arrived"}));
    };
    let steps = |turn: &mut Turn, last: usize| {
        for id in 1..=last as u64 {
            turn.step(id, json!({}));
            turn.step(id, json!({"status":"done"}));
        }
    };
    let whole = over(|turn| {
        assert!(!turn.answer().whole(), "it is at work");
        steps(turn, STEPS);
        steer(turn, true);
        turn.says(asks(1, json!({"step":STEPS})));
        says(turn, STEPS as u64 + 1, "Low.");
    });
    assert!(whole.answer().whole());
    let run = whole.dir.file_name().unwrap().to_str().unwrap();
    assert_eq!(whole.answer().run, run);
    // A stop is an end like any other.
    let mut stopped = Turn::new(Mode::Review);
    says(&mut stopped, 1, "Lo");
    stopped.end("interrupted", json!({}));
    assert!(stopped.answer().whole());

    let short = |what: &str, turn: Turn| assert!(!turn.answer().whole(), "{what}");
    short("a step too many", over(|turn| steps(turn, STEPS + 1)));
    let long = over(|turn| {
        for id in 1..=3 {
            says(turn, id, &"a".repeat(LIMIT / 2));
        }
    });
    short("more text than fits", long);
    short("a word nobody can read", over(|turn| steer(turn, false)));
    let loose = over(|turn| {
        turn.says(asks(1, json!({})));
        assert!(allow(turn, false));
    });
    short("an action that is no step", loose);
    let mut unasked = over(|_| {});
    assert!(unasked.answer().whole());
    unasked.answer_mut().prompt = " ".into();
    assert!(!unasked.answer().whole(), "its question is lost");
    let mut unsure = over(|_| {});
    unsure.answer_mut().status = UNCHECKED;
    assert!(!unsure.answer().whole(), "it may still be at work");
}

#[test]
fn a_turn_whose_record_lacks_a_line_is_not_whole_here() {
    let message = |text: &str| json!({"type":"message","text":text});
    let step = json!({"type":"agent_step","kind":"run","title":"Run a command","target":"make","outside":false});
    let mut done = step.clone();
    done["status"] = "done".into();
    let lines = [
        ("started", 1, message("")),
        ("completed", 1, message("I look.")),
        ("started", 2, step),
        ("completed", 2, done),
        ("started", 3, message("")),
        ("completed", 3, message("Low.")),
    ];
    let without = |lost: &[usize]| {
        over(|turn| {
            turn.items = 3;
            for (at, (kind, id, item)) in lines.iter().enumerate() {
                if !lost.contains(&at) {
                    turn.item(kind, *id, item.clone());
                }
            }
        })
    };
    assert!(without(&[]).answer().whole());
    for lost in [&[0][..], &[1], &[2], &[3], &[4], &[5]] {
        assert!(!without(lost).answer().whole(), "{lost:?}");
    }
    // An item with both of its lines, also the last and the only one.
    for lost in [&[0, 1][..], &[2, 3], &[4, 5], &[2, 3, 4, 5]] {
        assert!(!without(lost).answer().whole(), "{lost:?}");
    }
    let nothing = over(|turn| turn.items = 1);
    assert!(!nothing.answer().whole(), "its only reply is lost");
    // Where the end does not say how many there were, nobody knows.
    let mut unsaid = Turn::new(Mode::Review);
    unsaid.item("started", 1, message(""));
    unsaid.item("completed", 1, message("Low."));
    unsaid.end("completed", json!({"items":null}));
    assert!(!unsaid.answer().whole());
    // What an agent still does after the turn is in the saved chat alone.
    let mut late = Turn::new(Mode::Review);
    late.says(json!({"type":"turn.ended","outcome":"completed","stop":null}));
    late.item("started", 1, message(""));
    late.item("completed", 1, message("Low."));
    late.says(json!({"type":"result","version":1,"session":"bay","turn_outcome":"completed","outcome":"completed","exit_code":0,"cleanup":"complete","items":1}));
    late.gone();
    assert!(!late.shown().contains("Low.") && !late.answer().whole());
}

#[test]
fn a_word_to_the_agent_that_the_record_lacks_is_read_in_the_saved_chat() {
    use crate::saved::{Cursor, Part, Transcript};
    let after = |lost: &[u64], more: Value| {
        let mut turn = Turn::new(Mode::Review);
        let folder = run::Run::attach(&turn.dir).unwrap().0;
        for (number, text) in [(1, "Use the ferry"), (2, "Not the bridge")] {
            folder.steer(SENT, text).unwrap();
            if !lost.contains(&number) {
                turn.says(json!({"type":"agent.delivery","steer":number,"state":"arrived"}));
            }
        }
        turn.steers = 2;
        turn.end("completed", more);
        let run = turn.answer().run.clone();
        let parts = ["check the tide", "Use the ferry", "Not the bridge"];
        let page = parts.map(|text| Part::Question(text.into())).into();
        let cursor = Cursor {
            page: 1,
            pages: 1,
            snapshot: "s".into(),
        };
        turn.chat.put_page(Transcript {
            turns: vec![Some(run); 3],
            ..Transcript::unnamed(page, cursor)
        });
        turn
    };
    let turn = after(&[], json!({}));
    assert!(turn.answer().whole());
    assert_eq!(turn.chat.saved_parts().count(), 0, "{}", turn.shown());
    for lost in [&[1][..], &[2], &[1, 2]] {
        let turn = after(lost, json!({}));
        assert!(!turn.answer().whole(), "{lost:?}");
        let shown = turn.shown();
        for text in ["Use the ferry", "Not the bridge"] {
            assert!(shown.contains(text), "{lost:?} {text}\n{shown}");
        }
    }
    // Where the end says something else than what is here, nobody knows.
    for steers in [json!(null), json!(0), json!(1), json!(3)] {
        let turn = after(&[], json!({"steers":steers}));
        assert!(!turn.answer().whole() && turn.answer().complete());
    }
}

#[test]
fn lines_that_a_reply_had_before_its_end_dont_take_its_empty_row() {
    let notice = json!({"type":"agent.notice","text":"Still running: make watch."});
    let limit = json!({"type":"agent.limit","name":"5 hours","used_percent":92,"resets_at":null});
    let plan = json!({"type":"agent.plan","steps":[{"text":"Look","state":"done"}]});
    for (lines, outcome) in [
        (vec![&notice], "completed"),
        (vec![&limit], "completed"),
        (vec![&notice, &limit], "interrupted"),
        // Its cause and its plan come with the end and take the row.
        (vec![&notice], "failed"),
        (vec![&plan], "completed"),
        (vec![&plan, &notice], "completed"),
    ] {
        let mut turn = Turn::new(Mode::Review);
        turn.item("started", 1, json!({"type":"message","text":""}));
        turn.says(json!({"type":"item.delta","id":1,"kind":"message","delta":"The tide"}));
        for line in &lines {
            turn.says((*line).clone());
        }
        let running = turn.below();
        assert_eq!(running.last().unwrap(), "");
        turn.end(outcome, json!({}));
        let ended = turn.below();
        let which = format!("{lines:?} {outcome}: {running:?} -> {ended:?}");
        assert_eq!(ended.len(), running.len(), "{which}");
    }
}

#[test]
fn a_copy_link_names_the_turn_and_not_its_place() {
    let mut turn = Turn::new(Mode::Review);
    turn.item("started", 1, json!({"type":"message","text":""}));
    turn.says(json!({"type":"item.delta","id":1,"kind":"message","delta":"```\nebb\n```"}));
    let id = turn.chat.agent.latest_id;
    assert_ne!(id, 0);
    assert_eq!(turn.links(), [format!("axio:copy/{id}")]);
    let blocks = crate::transcript::blocks(&turn.chat, false);
    let code = blocks.iter().find_map(|b| b.href.clone());
    assert_eq!(code, Some(format!("axio:code/{id}/0")));
}

#[test]
fn a_turn_without_its_result_is_not_whole_here() {
    let ends = |last: &str| {
        let mut turn = Turn::new(Mode::Review);
        turn.item("started", 1, json!({"type":"message","text":""}));
        turn.item("completed", 1, json!({"type":"message","text":"Low."}));
        turn.says(json!({"type":"turn.ended","outcome":"completed","stop":null}));
        use std::io::Write;
        turn.record.write_all(last.as_bytes()).unwrap();
        turn.gone();
        turn
    };
    for last in [
        "",
        r#"{"type":"result","version":1,"session":"bay","turn_outcome":"comp"#,
        "nothing a turn says\n",
    ] {
        let turn = ends(last);
        assert!(turn.shown().contains("Low."));
        assert!(!turn.answer().whole(), "{last}");
    }
}
