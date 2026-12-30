//! What happens before each command: which of the things that are open close.
use super::compare::compare;
use super::labels::samples;
use crate::rules::{self, Covered};
use crate::{Command, keys::Region, page, project::Dock};

const HEAD: &str = "\
# What happens to open things before a command runs. Usually the list, the page,
# Find, the text field with its search and the chat's menu close, the last message
# goes, and each click counts. A spoken reply goes on, but stops while speech is
# hands-free. A line says only what is different, and in brackets when. A command
# without a line of its own words does all of the usual.
#
# \"reply\" is about a reply without hands-free speech, \"hands-free\" about one with
# it. A command that stops the reply does so in both.
#
# Not in this table: what a command refuses to do, and why. That most of them need
# a window, a field or a list to tell. The commands that end before all of this:
# DropPaths, ReviewCommit, SendDecline, VisitWorktree, ReviewRemoval, PickBase and
# ReviewTask. The order of the steps, and what comes after a command. For those
# see act.txt and the other window trials.
";

/// Everything outside a command that a rule looks at.
#[derive(Clone, Copy)]
struct State {
    settings: bool,
    own: bool,
    reader: bool,
    editing: bool,
    review: bool,
    panel: bool,
    dock: Option<Dock>,
}

type Name = (&'static str, fn(&State) -> bool);
const NAMES: &[Name] = &[
    ("settings", |s| s.settings),
    ("own project", |s| s.own),
    ("reader", |s| s.reader),
    ("editing", |s| s.editing),
    ("review", |s| s.review),
    ("no review", |s| !s.review),
    ("terminal", |s| s.panel),
    ("files", |s| s.dock == Some(Dock::Files)),
    ("changes", |s| s.dock == Some(Dock::Changes)),
];

fn states() -> Vec<State> {
    let mut all = vec![];
    for bits in 0..64 {
        for dock in [None, Some(Dock::Files), Some(Dock::Changes)] {
            let on = |n: usize| bits >> n & 1 == 1;
            all.push(State {
                settings: on(0),
                own: on(1),
                reader: on(2),
                editing: on(3),
                review: on(4),
                panel: on(5),
                dock,
            });
        }
    }
    all
}

// Each rule as `act` and `prepare` ask it.
fn said(cmd: &Command, s: &State) -> [(&'static str, &'static str, &'static str); 10] {
    let kept = s.settings && rules::keeps_settings(cmd) || rules::keeps_words(cmd);
    let own = match cmd {
        Command::Project(i) => *i,
        _ => 1,
    };
    let page = if kept || page::keeps_page(cmd, if s.own { own } else { own + 1 }) {
        "stays"
    } else {
        match rules::uncovers(cmd, s.dock, s.panel) {
            Covered::Runs => "closes",
            Covered::Ends => "closes, and nothing else",
            Covered::Focuses(Region::Terminal) => "closes, and only the terminal gets the keyboard",
            Covered::Focuses(_) => "closes, and only the pane gets the keyboard",
        }
    };
    let list = if kept || cmd.changes_text_size() || rules::keeps_list(cmd) {
        "stays"
    } else if rules::only_closes(cmd) {
        "closes, and nothing else"
    } else {
        "closes"
    };
    let silent = rules::quiet(cmd) || matches!(cmd, Command::Voice(_));
    #[cfg(feature = "voice-local")]
    let silent = silent || rules::own_voice(cmd);
    let steps = if silent {
        "nothing else closes"
    } else if rules::is_find(cmd) {
        "only dictation ends"
    } else {
        "all"
    };
    let all = steps == "all";
    let either = |is: bool, one: &'static str, other: &'static str| if is { one } else { other };
    [
        ("list", "closes", list),
        ("page", "closes", page),
        (
            "reply",
            "goes on",
            either(
                !rules::quiet(cmd) && rules::stops_reply(cmd),
                "stops",
                "goes on",
            ),
        ),
        (
            "hands-free",
            "reply stops",
            either(silent, "reply goes on", "reply stops"),
        ),
        ("before", "all", steps),
        (
            "find",
            "closes",
            either(
                all && rules::keeps_find(cmd, s.reader, s.editing, s.review),
                "stays",
                "closes",
            ),
        ),
        (
            "field",
            "clears",
            match (
                all && rules::keeps_field(cmd),
                all && rules::keeps_search(cmd),
            ) {
                (true, _) => "stays",
                (_, true) => "clears, its search goes on",
                _ => "clears",
            },
        ),
        (
            "menu",
            "closes",
            either(all && rules::keeps_manage(cmd), "stays", "closes"),
        ),
        (
            "after",
            "-",
            match (rules::records_place(cmd), rules::reveals_editor(cmd)) {
                (true, _) => "Back returns to the place before",
                (_, true) => "looks at the file again",
                _ => "-",
            },
        ),
        (
            "click",
            "each",
            either(rules::once(cmd), "not the second of two", "each"),
        ),
    ]
}

fn table() -> String {
    let states = states();
    let mut out = HEAD.to_owned();
    out.push('\n');
    for (name, cmd) in samples() {
        let answers: Vec<_> = states.iter().map(|s| said(&cmd, s)).collect();
        let mut words = vec![];
        for (n, (what, usual, _)) in answers[0].iter().enumerate() {
            let mut told: Vec<&str> = answers.iter().map(|a| a[n].2).collect();
            told.sort_unstable();
            told.dedup();
            for value in told.into_iter().filter(|value| value != usual) {
                let holds = |i: usize| answers[i][n].2 == value;
                let when = when(&states, holds).unwrap_or_else(|| {
                    panic!("{name}: {what} {value} follows no simple condition")
                });
                words.push(format!("{what} {value}{when}"));
            }
        }
        let words = if words.is_empty() {
            "as usual".into()
        } else {
            words.join("; ")
        };
        out += &format!("{name}: {words}\n");
    }
    out
}

// The conditions that together say in which states something holds.
fn when(states: &[State], holds: impl Fn(usize) -> bool) -> Option<String> {
    let always =
        |test: &fn(&State) -> bool| (0..states.len()).all(|i| !holds(i) || test(&states[i]));
    let names: Vec<_> = NAMES.iter().filter(|(_, test)| always(test)).collect();
    let exact =
        (0..states.len()).all(|i| holds(i) == names.iter().all(|(_, test)| test(&states[i])));
    exact.then(|| {
        let names: Vec<_> = names.iter().map(|(name, _)| *name).collect();
        if names.is_empty() {
            String::new()
        } else {
            format!(" ({})", names.join(", "))
        }
    })
}

#[test]
fn commands_follow_the_rules_in_the_table() {
    compare("commands.txt", include_str!("commands.txt"), &table());
}
