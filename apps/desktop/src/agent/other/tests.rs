#[cfg(unix)]
use super::super::tests::harbour;
use super::super::tests::{left_behind, left_by_other, whole_turn};
use super::*;
use crate::markdown::Kind;
use crate::project::{Chat, fixture};
use serde_json::json;
use std::fs::File;

const SENT: &str = "0e7c1a52-5b0e-4a1f-9a55-3f0d2c6b8e11";

/// A turn of another agent at work, whose record grows with each line.
struct Turn {
    chat: Chat,
    record: File,
    dir: PathBuf,
    // Unlocked, the turn's process is gone.
    engine: Option<File>,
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
        self.write(&event.to_string());
    }

    fn item(&mut self, kind: &str, id: u64, item: Value) {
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
        let mut result = json!({"type":"result","version":1,"session":"bay","turn_outcome":outcome,"outcome":outcome,"exit_code":code,"cleanup":"complete","error":null,"cause":null,"next":null,"text":"","usage":null,"cost":null,"stop":null});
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
        ("silent", "Harbour ended in the middle of its work."),
        ("crashed", "Harbour ended in the middle of its work."),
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
                .contains("Nothing was sent. Run `harbour login`"),
            "{}",
            answer.cause
        );
        assert!(turn.links().contains(&"axio:details/0".to_owned()));
        // Axio's own setup has nothing to do with it.
        assert!(!turn.shown().contains("Check setup"));
    }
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
        assert!(turn.chat.agent.stop_target(run) && turn.dir.join("stop").exists());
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
    let (other, _engine) = left_by_other(&data, Mode::Review, None, &[started, step]);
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
            agent.stop_target(agent.latest_id);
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
        let mut other = Other::new("Harbour");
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

#[test]
fn an_end_that_nobody_asked_for_gives_its_reason_and_is_no_failure() {
    let said = "Nobody followed this turn, so it ended. Changes made so far stay.";
    for (cleanup, label) in [("complete", "Stopped"), ("unknown", "Unknown")] {
        let mut turn = Turn::new(Mode::Alone);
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
