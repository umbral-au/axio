//! The questions of an agent: one at a time, each with a number of its own,
//! and answered only by exactly what the [parent module](super) lists.

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};

use axio_agents::{Kind, Reply};
use axio_protocol::answer::{AGENT_LIMIT as ANSWER_LIMIT, WORDS};
use axio_runtime::runs::{Mode, Run as Folder};
use serde_json::{Value, json};

use super::record;
use crate::ask::desktop::{self, Said};
use crate::redact::Redactor;
use crate::review_text::visible;

/// The most questions that wait at once, and the most bytes of them.
const WAITING: usize = 64;
const ROOM: usize = 8 * 1024 * 1024;
/// How often the same thing is asked again after answers that are none.
const TRIES: usize = 100;

/// Something the agent waits for, frozen as it came.
pub(super) struct Question {
    /// The driver's id of it.
    pub(super) id: String,
    pub(super) kind: Kind,
    /// The driver's id of the step it is about, if the agent told of one.
    pub(super) step: Option<String>,
    /// What is shown, all but the number.
    pub(super) event: Value,
    pub(super) wants: Wants,
    /// It was asked while the turn could not decide it, as when a window was
    /// there. From then on it waits for a person, under whatever number it
    /// is asked again, even after they let the turn work on. So does a second
    /// try, of which some may have happened already.
    pub(super) seen: bool,
}

impl Question {
    /// Stands for what would be done or what is to be known, whichever step
    /// or helper asks and for whatever reason.
    fn asks(&self) -> u64 {
        const WHAT: [&str; 6] = ["kind", "action", "part", "omitted", "folder", "questions"];
        let mut hasher = DefaultHasher::new();
        for field in WHAT {
            self.event[field].to_string().hash(&mut hasher);
        }
        // The same places in another order are no new request.
        let places = self.event["places"].as_array().into_iter().flatten();
        let places: BTreeSet<_> = places.map(Value::to_string).collect();
        places.hash(&mut hasher);
        hasher.finish()
    }
}

pub(super) enum Wants {
    /// A yes to an action, which only counts one at a time if the `whole`
    /// of it was shown.
    Yes {
        whole: bool,
    },
    Words(Vec<Choices>),
}

/// How one question can be answered.
pub(super) struct Choices {
    pub(super) options: usize,
    pub(super) many: bool,
    pub(super) free: bool,
}

#[derive(Debug, PartialEq)]
pub(super) enum Decision {
    Allow,
    Decline(Option<String>),
    Reply(Option<Vec<Reply>>),
}

#[derive(Default)]
pub(super) struct Asked {
    /// The number of the last question.
    last: u64,
    open: Option<Question>,
    waiting: VecDeque<Question>,
    /// What was asked in the seen questions that the agent took back, and in
    /// those that were declined, since it can ask the same again.
    seen: HashSet<u64>,
    /// Answers in a row that were none.
    damaged: usize,
}

impl Asked {
    /// Takes in a question, or gives it back when too many wait.
    pub(super) fn add(&mut self, question: Question) -> Result<(), Question> {
        let size = |it: &Question| it.event.to_string().len();
        let used: usize = self.waiting.iter().map(size).sum();
        if self.waiting.len() == WAITING || used + size(&question) > ROOM {
            return Err(question);
        }
        self.waiting.push_back(question);
        Ok(())
    }

    /// The agent no longer waits for this one.
    pub(super) fn withdraw(
        &mut self,
        id: &str,
        folder: &Folder,
        events: &mut Vec<Value>,
    ) -> Option<Question> {
        let taken = match self.open.take_if(|open| open.id == id) {
            Some(mut open) => {
                events.push(record::withdrawn(self.last));
                // A window may have come and gone since the last look.
                open.seen |= !folder.decides(self.last);
                open
            }
            None => {
                let at = self.waiting.iter().position(|it| it.id == id)?;
                self.waiting.remove(at)?
            }
        };
        if taken.seen {
            self.seen.insert(taken.asks());
        }
        Some(taken)
    }

    /// The turn is over, so nobody can answer any more.
    pub(super) fn close(&mut self, events: &mut Vec<Value>) {
        if self.open.take().is_some() {
            events.push(record::withdrawn(self.last));
        }
        self.waiting.clear();
    }

    /// Asks the next question if none is open, and looks for the answer to
    /// the one that is. `events` get what goes into the record, before
    /// anything is done about the answer.
    pub(super) fn look(
        &mut self,
        folder: &Folder,
        events: &mut Vec<Value>,
    ) -> Result<Option<(Question, Decision)>, &'static str> {
        const UNREADABLE: &str = "Axio could not read the answers of its window.";
        while self.damaged < TRIES {
            let new = self.open.is_none();
            if new && !self.ask(folder, events) {
                return Ok(None);
            }
            let Some(open) = &self.open else {
                return Ok(None);
            };
            let decision = match folder.answer(self.last, ANSWER_LIMIT) {
                Ok(None) if new => return Ok(None),
                Ok(None) => match self.alone(folder)? {
                    true => Some(Decision::Allow),
                    false => return Ok(None),
                },
                // Nobody can have answered what was not asked yet.
                Ok(Some(_)) if new => None,
                Ok(Some(bytes)) => read(&bytes, self.last, &open.wants, folder.mode()),
                Err(_) => None,
            };
            let Some(mut question) = self.open.take() else {
                return Ok(None);
            };
            if let Some(decision) = decision {
                self.damaged = 0;
                // Not after a yes, which a window also gives by itself in a
                // turn that works without asking.
                if matches!(decision, Decision::Decline(_)) {
                    self.seen.insert(question.asks());
                }
                return Ok(Some((question, decision)));
            }
            // The file is there for good, so only a new number helps.
            self.damaged += 1;
            events.push(record::notice(
                "Axio could not use an answer, so nothing was allowed. It asks again.",
            ));
            events.push(record::withdrawn(self.last));
            // Only a window answers, so somebody had it before them.
            question.seen = true;
            self.waiting.push_front(question);
        }
        Err(UNREADABLE)
    }

    /// Asks the next question under a new number.
    fn ask(&mut self, folder: &Folder, events: &mut Vec<Value>) -> bool {
        let Some(mut question) = self.waiting.pop_front() else {
            return false;
        };
        self.last += 1;
        let mut event = question.event.clone();
        event["request"] = self.last.into();
        events.push(event);
        // Now, since the same may have been declined or taken back while this
        // one waited.
        question.seen |= question.event["tried"] == true
            || self.seen.contains(&question.asks())
            || !folder.decides(self.last);
        self.open = Some(question);
        true
    }

    /// Whether the turn may allow the open question itself, now that no
    /// window is there. If it once could not, it never can, since a window
    /// can leave before it has read that far.
    fn alone(&mut self, folder: &Folder) -> Result<bool, &'static str> {
        let action = |open: &&mut Question| matches!(open.wants, Wants::Yes { .. });
        let Some(open) = self.open.as_mut().filter(action) else {
            return Ok(false);
        };
        if open.seen {
            return Ok(false);
        }
        let allowed = folder.allow(self.last);
        let allowed = allowed.map_err(|_| "Axio could not note what it allowed.")?;
        open.seen = !allowed;
        Ok(allowed)
    }
}

/// What an answer says, or `None` for anything that is not exactly one.
fn read(bytes: &[u8], request: u64, wants: &Wants, mode: Mode) -> Option<Decision> {
    match wants {
        Wants::Yes { whole } => match desktop::said(bytes, request)? {
            // Nobody can agree to what they were not shown.
            Said::Yes => (*whole || mode == Mode::Alone).then_some(Decision::Allow),
            Said::No(words) => Some(Decision::Decline(words)),
        },
        Wants::Words(asked) => {
            let line = desktop::line(bytes)?;
            if line == json!({"request": request, "allow": false}) {
                return Some(Decision::Reply(None));
            }
            let answers = line["answers"].as_array()?;
            if line != json!({"request": request, "answers": answers})
                || answers.len() != asked.len()
            {
                return None;
            }
            let replies = answers.iter().zip(asked).map(|(it, asked)| one(it, asked));
            Some(Decision::Reply(Some(replies.collect::<Option<_>>()?)))
        }
    }
}

/// The answer to one question: `options` by their place, and `text`.
fn one(answer: &Value, asked: &Choices) -> Option<Reply> {
    let fields = answer.as_object()?;
    if fields.keys().any(|it| it != "options" && it != "text") {
        return None;
    }
    let options = answer["options"].as_array()?.iter();
    let options = options.map(|it| usize::try_from(it.as_u64()?).ok());
    let options: Vec<usize> = options.collect::<Option<_>>()?;
    let text = match &answer["text"] {
        Value::Null => None,
        Value::String(text) if text.is_empty() => None,
        Value::String(text) => Some(text.clone()),
        _ => return None,
    };
    let fits = |text: &String| {
        asked.free
            && text.len() <= WORDS
            && visible(text, true)
            && Redactor::new(None).redact(text) == *text
    };
    let different: HashSet<_> = options.iter().collect();
    (options.iter().all(|at| *at < asked.options)
        && different.len() == options.len()
        && (options.len() <= 1 || asked.many)
        && text.iter().all(fits)
        && !(options.is_empty() && text.is_none()))
    .then_some(Reply { options, text })
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    /// A turn that works without asking, as Desktop starts one.
    struct Alone {
        data: PathBuf,
        folder: Folder,
        asked: Asked,
    }

    impl Alone {
        fn new() -> Alone {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("axio-asked-{}-{number}", std::process::id());
            let data = std::env::temp_dir().join(name);
            let dir = data.join("runs/turn");
            let mut folders = fs::DirBuilder::new();
            folders.recursive(true);
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut folders, 0o700);
            folders.create(&dir).unwrap();
            let about = json!({"format": 2, "mode": "alone", "prompt": "Tidy the notes",
                "message": "0b8f7a52-3c1d-4e6f-8a90-1b2c3d4e5f60",
                "agent": {"id": "example-1", "kind": "acp", "name": "Example agent",
                    "program": std::env::temp_dir().join("example"), "command": ["example"]}});
            put(&dir.join("about"), &about.to_string());
            put(&dir.join("desktop"), "");
            let (folder, _) = Folder::open_for_agent(&data, "turn").unwrap();
            Alone {
                data,
                folder,
                asked: Asked::default(),
            }
        }

        fn file(&self, name: &str) -> PathBuf {
            self.data.join("runs/turn").join(name)
        }

        /// A window that follows the turn until it is dropped.
        fn window(&self) -> File {
            let window = File::open(self.file("desktop")).unwrap();
            window.lock_shared().unwrap();
            window
        }

        /// The user lets the turn work on and has seen questions up to `seen`.
        fn keep(&self, seen: u64) {
            put(&self.file("keep"), &format!("{{\"seen\":{seen}}}\n"));
        }

        fn add(&mut self, id: &str, event: Value) {
            let question = Question {
                id: id.into(),
                kind: Kind::Run,
                step: None,
                event,
                wants: Wants::Yes { whole: true },
                seen: false,
            };
            assert!(self.asked.add(question).is_ok());
        }

        fn withdraw(&mut self, id: &str) {
            self.asked
                .withdraw(id, &self.folder, &mut Vec::new())
                .unwrap();
        }

        /// Looks twice, once to ask and once for what comes of it.
        fn look(&mut self) -> Option<(String, Decision)> {
            let mut look = || {
                let answered = self.asked.look(&self.folder, &mut Vec::new());
                answered.unwrap()
            };
            let answered = look().or_else(look);
            answered.map(|(question, decision)| (question.id, decision))
        }
    }

    impl Drop for Alone {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.data);
        }
    }

    fn put(path: &Path, text: &str) {
        fs::write(path, text).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
        }
    }

    fn run(action: &str) -> Value {
        json!({"type": "desktop.review", "id": 1, "tool": "agent", "kind": "run",
            "title": "Run a command", "action": action, "folder": "/made/up"})
    }

    fn allowed(id: &str) -> Option<(String, Decision)> {
        Some((id.into(), Decision::Allow))
    }

    #[test]
    fn a_stop_that_is_there_wins_over_every_answer() {
        for answer in [
            "{\"request\":1,\"allow\":true}\n",
            "{\"request\":1,\"allow\":false,\"note\":\"Not this one\"}\n",
            "not an answer\n",
        ] {
            let mut turn = Alone::new();
            let _window = turn.window();
            turn.add("a", run("make one"));
            assert_eq!(turn.look(), None);
            put(&turn.file("answer-1"), answer);
            put(&turn.file("stop"), "");
            assert_eq!(turn.look(), None, "{answer}");
            assert!(turn.asked.open.is_some(), "it is still to be declined");
        }
    }

    #[test]
    fn a_turn_that_decides_alone_allows_nothing_once_a_stop_is_there() {
        let mut turn = Alone::new();
        turn.keep(0);
        turn.add("a", run("make one"));
        put(&turn.file("stop"), "");
        assert_eq!(turn.look(), None);
        assert!(!turn.file("answer-1").exists());
    }

    #[test]
    fn what_a_person_declined_waits_for_them_when_it_is_asked_again() {
        let mut turn = Alone::new();
        let window = turn.window();
        turn.add("a", run("make one"));
        assert_eq!(turn.look(), None);
        put(&turn.file("answer-1"), "{\"request\":1,\"allow\":false}\n");
        let declined = Some(("a".into(), Decision::Decline(None)));
        assert_eq!(turn.look(), declined);
        turn.keep(1);
        drop(window);
        turn.add("b", run("make one"));
        assert_eq!(turn.look(), None);
        assert!(!turn.file("answer-2").exists());
    }

    #[test]
    fn a_yes_leaves_nothing_to_wait_for_when_the_same_is_asked_again() {
        let mut turn = Alone::new();
        let window = turn.window();
        turn.add("a", run("make one"));
        assert_eq!(turn.look(), None);
        put(&turn.file("answer-1"), "{\"request\":1,\"allow\":true}\n");
        assert_eq!(turn.look(), allowed("a"));
        turn.keep(1);
        drop(window);
        turn.add("b", run("make one"));
        assert_eq!(turn.look(), allowed("b"));
    }

    #[test]
    fn a_second_try_waits_for_a_person_in_a_turn_that_nobody_follows() {
        let tried = |action: &str| {
            let mut event = run(action);
            event["tried"] = true.into();
            event
        };
        let mut turn = Alone::new();
        turn.keep(0);
        turn.add("a", tried("make one"));
        assert_eq!(turn.look(), None);
        assert!(!turn.file("answer-1").exists());
        // The next window lets the turn work on, which is no yes to this.
        turn.keep(1);
        assert_eq!(turn.look(), None);
        put(&turn.file("answer-1"), "{\"request\":1,\"allow\":true}\n");
        assert_eq!(turn.look(), allowed("a"));
        // The yes was for that try only, and a first try needs none.
        turn.add("b", tried("make one"));
        turn.add("c", run("make one"));
        assert_eq!(turn.look(), None);
        put(&turn.file("answer-2"), "{\"request\":2,\"allow\":true}\n");
        assert_eq!(turn.look(), allowed("b"));
        assert_eq!(turn.look(), allowed("c"));
        // What the agent took back is not allowed when it comes as a first try.
        turn.add("d", tried("make two"));
        assert_eq!(turn.look(), None);
        turn.withdraw("d");
        turn.add("e", run("make two"));
        assert_eq!(turn.look(), None);
        assert!(!turn.file("answer-5").exists());
    }

    #[test]
    fn what_waited_behind_the_same_question_is_theirs_too() {
        let mut turn = Alone::new();
        let window = turn.window();
        turn.add("a", run("make one"));
        turn.add("b", run("make one"));
        assert_eq!(turn.look(), None);
        turn.withdraw("a");
        turn.keep(1);
        drop(window);
        assert_eq!(turn.look(), None);
        assert!(!turn.file("answer-2").exists());
    }

    #[test]
    fn a_window_that_came_and_left_between_two_looks_has_shown_the_question() {
        let mut turn = Alone::new();
        turn.keep(0);
        turn.add("a", run("make one"));
        let asked = turn.asked.look(&turn.folder, &mut Vec::new());
        assert!(asked.unwrap().is_none());
        drop(turn.window());
        turn.keep(1);
        turn.withdraw("a");
        turn.add("b", run("make one"));
        assert_eq!(turn.look(), None);
        assert!(!turn.file("answer-2").exists());
    }

    #[test]
    fn the_same_is_what_would_be_done_the_same_way_in_the_same_place() {
        let part = json!({"type": "desktop.review", "kind": "run", "part": "make one",
            "omitted": 7, "folder": "/made/up"});
        let changed = |mut event: Value, field: &str, value: Value| {
            event[field] = value;
            event
        };
        let one = run("make one");
        for (first, again, same) in [
            (&one, changed(one.clone(), "id", json!(2)), true),
            (&one, changed(one.clone(), "why", json!("Later")), true),
            (&one, changed(one.clone(), "title", json!("Again")), true),
            (
                &one,
                changed(one.clone(), "actor", json!({"id": "h"})),
                true,
            ),
            (&one, changed(one.clone(), "note", json!(true)), true),
            (&one, run("make two"), false),
            (&one, changed(one.clone(), "kind", json!("edit")), false),
            (
                &one,
                changed(one.clone(), "folder", json!("/made/up/in")),
                false,
            ),
            (&one, changed(one.clone(), "places", json!(["/x"])), false),
            (&one, part.clone(), false),
            (&part, part.clone(), true),
            (&part, changed(part.clone(), "omitted", json!(8)), false),
        ] {
            let mut turn = Alone::new();
            let window = turn.window();
            turn.add("a", first.clone());
            assert_eq!(turn.look(), None);
            turn.withdraw("a");
            turn.keep(1);
            drop(window);
            turn.add("b", again.clone());
            let expected = if same { None } else { allowed("b") };
            assert_eq!(turn.look(), expected, "{first} {again}");
        }
    }

    // Desktop's tests read the same examples.
    #[test]
    fn the_order_of_the_places_makes_no_new_request() {
        let examples = include_str!("../../tests/fixtures/agent-same.json");
        let examples: Value = serde_json::from_str(examples).unwrap();
        for (kind, same) in [("same", true), ("others", false)] {
            for again in examples[kind].as_array().unwrap() {
                let mut turn = Alone::new();
                let window = turn.window();
                turn.add("a", examples["same"][0].clone());
                assert_eq!(turn.look(), None);
                turn.withdraw("a");
                turn.keep(1);
                drop(window);
                turn.add("b", again.clone());
                let expected = if same { None } else { allowed("b") };
                assert_eq!(turn.look(), expected, "{again}");
            }
        }
    }

    fn words(line: &str) -> Option<Decision> {
        let one = Choices {
            options: 2,
            many: false,
            free: true,
        };
        let many = Choices {
            options: 3,
            many: true,
            free: false,
        };
        let line = format!("{line}\n");
        read(
            line.as_bytes(),
            7,
            &Wants::Words(vec![one, many]),
            Mode::Review,
        )
    }

    #[test]
    fn an_answer_in_words_is_taken_only_in_its_exact_form() {
        let reply = |options: &[usize], text: Option<&str>| Reply {
            options: options.to_vec(),
            text: text.map(str::to_owned),
        };
        assert_eq!(
            words(
                r#"{"request":7,"answers":[{"options":[1],"text":"a\nb"},{"options":[2,0],"text":""}]}"#
            ),
            Some(Decision::Reply(Some(vec![
                reply(&[1], Some("a\nb")),
                reply(&[2, 0], None)
            ])))
        );
        assert_eq!(
            words(r#"{"request":7,"answers":[{"options":[],"text":"mine"},{"options":[1]}]}"#),
            Some(Decision::Reply(Some(vec![
                reply(&[], Some("mine")),
                reply(&[1], None)
            ])))
        );
        assert_eq!(
            words(r#"{"request":7,"allow":false}"#),
            Some(Decision::Reply(None))
        );
        for damaged in [
            // Another number, a yes, words with a refusal, something more.
            r#"{"request":8,"answers":[{"options":[0]},{"options":[0]}]}"#,
            r#"{"request":7,"allow":true}"#,
            r#"{"request":7,"allow":false,"note":"no"}"#,
            r#"{"request":7,"answers":[{"options":[0]},{"options":[0]}],"allow":true}"#,
            r#"{"request":7,"answers":[{"options":[0],"more":1},{"options":[0]}]}"#,
            r#"{"request":7,"request":7,"answers":[{"options":[0]},{"options":[0]}]}"#,
            // Too few, no such option, twice the same, two where one can be.
            r#"{"request":7,"answers":[{"options":[0]}]}"#,
            r#"{"request":7,"answers":[{"options":[2]},{"options":[0]}]}"#,
            r#"{"request":7,"answers":[{"options":[0]},{"options":[0,0]}]}"#,
            r#"{"request":7,"answers":[{"options":[0,1]},{"options":[0]}]}"#,
            r#"{"request":7,"answers":[{"options":[-1]},{"options":[0]}]}"#,
            r#"{"request":7,"answers":[{"options":["0"]},{"options":[0]}]}"#,
            // Nothing said, words where none are wanted, hidden letters.
            r#"{"request":7,"answers":[{"options":[]},{"options":[0]}]}"#,
            r#"{"request":7,"answers":[{"options":[0]},{"options":[0],"text":"x"}]}"#,
            "{\"request\":7,\"answers\":[{\"options\":[0],\"text\":\"a\u{200b}b\"},{\"options\":[0]}]}",
            "",
            "yes",
        ] {
            assert_eq!(words(damaged), None, "{damaged}");
        }
        let long = "x".repeat(WORDS + 1);
        let long = format!(
            r#"{{"request":7,"answers":[{{"options":[],"text":"{long}"}},{{"options":[0]}}]}}"#
        );
        assert_eq!(words(&long), None);
    }

    #[test]
    fn a_yes_counts_only_for_what_was_shown_whole() {
        let yes = b"{\"request\":7,\"allow\":true}\n";
        let ask = |whole, mode| read(yes, 7, &Wants::Yes { whole }, mode);
        assert_eq!(ask(true, Mode::Review), Some(Decision::Allow));
        assert_eq!(ask(false, Mode::Review), None);
        // A turn that works without asking was allowed what nobody reads.
        assert_eq!(ask(false, Mode::Alone), Some(Decision::Allow));
        let whole = Wants::Yes { whole: true };
        assert_eq!(read(yes, 8, &whole, Mode::Review), None);
        assert_eq!(
            read(b"{\"request\":7,\"allow\":true}", 7, &whole, Mode::Review),
            None
        );
        assert_eq!(
            read(
                b"{\"request\":7,\"allow\":false,\"note\":\"Use make\"}\n",
                7,
                &whole,
                Mode::Review
            ),
            Some(Decision::Decline(Some("Use make".into())))
        );
    }
}
