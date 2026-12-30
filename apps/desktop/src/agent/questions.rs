//! What another agent wants to know, with choices or in the user's words. It
//! approves nothing, and nobody answers it for the user.
use super::other::Helper;
use super::*;
use axio_protocol::{answer::WORDS, token};

/// The most questions at once, and the most choices for one.
const MOST: usize = 4;
pub const CHOICES: usize = 8;
// The turn's process cuts its texts at 16 KiB, and says so with a mark.
const LONG: usize = 16 * 1024 + "…".len();
const SHORT: usize = 500;

pub struct Questions {
    pub request: u64,
    /// Who wants to know, at the start of a sentence.
    pub who: String,
    pub all: Vec<Asked>,
    /// The one on screen.
    pub at: usize,
}

pub struct Asked {
    pub text: String,
    pub options: Vec<Choice>,
    /// Several of the options can be chosen.
    pub many: bool,
    /// Words of the user's own can be given.
    pub free: bool,
    // Keep a draft that needs editing, but never put a key back in the field.
    words: Option<String>,
}

pub struct Choice {
    pub label: String,
    pub detail: String,
    pub chosen: bool,
}

impl Asked {
    fn read(v: &Value) -> Result<Self, ()> {
        let text = |v: &Value| -> Result<String, ()> {
            let text = v.as_str().unwrap_or_default();
            // Only the turn's process could have let more through.
            (text.len() <= LONG)
                .then(|| {
                    let hides = |c| review_text::hidden(c) && !matches!(c, '\n' | '\t');
                    text.replace(hides, "").trim().to_owned()
                })
                .ok_or(())
        };
        let options = v["options"].as_array().map_or(&[][..], Vec::as_slice);
        if options.len() > CHOICES {
            return Err(());
        }
        let options = options.iter().enumerate().map(|(at, option)| {
            let label = one_line(&text(&option["label"])?, LONG);
            Ok(Choice {
                // One without a name can still be told from the others.
                label: if label.is_empty() {
                    format!("Choice {}", at + 1)
                } else {
                    label
                },
                detail: one_line(&text(&option["detail"])?, LONG),
                chosen: false,
            })
        });
        let mut question = text(&v["text"])?;
        if question.is_empty() && v["text"].is_string() {
            question = "This question has no text that Axio can show.".into();
        }
        Ok(Self {
            text: question,
            options: options.collect::<Result<_, ()>>()?,
            many: v["many"] == true,
            free: v["free"] == true,
            words: Some(String::new()),
        })
    }

    // The turn's process applies the same checks to words in an answer.
    fn secret(words: &str) -> bool {
        let mut parts = words.split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_');
        parts.any(token::secret) || token::private_keys(words) != words
    }

    fn invalid(words: &str) -> Option<&'static str> {
        if words.len() > WORDS {
            return Some("Your answer is over 4,096 bytes. Shorten it.");
        }
        if !review_text::visible(words, true) {
            return Some("Your answer has a character that does not show. Remove it.");
        }
        None
    }

    pub fn write(&mut self, words: String) {
        self.words = (!Self::secret(&words)).then_some(words);
    }

    pub fn words(&self) -> &str {
        self.words.as_deref().unwrap_or_default()
    }

    /// Why this cannot be sent yet, or nothing if it can.
    pub fn problem(&self) -> Option<&'static str> {
        let Some(words) = &self.words else {
            return Some("Your answer looks like it holds a key. Axio sends none.");
        };
        if !words.trim().is_empty() {
            return Self::invalid(words.trim());
        }
        (!self.options.iter().any(|option| option.chosen)).then_some(
            match (self.options.is_empty(), self.free) {
                (true, true) => "Write an answer first.",
                (false, true) => "Choose or write an answer first.",
                (false, false) => "Choose an answer first.",
                (true, false) => "Axio can’t show how to answer this.",
            },
        )
    }

    // Only one can be chosen unless the agent takes several.
    fn choose(&mut self, at: usize) {
        if at >= self.options.len() {
            return;
        }
        let many = self.many;
        for (n, option) in self.options.iter_mut().enumerate() {
            if n == at {
                option.chosen = !option.chosen || !many;
            } else if !many {
                option.chosen = false;
            }
        }
    }

    // How the answer reads, in the order of the choices on screen.
    fn told(&self, answer: &Value) -> Option<String> {
        let fields = answer.as_object()?;
        if fields.keys().any(|it| it != "options" && it != "text") {
            return None;
        }
        let options = answer["options"].as_array()?;
        if options.len() > 1 && !self.many {
            return None;
        }
        let mut chosen = [false; CHOICES];
        for option in options {
            let at = usize::try_from(option.as_u64()?).ok()?;
            if at >= self.options.len() || std::mem::replace(&mut chosen[at], true) {
                return None;
            }
        }
        let mut said = Vec::new();
        for (choice, selected) in self.options.iter().zip(chosen) {
            if selected {
                said.push(one_line(&choice.label, SHORT));
            }
        }
        match &answer["text"] {
            Value::Null => {}
            Value::String(words) if words.is_empty() => {}
            Value::String(words)
                if self.free && Self::invalid(words).is_none() && !Self::secret(words) =>
            {
                said.push(words.clone());
            }
            _ => return None,
        }
        (!said.is_empty()).then(|| said.join(", "))
    }

    fn reply(&self) -> Value {
        let options = self.options.iter().enumerate();
        let chosen = options.filter_map(|(at, option)| option.chosen.then_some(at));
        let mut reply = serde_json::json!({ "options": chosen.collect::<Vec<_>>() });
        if !self.words().trim().is_empty() {
            reply["text"] = self.words().trim().into();
        }
        reply
    }
}

impl Questions {
    pub(super) fn read(v: &Value, expected: u64, name: &str) -> Result<Self, ()> {
        let all = v["questions"].as_array().ok_or(())?;
        if v["request"] != expected || !(1..=MOST).contains(&all.len()) {
            return Err(());
        }
        let helper = Helper::read(&v["actor"]).map(|helper| helper.label());
        Ok(Self {
            request: expected,
            who: helper.unwrap_or_else(|| name.into()),
            all: all.iter().map(Asked::read).collect::<Result<_, ()>>()?,
            at: 0,
        })
    }

    #[cfg(test)]
    pub fn sample(choices: usize, free: bool) -> Self {
        let options: Vec<_> = (0..choices)
            .map(|n| serde_json::json!({"label": format!("Table {n}"), "detail": "It is long"}))
            .collect();
        let v = serde_json::json!({"request":1,"questions":[
            {"text":"Which table should stay?","options":options,"free":free}]});
        Self::read(&v, 1, "Harbour").unwrap()
    }

    pub fn now(&self) -> &Asked {
        &self.all[self.at]
    }

    /// Each question with what the user said to it, unless `reply` is no
    /// answer to these.
    pub(super) fn told(&self, reply: &Value) -> Option<String> {
        let refused = serde_json::json!({"request": self.request, "allow": false});
        let answers = if *reply == refused {
            None
        } else {
            let answers = reply["answers"].as_array()?;
            if answers.len() != self.all.len()
                || *reply != serde_json::json!({"request": self.request, "answers": answers})
            {
                return None;
            }
            Some(answers)
        };
        let mut told = Vec::new();
        for (at, asked) in self.all.iter().enumerate() {
            let said = match answers {
                Some(answers) => asked.told(&answers[at])?,
                None => "No answer".into(),
            };
            told.push(format!("{}\n{said}", one_line(&asked.text, SHORT)));
        }
        Some(told.join("\n\n"))
    }

    /// Whether the one on screen is the last.
    pub fn last(&self) -> bool {
        self.at + 1 == self.all.len()
    }

    /// Chooses an option of the question on screen, or takes that back.
    pub fn choose(&mut self, at: usize) {
        self.all[self.at].choose(at);
    }

    /// Goes to the next question once this one has an answer, or back.
    pub fn go(&mut self, next: bool) -> Result<(), &'static str> {
        if !next {
            self.at = self.at.saturating_sub(1);
        } else if let Some(problem) = self.now().problem() {
            return Err(problem);
        } else if !self.last() {
            self.at += 1;
        }
        Ok(())
    }
}

impl Agent {
    /// The questions that wait for the user, with their turn.
    pub fn questions(&self) -> Option<(u64, &Questions)> {
        Some((self.target()?, self.history.last()?.questions.as_ref()?))
    }

    /// The same to fill in, if it is still the one that somebody saw.
    pub fn questions_mut(&mut self, id: u64, request: u64) -> Option<&mut Questions> {
        self.target().filter(|run| *run == id)?;
        let questions = self.history.last_mut()?.questions.as_mut();
        questions.filter(|questions| questions.request == request)
    }

    /// Sends every answer at once, or tells the agent that there is none.
    pub fn reply(&mut self, id: u64, request: u64, send: bool) -> Result<(), &'static str> {
        const GONE: &str = "The agent no longer waits for this. Nothing was sent.";
        let questions = self.questions_mut(id, request).ok_or(GONE)?;
        let reply = if send {
            if !questions.last() {
                return Err(GONE);
            }
            if let Some(at) = questions.all.iter().position(|it| it.problem().is_some()) {
                questions.at = at;
                return Err(questions.now().problem().unwrap_or_default());
            }
            let answers: Vec<_> = questions.all.iter().map(Asked::reply).collect();
            serde_json::json!({"request": request, "answers": answers})
        } else {
            serde_json::json!({"request": request, "allow": false})
        };
        let (Some(flight), Some(answer)) = (&mut self.flight, self.history.last_mut()) else {
            return Err(GONE);
        };
        match flight.run.answer(request, &reply) {
            Ok(counts) => {
                flight.unheard = None;
                answer.keep_reply(&reply, counts);
                answer.see_stop(&flight.run);
                if counts {
                    Ok(())
                } else if !flight.run.stopping() {
                    Err("Axio can’t tell whether your answer arrived.")
                } else {
                    Err("The turn is stopping. Axio can’t tell whether your answer arrived.")
                }
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                answer.see_answer(&flight.run);
                Err(GONE)
            }
            Err(e) => {
                if let (Err(e), Some(flight)) = (self.stop(), &mut self.flight) {
                    return Err(flight.missed(&e, lifetime::UNSENT));
                }
                Err(if !self.flight.as_ref().is_some_and(|f| f.told) {
                    "Axio could not send your answer."
                } else if e.kind() == io::ErrorKind::Interrupted {
                    "This turn has to stop. Nothing was sent."
                } else {
                    "Axio could not send your answer, so it stopped the turn."
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(questions: Value) -> Result<Questions, ()> {
        Questions::read(&json!({"request":1,"questions":questions}), 1, "Harbour")
    }

    #[test]
    fn one_choice_replaces_another_unless_several_can_be_made() {
        let options = json!([{"label":"a"},{"label":"b"}]);
        let mut one = read(json!([{"text":"Which?","options":options,"many":false}])).unwrap();
        let chosen = |it: &Questions| {
            let options = it.now().options.iter();
            options.map(|option| option.chosen).collect::<Vec<_>>()
        };
        one.choose(0);
        one.choose(1);
        assert_eq!(chosen(&one), [false, true]);
        one.choose(1);
        one.choose(7);
        assert_eq!(
            chosen(&one),
            [false, true],
            "a number without a choice counted"
        );
        let mut many = read(json!([{"text":"Which?","options":options,"many":true}])).unwrap();
        many.choose(0);
        many.choose(1);
        assert_eq!(chosen(&many), [true, true]);
        many.choose(0);
        assert_eq!(chosen(&many), [false, true]);
    }

    #[test]
    fn an_answer_can_name_a_path_a_branch_or_a_commit() {
        let mut questions = Questions::sample(0, true);
        let question = &mut questions.all[0];
        for words in [
            "apps/desktop/src/agent/questions.rs",
            "keep-the-long-table-and-remove-the-short-one",
            "0123456789abcdef0123456789abcdef01234567",
        ] {
            question.write(words.into());
            assert_eq!(question.problem(), None, "{words}");
            assert_eq!(question.reply()["text"], words);
            let shown = question.told(&question.reply()).unwrap();
            assert_eq!(shown, words);
        }
    }

    #[test]
    fn another_windows_answer_takes_the_same_text_as_the_process() {
        let question = Questions::sample(1, true);
        for text in [Value::Null, json!(""), json!(" two words ")] {
            let answer = json!({"request":1, "answers":[{"options":[0], "text":text}]});
            let shown = question.told(&answer).unwrap();
            if let Some(words) = text.as_str() {
                assert!(shown.ends_with(words));
            }
        }
        for text in [
            json!(" "),
            json!(1),
            json!("x".repeat(WORDS + 1)),
            json!(format!("sk-{}", "a0".repeat(12))),
        ] {
            let answer = json!({"request":1, "answers":[{"options":[0], "text":text}]});
            assert!(question.told(&answer).is_none());
        }
    }

    #[test]
    fn an_answer_that_needs_an_edit_survives_a_trip_back() {
        let mut form =
            read(json!([{"text":"First?","free":true},{"text":"Next?","free":true}])).unwrap();
        form.all[0].write("yes".into());
        for text in ["need\u{200b}s work".to_owned(), "a ".repeat(WORDS)] {
            form.go(true).unwrap();
            form.all[1].write(text.clone());
            form.go(false).unwrap();
            form.go(true).unwrap();
            assert!(form.now().problem().is_some());
            assert!(form.now().words() == text);
            form.go(false).unwrap();
        }
    }

    #[test]
    fn a_secret_never_comes_back_with_a_question() {
        let mut form = Questions::sample(1, true);
        form.choose(0);
        let asked = &mut form.all[0];
        asked.write("the blue one".into());
        asked.write(format!("sk-{}", "a0".repeat(12)));
        assert!(asked.problem().is_some());
        assert!(asked.words().is_empty());
        assert!(asked.reply().get("text").is_none());
        asked.write("the long one".into());
        assert!(asked.problem().is_none());
        assert_eq!(asked.reply()["text"], "the long one");
    }

    #[test]
    fn an_answer_that_could_not_arrive_is_not_sent() {
        let mut free = read(json!([{"text":"Why?","options":[],"free":true}])).unwrap();
        for (words, fits) in [
            ("", false),
            ("  ", false),
            ("because", true),
            ("two\nlines", true),
            ("hid\u{200b}den", false),
            ("sk-ant-api03-0123456789abcdefghijklmnopqrstuvwxyz", false),
        ] {
            free.all[0].write(words.into());
            assert_eq!(free.now().problem().is_none(), fits, "{words:?}");
        }
        free.all[0].write("x".repeat(WORDS + 1));
        assert!(free.now().problem().is_some());
        free.all[0].write("x ".repeat(WORDS / 2));
        assert!(free.now().problem().is_none());
    }

    #[test]
    fn what_the_agent_wrote_is_cleaned_and_a_frame_that_is_wrong_is_refused() {
        let asked = read(
            json!([{"text":" Which\u{202e}\none? ","options":[{"label":"\u{7}","detail":"x\ny"}]}]),
        )
        .unwrap();
        assert_eq!(asked.now().text, "Which\none?");
        assert_eq!(asked.now().options[0].label, "Choice 1");
        assert_eq!(asked.now().options[0].detail, "x y");
        let options = vec![json!({"label":"a"}); 9];
        assert!(read(json!([{"text":"x","options":options}])).is_err());
        assert!(read(json!(vec![json!({"text":"x"}); 5])).is_err());
        assert!(read(json!([])).is_err() && read(Value::Null).is_err());
        assert!(read(json!([{"text":"x".repeat(LONG + 1)}])).is_err());
    }
}
