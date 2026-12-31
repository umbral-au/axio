//! The model and reasoning level of one chat, and what its next turn will
//! use. The bundled CLI lists both from local settings and its bundled
//! catalogue, so choosing never contacts a provider or starts a turn.
use super::agents::{self, Found, Other};
use axio_protocol::{model, provider};
use serde_json::Value;
use std::{path::Path, sync::Arc};

/// The engine's levels, in increasing order.
const LEVELS: [&str; 7] = model::LEVELS;
/// The providers that accept an id their list lacks. ChatGPT and custom
/// endpoints refuse one.
const OPEN: [&str; 3] = [provider::OPENAI, provider::ANTHROPIC, provider::GO];
/// The provider that goes with a ChatGPT plan instead of a key.
const PLAN: &str = provider::CHATGPT;
const MODELS_ARGS: [&str; 2] = ["models", "--json"];
const REASONING_ARGS: [&str; 4] = ["config", "get", "reasoning", "--json"];
const LIST_BYTES: usize = 1024 * 1024;
const BAD: &str = "Axio's model list was not understood.";

/// `None` follows the CLI's settings.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Choice {
    pub model: Option<String>,
    pub reasoning: Option<&'static str>,
    /// Who works in the chat, if not Axio's own agent. The model and level
    /// above are only for that one.
    pub agent: Option<Other>,
}

impl Choice {
    pub fn label(&self) -> String {
        if let Some(agent) = &self.agent {
            return agent.name.clone();
        }
        label(
            self.model.as_deref().unwrap_or("Default model"),
            self.reasoning,
        )
    }

    /// Whether the chosen model goes with the user's ChatGPT plan, or `None`
    /// while the CLI's settings or another agent decide.
    pub fn on_plan(&self) -> Option<bool> {
        let model = self.model.as_deref().filter(|_| self.agent.is_none());
        model.map(on_plan)
    }

    /// An older Axio reads the model and the level and passes over an agent
    /// that it does not know.
    pub fn json(&self) -> Value {
        let mut doc = serde_json::json!({"model":self.model,"reasoning":self.reasoning});
        if let Some(agent) = &self.agent {
            doc["agent"] = agent.json();
        }
        doc
    }

    /// `None` for anything the lists could not have offered.
    pub fn read(doc: &Value) -> Option<Self> {
        Some(Self {
            model: match &doc["model"] {
                Value::Null => None,
                spec => Some(spec.as_str().filter(|spec| valid(spec))?.to_owned()),
            },
            reasoning: match &doc["reasoning"] {
                Value::Null => None,
                name => Some(level(name).ok()?),
            },
            agent: match &doc["agent"] {
                Value::Null => None,
                agent => Some(Other::read(agent)?),
            },
        })
    }
}

fn label(model: &str, reasoning: Option<&str>) -> String {
    match reasoning {
        Some(level) => format!("{model} · {level}"),
        None => model.to_owned(),
    }
}

/// The model in the words of `label`.
pub fn model_of(label: &str) -> Option<&str> {
    let spec = label.split(" · ").next()?;
    valid(spec).then_some(spec)
}

/// A selection in the model or reasoning list.
#[derive(Clone)]
pub enum Pick {
    Agent(Other),
    Levels,
    Model(Arc<Catalogue>, Option<String>),
    Level(Option<&'static str>),
}

pub struct Row {
    pub spec: String,
    aliases: Vec<String>,
    /// Absent when the levels are unknown, and empty when there are none.
    levels: Option<Vec<&'static str>>,
    /// Whether it is known to read pictures.
    pictures: bool,
    /// Whether Axio can let it search the web.
    web_search: bool,
    /// The variable of a missing key.
    needs: Option<String>,
    default: bool,
}

impl Row {
    pub fn ready(&self) -> bool {
        self.needs.is_none()
    }

    /// What pays for the model, as its row in the list says it.
    pub fn access(&self) -> String {
        let name = provider(&self.spec);
        match (&self.needs, crate::api_key::provider(name)) {
            (None, _) if name == PLAN => "ChatGPT plan".into(),
            (Some(_), _) if name == PLAN => "Needs a ChatGPT sign-in".into(),
            (None, Some(p)) => format!("{} API key", p.name),
            (Some(_), Some(p)) => format!("Needs an {} API key", p.name),
            (None, None) => String::new(),
            (Some(variable), None) => format!("Needs {variable}"),
        }
    }
}

/// What a turn lacks and the user can add with a click.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lacks {
    Key(crate::api_key::Provider),
    SignIn,
}

pub struct Catalogue {
    pub rows: Vec<Row>,
    /// The level the CLI's settings choose.
    pub configured: Option<&'static str>,
    others: Option<(std::path::PathBuf, Vec<Found>)>,
}

pub(crate) fn level(name: &Value) -> Result<&'static str, &'static str> {
    LEVELS.into_iter().find(|l| name == l).ok_or(BAD)
}

// What `--model` takes, and safe to show: `NAME:ID` in visible ASCII.
fn valid(spec: &str) -> bool {
    spec.len() <= 256
        && !spec.starts_with('-')
        && spec.bytes().all(|b| b.is_ascii_graphic())
        && spec
            .split_once(':')
            .is_some_and(|(name, id)| !name.is_empty() && !id.is_empty())
}

fn provider(spec: &str) -> &str {
    spec.split_once(':').map_or("", |(name, _)| name)
}

/// Whether the model goes with the user's ChatGPT plan.
pub fn on_plan(spec: &str) -> bool {
    provider(spec) == PLAN
}

/// Whether Axio offers the web search of the model's provider. With a plan
/// the list then says which models can.
pub fn searches(spec: &str) -> bool {
    on_plan(spec) || searches_with_a_key(spec)
}

fn searches_with_a_key(spec: &str) -> bool {
    matches!(provider(spec), provider::OPENAI | provider::ANTHROPIC)
}

impl Catalogue {
    /// Reads the list and settings that apply in `root`, as a turn would.
    pub fn load(exe: &Path, root: &Path) -> Result<Self, &'static str> {
        let read = |args: &[&str]| {
            crate::saved::run(crate::saved::base(exe, root), args, LIST_BYTES, None, None)
                .map_err(|e| e.unwrap_or("Axio could not list its models."))
        };
        Self::parse(&read(&MODELS_ARGS)?, &read(&REASONING_ARGS)?)
    }

    pub(crate) fn parse(models: &str, reasoning: &str) -> Result<Self, &'static str> {
        let mut rows = Vec::new();
        for line in models.lines() {
            let v: Value = serde_json::from_str(line).map_err(|_| BAD)?;
            let spec = v["spec"].as_str().filter(|s| valid(s)).ok_or(BAD)?;
            let levels = match &v["reasoning"] {
                Value::Null => None,
                Value::Array(list) => Some(list.iter().map(level).collect::<Result<_, _>>()?),
                _ => return Err(BAD),
            };
            let needs = match v["credentials"].as_str() {
                Some(model::SET | model::NONE) => None,
                Some(model::MISSING) => {
                    Some(v["key_variable"].as_str().unwrap_or("Its key").into())
                }
                _ => return Err(BAD),
            };
            let aliases = v["aliases"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| Some(format!("{}:{}", provider(spec), id.as_str()?)))
                .collect();
            rows.push(Row {
                spec: spec.to_owned(),
                pictures: v["pictures"] == true,
                web_search: v["web_search"] == true,
                aliases,
                levels,
                needs,
                default: v["default"] == true,
            });
        }
        let setting: Value = serde_json::from_str(reasoning).map_err(|_| BAD)?;
        if rows.is_empty() || setting["key"] != "reasoning" {
            return Err(BAD);
        }
        let configured = match &setting["value"] {
            Value::Null => None,
            name => Some(level(name)?),
        };
        Ok(Self {
            rows,
            configured,
            others: None,
        })
    }

    pub fn others(root: &Path, agents: Vec<Found>) -> Self {
        Self {
            rows: Vec::new(),
            configured: None,
            others: Some((root.to_owned(), agents)),
        }
    }

    fn find(&self, spec: &str) -> Option<&Row> {
        self.rows
            .iter()
            .find(|r| r.spec == spec || r.aliases.iter().any(|a| a == spec))
    }

    pub fn default_model(&self) -> Option<&str> {
        Some(&self.rows.iter().find(|r| r.default)?.spec)
    }

    /// Whether an account lists models of a ChatGPT plan.
    pub fn signed_in(&self) -> bool {
        self.rows.iter().any(|r| on_plan(&r.spec) && r.ready())
    }

    /// The key or sign-in that a turn with `choice` lacks, if Axio can ask
    /// for it.
    pub fn lacks(&self, choice: &Choice) -> Option<Lacks> {
        if choice.agent.is_some() {
            return None;
        }
        let spec = choice.model.as_deref().or(self.default_model())?;
        let name = provider(spec);
        if name == PLAN {
            return (!self.signed_in()).then_some(Lacks::SignIn);
        }
        let row = self.find(spec);
        let row = row.or_else(|| self.rows.iter().find(|r| provider(&r.spec) == name))?;
        row.needs.as_ref()?;
        crate::api_key::provider(name).map(Lacks::Key)
    }

    /// Whether neither the chat nor the settings name a model.
    pub fn undecided(&self, choice: &Choice) -> bool {
        choice.agent.is_none() && choice.model.is_none() && self.default_model().is_none()
    }

    /// The levels of the chosen model, or `None` when they are unknown.
    pub fn levels(&self, choice: &Choice) -> Option<&[&'static str]> {
        let spec = choice.model.as_deref().or(self.default_model())?;
        self.find(spec)?.levels.as_deref()
    }

    /// An explicit id the list lacks, for a provider that may accept it.
    pub fn typed(&self, query: &str) -> Option<String> {
        let spec = query.trim();
        (valid(spec) && OPEN.contains(&provider(spec)) && self.find(spec).is_none())
            .then(|| spec.to_owned())
    }

    /// Chooses `model` and drops a level it is not known to have, with
    /// what to say about that.
    pub fn select(&self, choice: &mut Choice, model: Option<String>) -> Option<String> {
        choice.agent = None;
        choice.model = model;
        let level = choice.reasoning?;
        if self.levels(choice).is_some_and(|l| l.contains(&level)) {
            return None;
        }
        choice.reasoning = None;
        Some(format!(
            "Reasoning is back to Default. {} is not a known level of this model.",
            level
        ))
    }

    /// What a turn with `choice` will use, or why it cannot start.
    pub fn plan(&self, choice: &Choice) -> Result<Plan, String> {
        if let Some(agent) = &choice.agent {
            let Some((root, found)) = &self.others else {
                return Err(format!(
                    "Axio could not check {}. Nothing was sent.",
                    agent.name
                ));
            };
            let plan = agents::Plan::new(agent, found)?.in_folder(root);
            return Ok(Plan::Other(Box::new(plan)));
        }
        let spec = choice
            .model
            .as_deref()
            .or(self.default_model())
            .ok_or("No default model is set. Choose a model for this chat.")?;
        let row = self.find(spec);
        let name = provider(spec);
        if name == PLAN && !row.is_some_and(Row::ready) {
            return Err(if self.signed_in() {
                format!(
                    "Your ChatGPT account does not list {spec}. Choose another model, or sign in again under Settings → Sign-in and keys → ChatGPT sign-in… to refresh the list."
                )
            } else {
                format!(
                    "{spec} needs a ChatGPT sign-in. Sign in under Settings → Sign-in and keys → ChatGPT sign-in…"
                )
            });
        }
        if row.is_none() && !OPEN.contains(&name) {
            return Err(format!("{spec} is no longer listed. Choose another model."));
        }
        // Every model of one provider needs the same key.
        let key = row.or_else(|| self.rows.iter().find(|r| provider(&r.spec) == name));
        if let Some(variable) = key.and_then(|r| r.needs.as_deref()) {
            return Err(match crate::api_key::provider(name) {
                Some(p) => format!(
                    "{spec} needs a key. Save one under Settings → Sign-in and keys → {} key…",
                    p.name
                ),
                None => format!("{spec} needs a key. {variable} is not set."),
            });
        }
        let levels = self.levels(choice);
        let own = "the model's default";
        let (sent, reasoning) = match (choice.reasoning, self.configured, levels) {
            (Some(level), _, Some(known)) if known.contains(&level) => {
                (Some(level), format!("{level} (chosen for this chat)"))
            }
            (Some(level), ..) => {
                return Err(format!(
                    "{level} is not a known reasoning level of {spec}. Choose Default or another level."
                ));
            }
            (None, _, Some([])) => (None, "none. This model has no levels.".into()),
            (None, None, _) => (None, own.into()),
            (None, Some(set), None) => (
                None,
                format!(
                    "{own}. Your setting, {set}, is not sent because this model's levels are not known."
                ),
            ),
            (None, Some(set), Some(known)) => {
                let used = nearest(set, known);
                let text = if used == set {
                    format!("{set} (your Axio setting)")
                } else {
                    format!("{used}, the nearest this model has to your setting, {set}")
                };
                (Some(used), text)
            }
        };
        let origin = match (&choice.model, row) {
            (None, _) => "your Axio default",
            (Some(_), Some(_)) => "chosen for this chat",
            (Some(_), None) => "chosen for this chat, not in Axio's list",
        };
        Ok(Plan::Own(Own {
            spec: spec.to_owned(),
            requested: choice.reasoning.or(self.configured).unwrap_or("default"),
            label: label(spec, sent),
            detail: format!("Model: {spec} ({origin})\nReasoning: {reasoning}"),
            pictures: row.is_some_and(|r| r.pictures),
            web_search: row.map_or(searches_with_a_key(spec), |r| r.web_search),
        }))
    }
}

// The engine's rule: the nearest level, and the higher of two as near.
fn nearest(set: &'static str, known: &[&'static str]) -> &'static str {
    let rank = |level: &str| LEVELS.iter().position(|l| *l == level).unwrap_or(0);
    known
        .iter()
        .copied()
        .min_by_key(|l| (rank(l).abs_diff(rank(set)), std::cmp::Reverse(rank(l))))
        .unwrap_or(set)
}

/// What a turn goes to, fixed when the user is asked to confirm.
#[derive(Clone, Debug)]
pub enum Plan {
    Own(Own),
    Other(Box<agents::Plan>),
}

impl Plan {
    /// Adds that many pictures to the turn, if they can be read there.
    pub fn with(self, pictures: usize) -> Result<Self, String> {
        match self {
            Self::Own(own) => own.with(pictures).map(Self::Own),
            Self::Other(other) => other.with(pictures).map(Box::new).map(Self::Other),
        }
    }
    /// Lets the turn search the web, if Axio offers that for the model. What
    /// another agent searches is not Axio's to switch.
    pub fn searching(self, on: bool) -> Result<Self, String> {
        match self {
            Self::Own(own) => own.searching(on).map(Self::Own),
            other => Ok(other),
        }
    }
    /// What the user's consent is for.
    pub fn provider(&self) -> &str {
        match self {
            Self::Own(own) => provider(&own.spec),
            Self::Other(other) => other.recipient(),
        }
    }
    pub fn label(&self) -> String {
        match self {
            Self::Own(own) => own.label.clone(),
            Self::Other(other) => other.name().to_owned(),
        }
    }
}

/// A turn's model and level. The CLI gets both as flags, so a later settings
/// change cannot alter them.
#[derive(Clone, Debug)]
pub struct Own {
    spec: String,
    requested: &'static str,
    label: String,
    detail: String,
    /// Whether the model is known to read pictures.
    pictures: bool,
    /// Whether Axio can let the model search the web.
    web_search: bool,
}

impl Own {
    fn with(mut self, pictures: usize) -> Result<Self, String> {
        if pictures > 0 && !self.pictures {
            return Err(format!(
                "Axio does not know whether {} reads pictures. Choose another model or remove the pictures.",
                self.spec
            ));
        }
        let to = provider(&self.spec);
        match pictures {
            0 => {}
            1 => self.detail += &format!("\nPictures: 1 goes to {to} with your message"),
            n => self.detail += &format!("\nPictures: {n} go to {to} with your message"),
        }
        Ok(self)
    }
    fn searching(mut self, on: bool) -> Result<Self, String> {
        if !on {
            return Ok(self);
        }
        let plan = on_plan(&self.spec);
        if !self.web_search {
            let why = if plan {
                format!("OpenAI doesn't list web search for {}.", self.spec)
            } else {
                format!("{} can't search the web through Axio.", self.spec)
            };
            return Err(format!(
                "{why} Choose another model or switch web search off."
            ));
        }
        self.detail += &format!(
            "\nWeb search: on, at most {} searches for this message",
            model::SEARCHES
        );
        if plan {
            self.detail += ". They use up your ChatGPT plan";
        }
        Ok(self)
    }
    pub fn model(&self) -> &str {
        &self.spec
    }
    /// What `--reasoning` takes. The engine applies a setting as it would
    /// without the flag.
    pub fn reasoning(&self) -> &'static str {
        self.requested
    }
    pub fn title(&self) -> String {
        format!("Send via {}?", self.spec)
    }
    pub fn detail(&self) -> String {
        self.detail.clone()
    }
}

/// The model and level the engine's `result` event reports, or nothing for
/// a scripted run.
pub fn used(result: &Value) -> String {
    let (Some(name), Some(id)) = (result["provider"].as_str(), result["model"].as_str()) else {
        return String::new();
    };
    let spec = format!("{name}:{id}");
    if !valid(&spec) {
        return String::new();
    }
    label(&spec, level(&result["reasoning"]["level"]).ok())
}

#[cfg(test)]
mod tests;
