//! What an agent asks to do, before anybody has agreed to it. A turn of
//! Axio's own asks for a command or a change to one file. Another agent can
//! ask for anything, in a text that is all there is to go by.
use super::other::{Helper, list, places};
use super::*;
use axio_files::names::without_prefix;

/// The longest reason that shows, in characters.
const REASON: usize = 2000;
/// The longest folder or place that shows whole, in characters, and how many
/// places do. Nobody can agree to an action that names more.
const PATH: usize = 1024;
const PLACES: usize = 20;

#[derive(Debug, Hash)]
pub struct Review {
    pub(super) call: Option<String>,
    pub request: u64,
    pub path: String,
    pub preview: String,
    /// How many lines `preview` leaves out. Another agent also has one when it
    /// is not certain that this is all of it.
    pub(super) omitted: u64,
    pub open: bool,
    /// What only a request of another agent has.
    pub other: Option<Asks>,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq)]
enum Wish {
    Run,
    Edit,
    Web,
    Other,
}

#[derive(Debug, Hash)]
pub struct Asks {
    wish: Wish,
    /// The agent's name and its lasting id.
    pub name: String,
    id: String,
    title: String,
    // Exactly as the agent's process wrote it, since it is compared.
    folder: Option<String>,
    // The same for the eye, unless it is the project's folder.
    elsewhere: Option<String>,
    /// The agent's own words for why it asks.
    pub why: String,
    helper: Option<Helper>,
    /// The places outside the folder that it names.
    pub places: String,
    // Whether the agent is one that can leave its sandbox for a command.
    leaves: bool,
    /// The agent began with it before it asked, or got a no and asks again.
    pub(super) tried: bool,
    repeat: bool,
    note: bool,
    /// Stands for what would be done, whoever asks and for whatever reason.
    pub(super) what: u64,
    /// The same was asked before in this turn, and nobody agreed.
    pub(super) again: bool,
    /// The same for the command that the user can allow in this chat, which
    /// also has to come from the same agent or helper.
    pub(super) doubted: bool,
}

/// A command that the user allowed in this chat, with all that has to be the
/// same for it to run again without a question.
#[derive(Clone, Debug, Hash, PartialEq)]
pub struct Allowed {
    text: String,
    // Where it runs, the agent's id and the helper's, for another agent.
    by: Option<(String, String, Option<String>)>,
}

impl Asks {
    /// Who asks, at the start of a sentence.
    pub fn who(&self) -> String {
        let helper = self.helper.as_ref().map(Helper::label);
        helper.unwrap_or_else(|| self.name.clone())
    }

    /// Who asks and for what, as far as the question does not say that.
    pub fn intro(&self, question: &str) -> String {
        if question == ANYTHING && !self.title.is_empty() {
            format!("{} asks: {}.", self.who(), self.title.trim_end_matches('.'))
        } else {
            format!("{} asks.", self.who())
        }
    }

    /// Whether it runs in the folder on screen, as far as the agent says.
    pub fn here(&self) -> bool {
        self.folder.is_some() && self.elsewhere.is_none()
    }

    /// What a yes leads to. `project` is the name of the folder on screen.
    pub fn effect(&self, project: &str) -> String {
        let name = &self.name;
        let unnamed = match self.folder {
            Some(_) => String::new(),
            None => format!(" {name} doesn’t name the folder."),
        };
        match self.wish {
            Wish::Run => {
                let place = self.elsewhere.as_deref().unwrap_or(project);
                let words = match &self.folder {
                    Some(_) => {
                        format!("Runs in {place} with your permissions, also outside that folder.")
                    }
                    None => format!(
                        "Runs with your permissions, also outside this folder. {name} doesn’t say in which folder it starts."
                    ),
                };
                format!("{words} {name} gets its output.")
            }
            Wish::Edit => format!("{name} writes it to disk, once.{unnamed}"),
            Wish::Web => format!("{name} gets what is there."),
            Wish::Other => format!("{name} does it once, with what it may use.{unnamed}"),
        }
    }

    /// The warning about places outside the folder, if it names any.
    pub fn warning(&self) -> Option<String> {
        let place = if self.places.contains(", ") || self.places.contains(" more") {
            "places"
        } else {
            "a place"
        };
        (!self.places.is_empty())
            .then(|| format!("Names {place} outside this folder: {}", self.places))
    }

    /// What Axio itself adds to the request. Codex does not say which command
    /// leaves its sandbox, so that stands beside each of them.
    pub fn adds(&self) -> Option<String> {
        let tried = self.tried.then_some("This may already have run in part.");
        let leaves = (self.leaves && self.wish == Wish::Run)
            .then_some("Codex may run this outside its sandbox.");
        let all: Vec<_> = tried.into_iter().chain(leaves).collect();
        (!all.is_empty()).then(|| all.join(" "))
    }

    /// The agent's reason, always marked as its own words.
    pub fn reason(&self, limit: usize) -> Option<String> {
        (!self.why.is_empty()).then(|| format!("Its reason: “{}”", one_line(&self.why, limit)))
    }
}

#[cfg(test)]
impl From<&str> for Allowed {
    fn from(command: &str) -> Self {
        Self {
            text: command.into(),
            by: None,
        }
    }
}

// The canonical path of a folder that is named by it, as the turn's process
// writes that: without the prefix it has on Windows. A name through a link is
// none, and neither is one that Windows reads as another without the prefix.
pub(super) fn real(folder: &str) -> Option<PathBuf> {
    let real = Path::new(folder).canonicalize().ok()?;
    let name = without_prefix(real.to_str()?);
    (Path::new(&name) == Path::new(folder)).then_some(real)
}

/// A command that the user said no to.
#[derive(Debug, Hash)]
pub(super) struct Refused {
    text: String,
    // As the request named it. Without one it can be any folder.
    folder: Option<String>,
    by: (String, Option<String>),
}

impl Refused {
    /// Whether the no is also about what was allowed. How the command was
    /// asked for makes no difference.
    pub(super) fn ends(&self, it: &Allowed) -> bool {
        let Some((folder, agent, helper)) = &it.by else {
            return false;
        };
        let named = self.folder.as_ref();
        self.text == it.text
            && named.is_none_or(|it| it == folder && self.by == (agent.clone(), helper.clone()))
    }
}

impl Allowed {
    // Stands for it among all that was asked.
    pub(super) fn mark(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.hash(&mut hasher);
        hasher.finish()
    }
}

// The turn's process tells by the same fields what it has asked before.
fn what(v: &Value) -> u64 {
    let mut hasher = DefaultHasher::new();
    for field in ["kind", "action", "part", "omitted", "folder"] {
        v[field].to_string().hash(&mut hasher);
    }
    // The same places in another order are no new request.
    let places: BTreeSet<_> = list(&v["places"]).iter().map(Value::to_string).collect();
    places.hash(&mut hasher);
    hasher.finish()
}

const ANYTHING: &str = "Let it do this?";

impl Review {
    /// Says how much cannot be shown, unless all of it is here.
    pub fn missing(&self) -> Option<String> {
        match (self.omitted, &self.other) {
            (0, _) => None,
            (1, Some(_)) => {
                Some("Not all of this can be shown, so you can only decline it.".into())
            }
            (n, Some(_)) => Some(format!(
                "Too long to show in full. {} lines are missing, so you can only decline it.",
                grouped(n)
            )),
            (1, None) => Some("1 more line is not shown.".into()),
            (n, None) => Some(format!("{} more lines are not shown.", grouped(n))),
        }
    }

    pub fn shell(&self) -> bool {
        match &self.other {
            Some(asks) => asks.wish == Wish::Run,
            None => self.path.is_empty(),
        }
    }

    /// Whether it changes files, which can meet edits nobody saved. What
    /// another agent's own tools do is not known, so they count too.
    pub fn changes(&self) -> bool {
        let looks = |asks: &Asks| matches!(asks.wish, Wish::Run | Wish::Web);
        !self.shell() && !self.other.as_ref().is_some_and(looks)
    }

    /// The question that stands above it.
    pub fn question(&self) -> &'static str {
        let Some(asks) = &self.other else {
            return if self.shell() {
                "Run this command?"
            } else {
                "Change this file?"
            };
        };
        let page = |scheme| self.preview.starts_with(scheme);
        match asks.wish {
            Wish::Run if asks.title == "Run a command" => "Run this command?",
            Wish::Edit if asks.title == "Edit files" => "Make this change?",
            Wish::Edit => "Change this file?",
            Wish::Web if page("https://") || page("http://") => "Open this page?",
            _ => ANYTHING,
        }
    }

    /// Whether somebody can say yes to it. Nobody agrees to a thing of another
    /// agent that they cannot see.
    pub fn approvable(&self) -> bool {
        self.omitted == 0 || self.other.is_none()
    }

    /// The step that it is about, if the agent told of one.
    pub fn call(&self) -> Option<&str> {
        self.call.as_deref()
    }

    /// What stands for it until its result is there. Another agent's can
    /// belong to no step.
    pub(super) fn action(&self) -> Option<String> {
        let loose = self.other.is_some().then_some(self.request);
        self.call.clone().or(loose.map(super::other::loose))
    }

    /// Whether some of it may have happened before the question came.
    pub(super) fn tried(&self) -> bool {
        self.other.as_ref().is_some_and(|asks| asks.tried)
    }

    /// Whether the same was asked before in this turn, and nobody agreed. Such
    /// a question waits for the user, also in a turn that works alone.
    pub(super) fn again(&self) -> bool {
        self.other.as_ref().is_some_and(|asks| asks.again)
    }

    /// Whether that is so for the command that the user allowed in this chat.
    pub(super) fn doubted(&self) -> bool {
        self.other.as_ref().is_some_and(|asks| asks.doubted)
    }

    /// Whether a yes from the full view takes a second question.
    pub fn twice(&self) -> bool {
        let edit = |asks: &Asks| asks.wish == Wish::Edit;
        self.shell() || self.other.as_ref().is_some_and(|asks| !edit(asks))
    }

    /// Whether the agent takes a note with a no.
    pub fn takes_note(&self) -> bool {
        self.other.as_ref().is_none_or(|asks| asks.note)
    }

    /// Whether the user can allow it in this chat from now on.
    pub fn repeats(&self) -> bool {
        self.allowed().is_some()
    }

    /// What the user can allow. For another agent the folder must still be the
    /// one its real path names, and a yes to a second try says nothing about
    /// the next first one.
    pub(super) fn allowed(&self) -> Option<Allowed> {
        let first = |asks: &Asks| !asks.tried && asks.folder.as_deref().and_then(real).is_some();
        let command = self.command()?;
        self.other.as_ref().is_none_or(first).then_some(command)
    }

    /// What a no to a command of another agent is about, also if not all of
    /// the request can be shown.
    pub(super) fn refused(&self) -> Option<Refused> {
        let asks = self.other.as_ref().filter(|_| self.shell())?;
        let helper = asks.helper.as_ref().map(|helper| helper.id.clone());
        Some(Refused {
            text: self.preview.clone(),
            folder: asks.folder.clone(),
            by: (asks.id.clone(), helper),
        })
    }

    /// What has to be the same the next time.
    pub(super) fn command(&self) -> Option<Allowed> {
        if !self.shell() || self.omitted > 0 {
            return None;
        }
        let by = match &self.other {
            None => None,
            Some(asks) => {
                let folder = asks.folder.as_ref();
                let folder = folder.filter(|_| asks.repeat && asks.places.is_empty())?;
                let helper = asks.helper.as_ref().map(|helper| helper.id.clone());
                Some((folder.clone(), asks.id.clone(), helper))
            }
        };
        Some(Allowed {
            text: self.preview.clone(),
            by,
        })
    }

    #[cfg(test)]
    pub fn sample(path: &str, preview: &str) -> Self {
        Self {
            call: None,
            request: 1,
            path: path.into(),
            preview: preview.into(),
            omitted: 0,
            open: false,
            other: None,
        }
    }

    pub(super) fn parse(v: &Value, expected: u64) -> Result<Self, ()> {
        let path = v["path"].as_str().ok_or(())?;
        let (preview, omitted) = match (&v["preview"], &v["part"], &v["omitted"]) {
            (Value::String(whole), Value::Null, Value::Null) => (whole, 0),
            (Value::Null, Value::String(part), omitted) if !path.is_empty() => {
                (part, omitted.as_u64().filter(|&n| n > 0).ok_or(())?)
            }
            _ => return Err(()),
        };
        if v["request"] != expected
            || preview.len() > PREVIEW_LIMIT
            || !review_text::visible(preview, !path.is_empty())
            || path.len() > 512
            || (!path.is_empty() && !review_text::visible(path, false))
        {
            return Err(());
        }
        match v["tool"].as_str() {
            Some(tool::SHELL) if path.is_empty() && preview.len() <= 4096 => {}
            Some(tool::WRITE_FILE | tool::EDIT_FILE)
                if crate::project::visible(Path::new(path)) => {}
            _ => return Err(()),
        }
        Ok(Self {
            call: v["call_id"].as_str().map(str::to_owned),
            request: expected,
            path: path.into(),
            preview: preview.into(),
            omitted,
            open: false,
            other: None,
        })
    }

    /// Reads what another agent asks for. The process of the turn writes the
    /// frame, so that has to be right. A text that does not show as it is can
    /// be declined, but nobody can agree to it.
    pub(super) fn of_other(
        v: &Value,
        expected: u64,
        root: &Path,
        other: &Other,
    ) -> Result<Self, ()> {
        let (text, omitted) = match (&v["action"], &v["part"], &v["omitted"]) {
            (Value::String(whole), Value::Null, Value::Null) => (whole, 0),
            (Value::Null, Value::String(part), omitted) => {
                (part, omitted.as_u64().filter(|&n| n > 0).ok_or(())?)
            }
            _ => return Err(()),
        };
        if v["request"] != expected || v["tool"] != tool::AGENT || text.len() > PREVIEW_LIMIT {
            return Err(());
        }
        let clear = review_text::visible(text, true);
        let folder = v["folder"].as_str().map(str::to_owned);
        let here = |folder: &str| {
            Path::new(folder) == root
                || real(folder).is_some_and(|it| root.canonicalize().is_ok_and(|root| root == it))
        };
        let elsewhere = folder.as_deref().filter(|folder| !here(folder));
        let outside = list(&v["places"]);
        let whole = |path: &str| !path.is_empty() && one_line(path, PATH) == path;
        let shows = clear
            && elsewhere.is_none_or(whole)
            && outside.len() <= PLACES
            && outside.iter().all(|it| it.as_str().is_some_and(whole))
            && (v["outside"] != true || !outside.is_empty());
        Ok(Self {
            call: v["id"].as_u64().map(|id| id.to_string()),
            request: expected,
            path: String::new(),
            preview: if clear {
                text.clone()
            } else {
                text.replace(
                    |c| review_text::hidden(c) && !matches!(c, '\n' | '\t'),
                    "\u{fffd}",
                )
            },
            omitted: if shows { omitted } else { omitted.max(1) },
            open: false,
            other: Some(Asks {
                wish: match v["kind"].as_str() {
                    Some(item::RUN) => Wish::Run,
                    Some(item::EDIT) => Wish::Edit,
                    Some(item::WEB) => Wish::Web,
                    _ => Wish::Other,
                },
                name: other.name.clone(),
                id: other.id.clone(),
                title: one_line(v["title"].as_str().unwrap_or_default(), 120),
                elsewhere: elsewhere.map(|folder| one_line(folder, PATH)),
                folder,
                why: one_line(v["why"].as_str().unwrap_or_default(), REASON),
                helper: Helper::read(&v["actor"]),
                places: places(&v["places"], PLACES, PATH),
                leaves: other.kind == "codex",
                tried: v["tried"] == true,
                repeat: v["repeat"] == true && v["outside"] != true,
                note: v["note"] == true,
                what: what(v),
                again: false,
                doubted: false,
            }),
        })
    }
}
