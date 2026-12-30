//! How a turn reads in the chat, in Activity and beside its files.
use super::*;

impl Page {
    // The engine sends only plain web addresses. The host is what the user
    // goes by, so anything else is left out here too.
    pub(super) fn parse(v: &Value) -> Option<Self> {
        let url = v["url"].as_str()?;
        let rest = (url.strip_prefix("https://")).or_else(|| url.strip_prefix("http://"))?;
        let host = rest.split(['/', '?', '#']).next()?;
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ':');
        if !host.starts_with(|c: char| c.is_ascii_alphanumeric())
            || !host.chars().all(plain)
            || !url.chars().all(|c| c.is_ascii_graphic())
        {
            return None;
        }
        Some(Self {
            url: url.into(),
            title: one_line(v["title"].as_str().unwrap_or_default(), 100),
            host: host.strip_prefix("www.").unwrap_or(host).into(),
        })
    }
}

impl Step {
    /// How many pages a web search shows by itself.
    pub const PAGES: usize = 3;

    /// Whether a web search lists all of its pages.
    pub fn listed(&self) -> bool {
        self.flipped && self.pages.len() > Self::PAGES
    }
    pub fn searched(&self) -> bool {
        matches!(self.name, "Find files" | "Search files")
    }
    // A read or a search that ended well, which says little on its own.
    fn quiet(&self) -> bool {
        self.result == "Done" && (self.name == "Read file" || self.searched())
    }
    /// Whether the output is on screen. By itself only that of a step which
    /// did not end as Done is.
    pub fn open(&self) -> bool {
        !self.output.is_empty()
            && (self.result != "Done") != self.flipped
            && self.helper.as_ref().is_none_or(|helper| helper.open)
    }
}

// Every change on screen hashes every step. An output can be long and comes
// once, together with the result, so its length stands for it.
impl std::hash::Hash for Step {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (self.name, &self.target, &self.file, self.id).hash(state);
        (self.result, self.output.len(), self.all).hash(state);
        (self.folded, self.flipped, self.unasked).hash(state);
        self.pages.len().hash(state);
        (&self.title, &self.outside, &self.helper).hash(state);
    }
}

impl Answer {
    /// The turn's text and steps in the order they arrived. The engine's item
    /// ids increase in that order. Text that no message holds comes last.
    pub fn pieces(&self) -> Vec<Piece<'_>> {
        let held = self.said.last().map_or(0, |(_, text)| text.end);
        let rest = (Some(u64::MAX), held..self.text.len());
        let mut out = Vec::new();
        let mut placed = 0;
        let mut unlisted = self.unlisted.first();
        let words = self.other.iter().flat_map(|other| &other.words);
        let words = words.filter(|word| !word.text.is_empty());
        let words = words.map(|word| (word.after, Piece::Word(word)));
        let notes = self.news.notes.iter();
        let notes = notes.map(|note| (note.after, Piece::Note(note)));
        // Only another agent has words, and only Axio's own engine notes.
        let mut between = words.chain(notes).peekable();
        for (id, text) in self.said.iter().chain([&rest]) {
            while let Some((after, piece)) = between.next_if(|(after, _)| Some(*after) < *id) {
                let from = placed;
                placed += self.tools[from..].partition_point(|step| step.id <= after);
                if from < placed {
                    out.push(Piece::Steps(from..placed));
                }
                // That line stands already, and what comes now goes below it.
                if unlisted.is_some_and(|first| *first <= after) {
                    unlisted = None;
                    out.push(Piece::Unlisted(self.unlisted.len()));
                }
                out.push(piece);
            }
            let from = placed;
            placed += self.tools[from..].partition_point(|step| Some(step.id) < *id);
            if from < placed {
                out.push(Piece::Steps(from..placed));
            }
            if unlisted.is_some_and(|first| Some(*first) < *id) {
                unlisted = None;
                out.push(Piece::Unlisted(self.unlisted.len()));
            }
            if !text.is_empty() {
                out.push(Piece::Text(&self.text[text.clone()]));
            }
        }
        out
    }

    /// How many steps `tools` leaves out.
    pub fn unlisted(&self) -> usize {
        self.unlisted.len()
    }

    // The ranges of `tools` with no text between their steps.
    pub(super) fn runs(&self) -> Vec<Range<usize>> {
        self.pieces()
            .into_iter()
            .filter_map(|piece| match piece {
                Piece::Steps(steps) => Some(steps),
                _ => None,
            })
            .collect()
    }

    // Gives each long run of finished reads and searches one line.
    fn fold(&mut self) {
        if self.tools.len() <= FEW {
            return;
        }
        for steps in self.runs() {
            let quiet = |step: &Step| step.quiet() && step.helper.is_none();
            for run in self.tools[steps].chunk_by_mut(|a, b| quiet(a) && quiet(b)) {
                if run.len() > FEW {
                    run.iter_mut().for_each(|step| step.folded = true);
                }
            }
        }
    }

    /// Shows all of the output of step `id`, or its two ends again. False if
    /// nothing is left out.
    pub fn widen(&mut self, id: u64) -> bool {
        let step = self.tools.iter_mut().find(|step| step.id == id);
        let Some(step) = step.filter(|step| step.gap.is_some()) else {
            return false;
        };
        step.all = !step.all;
        true
    }

    /// Shows or hides what is behind the link of step `id`: the steps folded
    /// into its line, or its output. False without such a link.
    pub fn toggle(&mut self, id: u64) -> bool {
        let Some(at) = self.tools.iter().position(|step| step.id == id) else {
            return false;
        };
        let end = self.runs().into_iter().find(|steps| steps.contains(&at));
        let steps = &mut self.tools[at..end.map_or(at + 1, |steps| steps.end)];
        if steps[0].folded {
            let count = steps.iter().take_while(|step| step.folded).count();
            let open = steps[..count].iter().any(|step| step.flipped);
            steps[..count].iter_mut().for_each(|s| s.flipped = !open);
        } else if steps[0].output.is_empty() && steps[0].pages.len() <= Step::PAGES {
            return false;
        } else {
            steps[0].flipped = !steps[0].flipped;
        }
        true
    }
}

fn elapsed(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

impl Agent {
    pub fn turn_files(&self) -> Option<crate::turn_files::Target> {
        if self.latest_id == 0 || self.running() {
            return None;
        }
        let last = self.history.last()?;
        Some(crate::turn_files::Target {
            run: self.latest_id,
            root: last.root.clone(),
            session: last.session.clone()?,
            receipt: last.receipt.clone()?,
        })
    }

    pub fn forget_turn_files(&mut self) {
        self.turn_review = None;
        if let Some(answer) = self.history.last_mut() {
            answer.receipt = None;
        }
    }

    /// Grows with each step of the latest turn that may have changed a file.
    pub fn writes(&self) -> usize {
        self.history.last().map_or(0, |answer| answer.writes)
    }

    pub fn changes_link(&self) -> Option<String> {
        if self.latest_id == 0 || self.running() {
            return None;
        }
        self.history
            .last()?
            .tools
            .iter()
            .any(|step| step.name == "File change" && step.result == "Done")
            .then(|| format!("axio:changes/{}", self.latest_id))
    }

    /// Folds what the turns looked at, once nobody reads there.
    pub fn fold(&mut self) {
        self.history.iter_mut().for_each(Answer::fold);
    }

    pub fn elapsed(&self) -> String {
        elapsed(self.elapsed_seconds)
    }

    pub fn reply_time(&self) -> String {
        self.starting()
            .map_or_else(|| self.elapsed(), |s| format!("{s} s"))
    }

    // Let a short gap between words pass. The header is already in view
    // before the first words or steps, and a specific wait takes priority.
    pub fn thinking_below(&self) -> bool {
        self.target().is_some()
            && self.elapsed_seconds.saturating_sub(self.last_update) >= 2
            && self.asks().is_none()
            && self.held().is_none()
            && !self.unreadable()
            && !self.failing()
            && self.silent().is_none()
            && self.history.last().is_some_and(|a| {
                matches!(a.status, "Responding" | "Thinking")
                    && (!a.text.is_empty() || !a.tools.is_empty())
                    && a.tools.iter().all(|step| !step.result.is_empty())
                    // The process can stay alive to deliver its final receipt.
                    && a.ended.is_none()
                    && a.outcome.is_none()
                    && a.notice.is_empty()
                    && a.other.as_ref().is_none_or(|o| o.waits.is_empty())
            })
    }

    /// What the latest turn is doing or how it failed, and its time.
    pub fn activity(&self) -> String {
        self.facts(true).join(" · ")
    }

    /// The same in parts, with or without the time. The word for its state
    /// stands beside this, so it is not repeated here.
    pub fn facts(&self, time: bool) -> Vec<String> {
        let mut parts = Vec::new();
        let Some(last) = self.history.last() else {
            return parts;
        };
        let works =
            self.running() && self.asks().is_none() && !self.unreadable() && !self.failing();
        if works || matches!(last.label(), "Failed" | "Unknown") {
            parts.push(last.state().to_owned());
        }
        if works && self.held().is_some() {
            parts.push("waits before its next change".into());
        } else if last.notice == UNSETTLED {
            parts.push("an action may have partly run".into());
        }
        if time {
            parts.push(self.elapsed());
        }
        let quiet = self.elapsed_seconds.saturating_sub(self.last_update);
        if works && quiet >= 15 {
            parts.push(format!("quiet {}", elapsed(quiet)));
        }
        parts
    }

    /// Whether Axio cannot read the latest turn, whatever its engine does.
    pub fn unreadable(&self) -> bool {
        match &self.flight {
            Some(flight) => flight.error == Some(UNREADABLE),
            None => self.history.last().is_some_and(|a| a.status == UNREADABLE),
        }
    }

    /// Whether the turn has failed although its engine is not gone yet.
    pub fn failing(&self) -> bool {
        let Some(flight) = self.flight.as_ref().filter(|f| f.stopped.is_none()) else {
            return false;
        };
        let failed = |a: &Answer| a.outcome == Some("Turn failed");
        flight.error.is_some_and(|error| error != UNREADABLE)
            || self.history.last().is_some_and(failed)
    }

    pub fn running(&self) -> bool {
        self.flight.is_some()
    }

    /// Whether the engine said that the newest turn began. A program that runs
    /// has not said so yet, and then this is `None`.
    pub fn began(&self) -> Option<bool> {
        let said = self.history.last().is_some_and(|a| a.session.is_some());
        (said || !self.running()).then_some(said)
    }

    /// Whether somebody asked the latest turn to stop, even if it completed
    /// first.
    pub fn stopped(&self) -> bool {
        self.history.last().is_some_and(|answer| answer.stopped)
    }

    /// Whether the latest turn had asked `request`, or without one had ended,
    /// before this window followed it.
    pub fn stood(&self, request: Option<u64>) -> bool {
        request.map_or(self.stood.ended, |n| n <= self.stood.request)
    }

    pub fn pending_prompt(&self) -> Option<&str> {
        let answer = self.history.last()?;
        (answer.session.is_none() && (self.running() || answer.status == "Could not start"))
            .then_some(answer.prompt.as_str())
    }
}
