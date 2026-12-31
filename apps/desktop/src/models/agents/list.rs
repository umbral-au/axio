//! The list of who can work in a chat: Axio's own models, and below them each
//! agent that the user installed, with its state and what to do about it.
use super::*;
use crate::Command;
use crate::choice::{Catalogue, Choice, Pick};
use crate::models::list::{
    CHOOSE, FIELD, NOTE, NOTHING, entry, mark, own as own_models, sift, unlisted,
};
use crate::ui::{column, muted, row};
use gpui::{Div, FontWeight, ParentElement as _, Role};
use picker::{Entry, List, Look, Picker, Place, Rows, list::Fill};
use std::{borrow::Cow, sync::Arc};
use theme::{STATUS_WARNING_FG, TEXT_MUTED, type_size};

const CHECKING: &str = "Checking…";
const OWN_DEFAULT: &str = "Its own default";
const TRY: &str = "Try it anyway";
const CHECK: &str = "Check again";

/// Axio's own models, or why they could not be listed.
type Models = Result<Arc<Catalogue>, &'static str>;

/// A line above a group of rows, which nobody can choose.
pub(crate) struct Head {
    /// Whose rows these are. Two agents can have one name.
    id: String,
    pub name: String,
    pub state: String,
    /// Whether the state keeps the group from being used.
    blocks: bool,
    note: Option<String>,
}

pub(crate) struct Everyone {
    models: Models,
    pub heads: Vec<Head>,
    /// Behind it only a model that the user typed.
    listed: usize,
    /// For each row, the place of its head in `heads` and what it does.
    does: Vec<(usize, Does)>,
    /// The row that was selected is gone, so Return waits for a new choice.
    lost: bool,
    kept: Option<Choice>,
}

/// What a row does, by which it is found again in a later list.
#[derive(Clone, PartialEq)]
enum Does {
    Model(Option<String>),
    /// Signs in for the models of a ChatGPT plan.
    Plan,
    Agent,
    Try,
    SignIn,
    Check,
}

impl Does {
    fn own(entry: &Entry) -> Self {
        match &entry.command {
            Command::Models(crate::models::Command::Choose(Pick::Model(_, spec))) => {
                Self::Model(spec.clone())
            }
            _ => Self::Plan,
        }
    }
}

impl List for Everyone {
    fn title(&self, _: &Axio) -> Cow<'static, str> {
        "Agent and model for this chat".into()
    }
    fn field(&self) -> (i32, &'static str) {
        FIELD
    }
    fn count(&self, rows: &Rows, app: &Axio) -> Option<Cow<'static, str>> {
        // Without a row there can still be lines that say why.
        let quiet = rows.matches.is_empty() && app.field.text().trim().is_empty();
        (quiet || self.no_selection(rows)).then_some("".into())
    }
    fn nothing(&self, _: &Rows, app: &Axio) -> &'static str {
        if app.field.text().trim().is_empty() {
            return "";
        }
        NOTHING
    }
    fn fill(&self) -> Option<Fill> {
        Some(|app, _, _| {
            let typed = app.field.text();
            if let Some((list, rows)) = app.picker.as_mut().and_then(|p| p.shown_mut::<Self>()) {
                list.search(rows, &typed);
            }
        })
    }
    fn returns(&self) -> Option<&'static str> {
        CHOOSE
    }
    // The label names the agent for a screen reader. On screen the line above
    // does.
    fn look<'a>(&self, entry: &'a Entry) -> Look<'a> {
        let short = |words: &&str| {
            let rest = entry.label.strip_prefix(*words);
            rest.is_some_and(|rest| rest.starts_with(", "))
        };
        let title = [OWN_DEFAULT, TRY, CHECK].into_iter().find(short);
        Look {
            folder: "",
            title: title.unwrap_or(&entry.label),
            hint: entry.hint.as_str().into(),
        }
    }
    fn above(&self, rows: &Rows, place: usize) -> Option<Div> {
        let heads = self.heads_above(rows, place);
        (!heads.is_empty()).then(|| {
            column()
                .flex_shrink_0()
                .children(heads.iter().map(Head::draw))
        })
    }
    fn height(&self) -> f32 {
        560.
    }
    fn add(&self, place: Place, to: Div, app: &Axio, _: &mut Context<Axio>) -> Div {
        match place {
            Place::Note if self.kept.is_some() => {
                let takes = match app.project().chat().draft_words() {
                    "" => String::new(),
                    draft => format!(" and takes {draft} along"),
                };
                to.child(muted(format!(
                    "Another agent starts a new chat{takes}. Your conversation and queue stay here."
                )))
            }
            Place::Note => to.child(muted(NOTE)),
            _ => to,
        }
    }
}

impl Head {
    fn element_id(&self) -> String {
        if !self.id.is_empty() {
            return format!("group-agent-{}", self.id);
        }
        if self.name == "Axio" {
            "group-axio"
        } else {
            "group-others"
        }
        .into()
    }

    /// Whose the rows below are, how that stands and what to do about it.
    fn draw(&self) -> Div {
        let note = self.note.clone();
        let mut heard = self.name.clone();
        for part in [Some(&self.state).filter(|s| !s.is_empty()), note.as_ref()] {
            heard.extend(part.map(|part| format!(", {part}")));
        }
        let tone = if self.blocks {
            STATUS_WARNING_FG
        } else {
            TEXT_MUTED
        };
        column().px(px(10.)).pt(px(6.)).pb(px(2.)).child(
            column()
                .id(gpui::SharedString::from(self.element_id()))
                .role(Role::Label)
                .aria_label(heard)
                .child(
                    row()
                        .min_h(type_size(28.))
                        .gap(px(12.))
                        .child(
                            gpui::div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(self.name.clone()),
                        )
                        .child(muted(self.state.clone()).flex_shrink_0().text_color(tone)),
                )
                .children(note.map(muted)),
        )
    }
}

impl Everyone {
    fn no_selection(&self, rows: &Rows) -> bool {
        self.lost && rows.selected >= rows.matches.len()
    }

    fn new(models: Models, choice: &Choice, agents: &Agents, rows: &mut Rows, kept: bool) -> Self {
        let mut list = Self {
            models,
            heads: Vec::new(),
            listed: 0,
            does: Vec::new(),
            lost: false,
            kept: kept.then(|| choice.clone()),
        };
        list.heads.push(Head {
            id: String::new(),
            name: "Axio".into(),
            state: String::new(),
            blocks: false,
            note: list.models.as_ref().err().map(|why| (*why).to_owned()),
        });
        if let Ok(models) = &list.models {
            for entry in own_models(models, choice) {
                list.add_below(rows, Does::own(&entry), entry);
            }
        }
        for found in &agents.found {
            list.add_agent(rows, found, choice, agents);
        }
        let failed = !agents.checking && agents.problem.is_some();
        if failed || agents.checking && agents.found.is_empty() {
            list.heads.push(Head {
                id: String::new(),
                name: "Other agents".into(),
                state: if failed { "Can’t tell" } else { CHECKING }.into(),
                blocks: failed,
                note: agents.problem.filter(|_| failed).map(Into::into),
            });
            if failed {
                list.add_check(rows);
            }
        }
        list.listed = rows.entries.len();
        list
    }

    fn mark_new_chat(&self, entry: &mut Entry) {
        let Some(kept) = &self.kept else { return };
        let picked = match &entry.command {
            Command::Models(crate::models::Command::Choose(Pick::Agent(other))) => Some(&other.id),
            Command::Models(crate::models::Command::Choose(Pick::Model(..))) => None,
            _ => return,
        };
        if kept.agent.as_ref().map(|a| &a.id) != picked {
            let gap = if entry.hint.is_empty() { "" } else { " · " };
            entry.hint = format!("Starts a new chat{gap}{}", entry.hint);
        }
    }

    // Puts a row below the last head, whose name finds it as well.
    fn add_below(&mut self, rows: &mut Rows, does: Does, mut entry: Entry) {
        let Some(head) = self.heads.last() else {
            return;
        };
        self.mark_new_chat(&mut entry);
        entry.searchable = format!("{} {}", entry.searchable, head.name.to_lowercase());
        self.does.push((self.heads.len() - 1, does));
        rows.entries.push(entry);
    }

    // The same words stand below several heads.
    fn named(&self, words: &str) -> String {
        let head = self.heads.last().map_or("", |head| &head.name);
        format!("{words}, {head}")
    }

    fn add_check(&mut self, rows: &mut Rows) {
        let command = Command::Models(crate::models::Command::CheckAgents);
        let entry = Entry::new(self.named(CHECK), "", command);
        self.add_below(rows, Does::Check, entry);
    }

    fn add_agent(&mut self, rows: &mut Rows, found: &Found, choice: &Choice, agents: &Agents) {
        let name = &found.agent.name;
        let checking = agents.checking;
        self.heads.push(Head {
            id: found.agent.id.clone(),
            name: name.clone(),
            state: if checking {
                CHECKING.into()
            } else if agents.problem.is_some() {
                format!("Last seen: {}", found.words())
            } else {
                found.words()
            },
            blocks: !checking && found.state != State::Ready,
            note: found.note(),
        });
        let chosen = choice.agent.as_ref();
        let chosen = chosen.is_some_and(|agent| agent.id == found.agent.id);
        let pick = Pick::Agent(found.agent.clone());
        match found.state {
            State::Ready => {
                let hint = mark(chosen, "Its models appear after the first turn".into());
                let entry = entry(self.named(OWN_DEFAULT), hint, pick);
                return self.add_below(rows, Does::Agent, entry);
            }
            State::CantTell if found.can_try() => {
                let entry = entry(self.named(TRY), mark(chosen, String::new()), pick);
                self.add_below(rows, Does::Try, entry);
            }
            State::NotSignedIn if found.can_sign_in => {
                let label = format!("Sign in with {name}’s own program…");
                let command = crate::models::Command::SignInAgent(found.agent.clone());
                let entry = Entry::new(label, "Opens the terminal", Command::Models(command));
                self.add_below(rows, Does::SignIn, entry);
            }
            State::NotSignedIn
            | State::NotInstalled
            | State::InsideProject
            | State::Launcher
            | State::TooOld
            | State::CantTell => {}
        }
        self.add_check(rows);
    }

    // Offers an explicit id that Axio's models lack as the last row.
    fn search(&mut self, rows: &mut Rows, typed: &str) {
        if let Ok(models) = &self.models {
            let before = rows.entries.len();
            rows.entries.truncate(self.listed);
            self.does.truncate(self.listed);
            if let Some(mut entry) = unlisted(models, typed) {
                self.mark_new_chat(&mut entry);
                self.does.push((0, Does::own(&entry)));
                rows.entries.push(entry);
            }
            // Ids that differ only in case can add or drop the row.
            if rows.entries.len() != before {
                rows.query = None;
            }
        }
        if rows.query.as_deref() != Some(&typed.trim().to_lowercase()) {
            self.lost = false;
        }
        // All of them, so that no agent is left out behind many models.
        sift(rows, typed, usize::MAX);
    }

    fn head_of(&self, rows: &Rows, place: usize) -> Option<usize> {
        let row = *rows.matches.get(place)?;
        self.does.get(row).map(|(head, _)| *head)
    }

    /// The heads that stand above the match in this place, or below the last
    /// one. A search shows only those of what it found.
    fn heads_above(&self, rows: &Rows, place: usize) -> &[Head] {
        let before = place
            .checked_sub(1)
            .and_then(|place| self.head_of(rows, place));
        let first = before.map_or(0, |head| head + 1);
        let all = rows.query.as_deref().is_none_or(str::is_empty);
        match self.head_of(rows, place) {
            Some(own) if before == Some(own) => &[],
            Some(own) if all => &self.heads[first.min(own)..=own],
            Some(own) => &self.heads[own..=own],
            None if all => &self.heads[first..],
            None => &[],
        }
    }

    // Shows what is known now. The selection stays on what it was on, wherever
    // that is now.
    fn renew(&mut self, rows: &mut Rows, choice: &Choice, agents: &Agents, typed: &str) {
        // Moving chose again, and so did a new search.
        let lost = self.no_selection(rows);
        let on = |list: &Self, rows: &Rows, place: usize| {
            let (head, does) = list.does.get(*rows.matches.get(place)?)?;
            Some((list.heads[*head].id.clone(), does.clone()))
        };
        let kept = on(self, rows, rows.selected);
        let moved = rows.moved();
        let models = std::mem::replace(&mut self.models, Err(""));
        // A new search asks to scroll to the first result on the next
        // frame. An update must leave the existing scroll handle alone.
        let scroll = std::mem::take(&mut rows.scroll);
        rows.renew();
        *self = Self::new(models, choice, agents, rows, self.kept.is_some());
        self.search(rows, typed);
        rows.scroll = scroll;
        let place =
            (0..rows.matches.len()).find(|&place| kept.is_some() && on(self, rows, place) == kept);
        self.lost = lost || place.is_none() && !rows.matches.is_empty();
        match place {
            Some(place) if moved => rows.keep(place),
            Some(place) => rows.selected = place,
            // No row is there, so nothing is selected.
            None if self.lost => rows.selected = rows.matches.len(),
            None => {}
        }
    }
}

#[cfg(test)]
fn picker(models: Models, choice: &Choice, agents: &Agents) -> Picker {
    for_chat(models, choice, agents, false)
}

fn for_chat(models: Models, choice: &Choice, agents: &Agents, kept: bool) -> Picker {
    let mut rows = Rows::default();
    let mut list = Everyone::new(models, choice, agents, &mut rows, kept);
    list.search(&mut rows, "");
    Picker::with(list, rows)
}

impl Axio {
    pub(crate) fn show_agents(&mut self, models: Models, w: &mut Window, cx: &mut Context<Self>) {
        let choice = &self.project().chat().agent.choice;
        let picker = for_chat(
            models,
            choice,
            &self.agents,
            self.project().chat().keeps_agent(),
        );
        self.show_choice(picker, "", FIELD, w, cx);
    }

    /// Shows what is known of the agents now, if their list is open.
    pub(super) fn renew_agents(&mut self) {
        let typed = self.field.text();
        let choice = self.project().chat().agent.choice.clone();
        if let Some((list, rows)) = self.picker.as_mut().and_then(|p| p.shown_mut::<Everyone>()) {
            list.renew(rows, &choice, &self.agents, &typed);
        }
    }
}

/// The names of the groups in the open list, with the state beside each.
#[cfg(feature = "window-trial")]
pub fn heads(picker: &Picker) -> Vec<(String, String)> {
    let (list, _) = picker.shown::<Everyone>().unwrap();
    let pair = |head: &Head| (head.name.clone(), head.state.clone());
    list.heads.iter().map(pair).collect()
}

#[cfg(test)]
mod tests;
