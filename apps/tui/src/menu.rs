//! The commands beside a draft, and running one.

use axio_term::{KeyCode, Notice, Outcome, Work};

use super::backend::{Backend, SETUP_HELP};
use super::commands::{self, Name, Spec};
use super::pickers::Picker;
use super::{Session, jobs, palette, status, undo};

/// The rows of a window that a command's output cannot have: its title, the
/// editor and the lines around it.
const FRAME: usize = 8;

/// The command menu's state beside a draft that starts with `/`.
#[derive(Default)]
pub(super) struct Menu {
    /// The highlighted command.
    pub(super) picked: usize,
    /// The draft the highlight was chosen for; another starts it over.
    draft: String,
    /// Esc hid the menu until the draft no longer starts with `/`.
    hidden: bool,
}

impl Session {
    /// The commands the menu lists beside the draft, or `None` while it is
    /// closed: no command is being typed, Esc hid it, nothing matches, or a
    /// picker or question is open.
    pub(super) fn menu(&self) -> Option<Vec<&'static Spec>> {
        if self.menu.hidden || self.picker.is_some() || self.approval.is_some() {
            return None;
        }
        commands::menu(self.control.editor().text()).filter(|specs| !specs.is_empty())
    }

    /// Opens or closes the menu for the draft as it is now, and starts the
    /// highlight over when the draft changed. A command menu wins over a
    /// file mention.
    pub(super) fn refresh_menu(&mut self) {
        let draft = self.control.editor().text();
        if !draft.starts_with('/') {
            self.menu.hidden = false;
        }
        if draft != self.menu.draft {
            self.menu.draft = draft.to_owned();
            self.menu.picked = 0;
        }
        if self.picker.is_some() || self.approval.is_some() {
            self.control.set_menu(false);
            return;
        }
        let query = self.mention_token().map(|token| token.query.into_owned());
        // Editors and other processes can change the workspace between
        // visits. Refresh once per opening, never for each typed letter.
        if self.mentions.sync(query.as_deref()) {
            self.index_stale = true;
        }
        let files = self.menu().is_none() && !self.mentions.hidden && query.is_some();
        self.control.set_menu(self.menu().is_some() || files);
    }

    /// Moves through the menu, completes the highlighted command with
    /// Tab, runs it with Enter, or hides the menu with Esc.
    pub(super) fn menu_key(&mut self, code: KeyCode) {
        if self.menu().is_none() {
            self.mention_key(code);
            return;
        }
        let Some(specs) = self.menu() else {
            return;
        };
        let picked = self.menu.picked.min(specs.len() - 1);
        if let Some(next) = palette::navigate(picked, specs.len(), code) {
            self.menu.picked = next;
            return;
        }
        let spec = specs[picked];
        match code {
            KeyCode::Escape => self.menu.hidden = true,
            KeyCode::Tab => {
                let completed = match spec.args {
                    "" => spec.word.to_owned(),
                    _ => format!("{} ", spec.word),
                };
                let editor = self.control.editor_mut();
                if editor.text() != completed || editor.cursor() != completed.len() {
                    editor.set_text(&completed);
                }
            }
            KeyCode::Enter => {
                let typed = self.control.editor_mut().take();
                // Only a deliberately typed /undo can restore files immediately.
                let text = if spec.name == Name::Undo && typed != spec.word {
                    "/undo list".to_owned()
                } else {
                    spec.word.to_owned()
                };
                if self.control.work() == Work::Idle {
                    self.submit(text);
                } else {
                    self.busy(text, false);
                }
            }
            _ => {}
        }
    }

    /// Runs a command with what followed it, `rest`, from the draft `text`.
    pub(super) fn dispatch(&mut self, spec: &'static Spec, rest: &str, text: &str) {
        if spec.args.is_empty() && !rest.is_empty() {
            let why = format!("{} takes nothing after it.", spec.word);
            self.refuse(text, Notice::Failure, &why);
            return;
        }
        match spec.name {
            Name::Settings | Name::Appearance | Name::Layout | Name::Theme | Name::Keybindings => {
                let previous = self.design.layout;
                self.choose_design(spec.name, rest, text);
                self.layout_changed(previous);
                self.transcript
                    .presentation(self.design.appearance(), self.design.spacing == "compact");
            }
            Name::Inspect => self.open_workspace(),
            Name::Palette => {
                self.picker = Some(Picker::Palette(palette::Palette::default()));
                self.control.open_picker();
            }
            Name::Activity => match rest {
                "grouped" | "each" => {
                    self.design.activity = if rest == "grouped" { "grouped" } else { "each" };
                    self.transcript
                        .notice(Notice::Info, &format!("Activity set to {rest}."));
                }
                _ => self.refuse(
                    text,
                    Notice::Info,
                    "Use /activity grouped or /activity each.",
                ),
            },
            Name::Copy if rest == "code" => match self.answer.blocks() {
                Ok(blocks) => {
                    self.picker = Some(Picker::Copy { blocks, picked: 0 });
                    self.control.open_picker();
                }
                Err(why) => {
                    self.transcript.notice(Notice::Failure, why);
                }
            },
            Name::Copy => self.copy_reply(rest),
            Name::Composer => {
                self.design.frame = match rest {
                    "bare" => "bare",
                    "rules" => "rules",
                    "box" => "box",
                    "band" => "band",
                    "" => {
                        self.transcript
                            .notice(Notice::Info, "Choose /composer bare, rules, box or band.");
                        return;
                    }
                    _ => {
                        self.refuse(
                            text,
                            Notice::Failure,
                            "Use /composer bare, rules, box or band.",
                        );
                        return;
                    }
                };
                self.transcript
                    .notice(Notice::Info, &format!("Composer set to {rest}."));
            }
            Name::Help => self.show_help(),
            Name::Model | Name::Provider => {
                self.model_command(rest, text, spec.name == Name::Provider)
            }
            Name::New => self.new_session(),
            Name::Compact if self.prompts.is_empty() => {
                self.transcript
                    .notice(Notice::Info, "Nothing to compact yet.");
            }
            Name::Compact => self.turn(text.to_owned(), Some(rest.to_owned())),
            Name::Reasoning => self.reason(text, rest),
            Name::Resume => self.open_sessions(rest),
            Name::Branch => self.open_branches(),
            Name::Undo => {
                if rest.is_empty() {
                    self.undo_command(undo::Request::Latest);
                } else if rest == "list" {
                    self.undo_command(undo::Request::List);
                } else if let Ok(n) = rest.parse::<usize>()
                    && n > 0
                {
                    self.undo_command(undo::Request::Review(n));
                } else {
                    self.refuse(
                        text,
                        Notice::Failure,
                        "Use /undo, /undo list or /undo N with a positive number. 1 is the latest change set.",
                    );
                }
            }
            Name::Permissions => self.show_permissions(),
            Name::Config => {
                let id = self.transcript.output("Configuration");
                let lines = axio_settings::text::effective(&self.settings);
                self.transcript.append(id, &lines.join("\n"));
                self.transcript
                    .append(id, &format!("\nProject trust: {}", self.start.trust_label));
                self.transcript.finish(id, Outcome::Done);
            }
            Name::Status => match rest {
                "" => self.show_status(),
                "fields" if self.control.work() == Work::Idle => {
                    self.picker = Some(Picker::StatusFields(status::Editor::new(
                        status::Fields::for_design(self.design),
                    )));
                    self.control.open_picker();
                }
                "fields" => self.refuse(
                    text,
                    Notice::Info,
                    "Wait for the turn to end before editing status fields.",
                ),
                _ => self.refuse(text, Notice::Failure, "Use /status or /status fields."),
            },
            Name::Usage => self.show_usage(),
            Name::Stop if self.turn.is_some() => self.stop_turn(),
            Name::Stop => {
                self.transcript.notice(Notice::Info, "No turn is running.");
            }
            Name::Jobs => {
                if let Some(view) = jobs::View::open(&self.monitor) {
                    self.picker = Some(Picker::Jobs(view));
                    self.control.open_picker();
                } else {
                    self.transcript
                        .notice(Notice::Info, "No background commands.");
                }
            }
            Name::Tasks => {
                if let Some(title) = self.tasks.progress() {
                    let id = self.transcript.output(&title);
                    for line in self.tasks.lines() {
                        self.transcript.append(id, &format!("{line}\n"));
                    }
                    self.transcript.finish(id, Outcome::Done);
                } else {
                    self.transcript
                        .notice(Notice::Info, "No tasks in this session.");
                }
            }
            Name::Queue => self.queue_command(rest, text),
            Name::Exit => self.closing = true,
        }
    }

    /// The cells that a line of command output has.
    pub(super) fn output_cols(&self) -> usize {
        usize::from(self.inline.size().cols).saturating_sub(2)
    }

    /// Lists the commands in the transcript.
    fn show_help(&mut self) {
        let id = self.transcript.output("Commands");
        let mut rows = usize::from(self.inline.size().rows).saturating_sub(FRAME);
        if matches!(self.backend, Backend::None) {
            rows = rows.saturating_sub(SETUP_HELP.lines().count() + 1);
            self.transcript
                .append(id, &crate::launcher::hint(SETUP_HELP));
            self.transcript.append(id, "\n\n");
        }
        let help = commands::help_within(self.output_cols(), rows);
        self.transcript.append(id, &help);
        self.transcript.finish(id, Outcome::Done);
    }
}
