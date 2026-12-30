//! What waits for an answer: a call that needs approval, whether to trust
//! the folder's settings and whether to continue a session of another
//! folder.

use std::sync::mpsc::Sender;
use std::time::Instant;

use axio_core::permission::{Rule, Rules};
use axio_engine::{context, provider, session};
use axio_runtime::files::Files;
use axio_runtime::session::Store;
use axio_settings::Standing;
use axio_settings::settings::Settings;
use axio_term::{Event, KeyCode, Notice, Outcome};

use super::backend::{Backend, ready, setup};
use super::pickers::Picker;
use super::resume::continued;
use super::wording::Shade;
use super::worker::Answer;
use super::{Session, diff, permissions};

pub(super) const REASON_BYTES: usize = 2048;

/// What prompts get while the question about another folder is open.
pub(super) const WAITING: &str = "Answer whether to continue the session in this folder first.";

/// An approval, or the trust question, waiting for the user.
pub(super) struct Pending {
    pub(super) reason: Option<Box<axio_term::Editor>>,
    pub(super) diff: Option<diff::View>,
    pub(super) full_diff: Option<axio_runtime::files::ReviewDiff>,
    pub(super) title: String,
    pub(super) rows: Vec<(String, Shade)>,
    pub(super) reply: Reply,
    /// The rules `s` approves for the session, when it is offered.
    pub(super) session: Option<Vec<Rule>>,
    /// The highlighted choice.
    pub(super) picked: Pick,
    /// Whether the inline preview went to the transcript, as it did not fit.
    pub(super) printed: bool,
}

/// A choice of an approval.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Pick {
    Yes,
    /// Yes, and approve the command for the rest of the session.
    Session,
    No,
}

impl Pending {
    pub(super) fn has_diff(&self) -> bool {
        self.full_diff.is_some()
    }

    /// The choices, in the order they are shown.
    pub(super) fn picks(&self) -> &'static [Pick] {
        if self.session.is_some() {
            &[Pick::Yes, Pick::Session, Pick::No]
        } else {
            &[Pick::Yes, Pick::No]
        }
    }

    /// Highlights the choice `step` places after the current one,
    /// wrapping around.
    pub(super) fn step(&mut self, step: isize) {
        let picks = self.picks();
        let at = picks
            .iter()
            .position(|pick| *pick == self.picked)
            .unwrap_or(0);
        let next = (at as isize + step).rem_euclid(picks.len() as isize) as usize;
        self.picked = picks[next];
    }
}

/// Who waits for the answer to a question.
pub(super) enum Reply {
    /// The worker, for a call.
    Call(Sender<Answer>),
    /// A file mention is checked before any request goes to the model.
    Attachment(Sender<Answer>),
    /// This thread, for the trust of the folder's settings.
    Trust,
    /// This thread, for continuing a session recorded in another folder.
    Elsewhere,
}

/// A session from another folder waiting for the user's answer, and the
/// store new sessions go to.
pub(super) struct Waiting {
    pub(super) elsewhere: session::Elsewhere,
    pub(super) store: Store,
}

impl Session {
    pub(super) fn open(
        &mut self,
        title: String,
        rows: Vec<(String, Shade)>,
        session: Option<Vec<Rule>>,
        reply: Reply,
        full_diff: Option<axio_runtime::files::ReviewDiff>,
    ) {
        // A preview that does not fit beside the editor goes to the
        // transcript whole, so all of it can be read before answering.
        let room = self.half().saturating_sub(5);
        let printed = rows.len() > room;
        if printed {
            let id = self.transcript.output(&format!("Proposed: {title}"));
            let text: Vec<&str> = rows.iter().map(|(row, _)| row.as_str()).collect();
            self.transcript.append(id, &text.join("\n"));
            self.transcript.finish(id, Outcome::Done);
        }
        // An approval needs the keys, so a list of details gives way.
        if matches!(self.picker, Some(Picker::Details(_) | Picker::Jobs(_))) {
            self.picker = None;
        }
        self.bell.pending = true;
        self.approval = Some(Pending {
            reason: None,
            diff: None,
            full_diff,
            title,
            rows,
            picked: match reply {
                Reply::Call(_) | Reply::Attachment(_) => Pick::Yes,
                Reply::Trust | Reply::Elsewhere => Pick::No,
            },
            session,
            reply,
            printed,
        });
        self.control.open_prompt(Instant::now());
    }

    // Keep the draft and approval shortcuts out of the reason editor.
    pub(super) fn reason_event(&mut self, event: &Event) -> bool {
        let Some(pending) = &mut self.approval else {
            return false;
        };
        let Some(editor) = &mut pending.reason else {
            return false;
        };
        match event {
            Event::Paste(text) => editor.paste(text),
            Event::Key(key)
                if *key == axio_term::Key::ctrl('c') || *key == axio_term::Key::ctrl('z') =>
            {
                return false;
            }
            Event::Key(key) if *key == axio_term::Key::plain(KeyCode::Escape) => {
                pending.reason = None;
                self.control.open_prompt(Instant::now());
            }
            Event::Key(key) if *key == axio_term::Key::plain(KeyCode::Enter) => {
                let text = editor.expanded();
                let reason = text.trim();
                if !reason.is_empty() && reason.len() <= REASON_BYTES {
                    self.answer(Some(Answer::No(Some(reason.to_owned()))));
                }
            }
            Event::Key(key) => {
                editor.key(*key);
            }
            _ => return false,
        }
        true
    }

    /// Answers the open question with a choice. The session choice first
    /// adds the rules the approval showed, so they hold for every later
    /// call, then answers yes.
    pub(super) fn choose(&mut self, pick: Pick) {
        match pick {
            Pick::Yes => self.answer(Some(Answer::Yes)),
            Pick::No => self.answer(Some(Answer::No(None))),
            Pick::Session => {
                let rules = self
                    .approval
                    .as_ref()
                    .and_then(|pending| pending.session.as_deref());
                if let Some(rules) = rules {
                    self.approved.add(rules);
                    self.answer(Some(Answer::Yes));
                }
            }
        }
    }

    /// Answers the open question; `None` withdraws an approval as the
    /// turn stops, and leaves the trust question for next time.
    pub(super) fn answer(&mut self, answer: Option<Answer>) {
        let pending = self.approval.take();
        self.control.close();
        match pending.map(|pending| pending.reply) {
            Some(Reply::Call(reply) | Reply::Attachment(reply)) => {
                if let Some(answer) = answer {
                    let _ = reply.send(answer);
                }
            }
            Some(Reply::Trust) => self.decide(answer),
            Some(Reply::Elsewhere) => self.relocate(answer),
            None => {}
        }
    }

    /// Asks whether to continue here a session recorded in another
    /// folder, showing both. `No` is highlighted.
    pub(super) fn ask_elsewhere(&mut self) {
        let Some(waiting) = &self.elsewhere else {
            return;
        };
        let elsewhere = &waiting.elsewhere;
        let mut rows = vec![
            ("It was recorded in".to_owned(), Shade::Note),
            (elsewhere.recorded.clone(), Shade::Path),
        ];
        if elsewhere.gone() {
            rows.push(("That folder no longer exists.".into(), Shade::Note));
        }
        rows.push(("This folder is".into(), Shade::Note));
        rows.push((elsewhere.here.clone(), Shade::Path));
        rows.push((
            "Its tools would read, edit and run commands in this folder.".into(),
            Shade::Note,
        ));
        let title = format!("Continue session {} in this folder?", elsewhere.id);
        self.open(title, rows, None, Reply::Elsewhere, None);
    }

    /// Opens the session waiting for an answer when it is yes. Otherwise
    /// nothing is opened or changed, and the session takes no prompts.
    fn relocate(&mut self, answer: Option<Answer>) {
        let Some(waiting) = self.elsewhere.take() else {
            return;
        };
        let Waiting { elsewhere, store } = *waiting;
        if answer != Some(Answer::Yes) {
            let mut closed = format!("Session {} stays closed and unchanged.", elsewhere.id);
            if !elsewhere.gone() {
                closed.push_str(&format!(
                    " To continue it, run {} --session {} in {}.",
                    crate::launcher::name(),
                    elsewhere.id,
                    elsewhere.recorded
                ));
            }
            self.transcript.notice(Notice::Info, &closed);
            self.backend = Backend::Broken(closed);
            return;
        }
        let opened = provider::choose(&self.settings).and_then(|provider| {
            let files = Files::new(&self.start.workspace)
                .map_err(|_| "Could not open the working directory.".to_owned())?;
            let opened = session::open(&elsewhere.store, &elsewhere.id, None)?;
            Ok((provider, files, opened))
        });
        self.backend = match opened {
            Ok((provider, files, opened)) => {
                let log = continued(
                    &mut self.transcript,
                    &mut self.prompts,
                    &mut self.session_id,
                    elsewhere.store,
                    opened,
                    files.root(),
                );
                ready(&self.start, &self.settings, provider, store, files, log)
            }
            Err(problem) => {
                self.transcript.notice(Notice::Failure, &problem);
                Backend::Broken(problem)
            }
        };
        self.welcome();
    }

    /// Asks whether to trust the folder's settings, listing each it sets.
    /// `No` is highlighted.
    pub(super) fn ask_trust(&mut self) {
        let Some(loaded) = &self.trust else {
            return;
        };
        let mut rows = Vec::new();
        if let Some(folder) = &loaded.found.folder {
            rows.push((folder.display().to_string(), Shade::Path));
        }
        let again = match loaded.standing {
            Standing::Changed => Some("These settings changed since you last answered."),
            Standing::Unknown => Some(
                "Your earlier answer did not record which settings it covered, so Axio asks \
                 once more.",
            ),
            _ => None,
        };
        rows.extend(again.map(|line| (line.to_owned(), Shade::Note)));
        for file in loaded
            .found
            .project
            .iter()
            .filter(|file| !file.entries.is_empty())
        {
            rows.push((format!("{} would set", file.name), Shade::Note));
            for entry in &file.entries {
                rows.push((format!("  {} = {}", entry.key, entry.value), Shade::Context));
            }
        }
        // Each short enough to show whole in an 80-column terminal.
        if loaded.narrows() {
            rows.push((
                "Its ask and deny rules already apply. No turns them off.".into(),
                Shade::Note,
            ));
        }
        rows.push((
            "Trusting also lets Axio run Git here, with fsmonitor and filters off.".into(),
            Shade::Note,
        ));
        rows.push((
            "A project can choose the model, and with it the provider and API key, and add \
             ask and deny rules. The answer is kept for this folder until what its settings \
             files would apply changes."
                .into(),
            Shade::Note,
        ));
        self.open(
            "Trust the settings in this folder?".into(),
            rows,
            None,
            Reply::Trust,
            None,
        );
    }

    /// Records the answer to the trust question and sets the session up
    /// again with the settings it leaves: all of the folder's or none.
    /// `None` records and changes nothing, so the folder's rules apply and
    /// the next session asks again.
    fn decide(&mut self, answer: Option<Answer>) {
        let Some(mut loaded) = self.trust.take() else {
            return;
        };
        let Some(answer) = answer else {
            let applies = match loaded.narrows() {
                true => "Only this folder's ask and deny rules apply for now.",
                false => "This folder's settings stay off for now.",
            };
            self.transcript.notice(
                Notice::Info,
                &format!("{applies} Axio asks again next time."),
            );
            if !self.closing {
                self.welcome();
            }
            return;
        };
        let trusted = answer == Answer::Yes;
        let saved = match (&loaded.trust, &loaded.found.folder) {
            (Some(trust), Some(folder)) => {
                trust.set(folder, trusted, &loaded.digest).map_err(|error| {
                    format!(
                        "Could not save the answer in {}: {error}",
                        trust.path().display()
                    )
                })
            }
            _ => Err("Could not save the answer: there is no data folder".into()),
        };
        if let Err(problem) = &saved {
            self.transcript.notice(
                Notice::Failure,
                &format!("{problem}. It holds for this session only."),
            );
        }
        loaded.standing = if trusted {
            Standing::Trusted
        } else {
            Standing::Declined
        };
        self.start.trust_label = axio_settings::text::trust_name(&loaded);
        self.unapplied = permissions::unapplied(&loaded.found.project, loaded.standing);
        if trusted {
            let files: Vec<&str> = loaded
                .found
                .project
                .iter()
                .filter(|file| !file.entries.is_empty())
                .map(|file| file.name.as_str())
                .collect();
            self.transcript.notice(
                Notice::Info,
                &format!("Trusted this folder. Applying {}.", files.join(" and ")),
            );
            self.start.trusted = true;
        } else if let (Ok(()), Some(trust)) = (saved, &loaded.trust) {
            self.transcript.notice(
                Notice::Info,
                &format!(
                    "This folder's settings stay off. To be asked again, remove the folder from \
                     {}.",
                    trust.path().display()
                ),
            );
        }
        self.apply(&loaded.settings());
        // Deny rules also decide which files the index offers.
        self.reindex();
        self.welcome();
    }

    /// Sets the session up again with the settings the trust answer left.
    /// The worker has not started, since the question took every key.
    fn apply(&mut self, settings: &Settings) {
        self.configured_rules = !settings.rules().is_empty();
        self.settings = settings.clone();
        let backend = std::mem::replace(&mut self.backend, Backend::None);
        self.backend = match backend {
            Backend::Ready(mut model) => match provider::choose(settings) {
                Ok(provider) => {
                    model.provider = provider;
                    model.environment = provider::environment(settings);
                    model.rules = Rules::new(settings.rules());
                    model.limits = settings.limits();
                    model.max_steps = settings.max_steps();
                    model.found =
                        context::load(model.files.root(), &self.start.places, model.limits);
                    Backend::Ready(model)
                }
                Err(problem) => {
                    self.transcript.notice(Notice::Failure, &problem);
                    Backend::Broken(problem)
                }
            },
            Backend::None => match setup(
                &self.start,
                settings,
                &mut self.transcript,
                &mut self.prompts,
                &mut self.session_id,
                &mut self.elsewhere,
            ) {
                Ok(backend) => backend,
                Err((_, problem)) => {
                    self.transcript.notice(Notice::Failure, &problem);
                    Backend::Broken(problem)
                }
            },
            other => other,
        };
    }
}
