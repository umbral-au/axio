//! What happens before each command: which of the things that are open close.
use super::compare::compare;
use super::labels::samples;
use crate::rules::{Before, OnField, OnList, OnPage, Open};
use crate::{Command, chats, keys::Region, project::Dock};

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

/// What a command that comes from Settings does differently.
const FROM_SETTINGS: &str = "\
# A choice made in Settings leads back to them, so the page stays for every row but
# those here.
";
const OVER_SETTINGS: &str = "\
# From a list that such a row opened, these lead back to Settings too. Any other
# command goes by its line above.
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

fn open(cmd: &Command, s: &State) -> Open {
    let own = match cmd {
        Command::Chats(chats::Command::Project(i)) => *i,
        _ => 1,
    };
    Open {
        settings: s.settings,
        row: false,
        over: false,
        project: if s.own { own } else { own + 1 },
        dock: s.dock,
        terminal: s.panel,
        reader: s.reader,
        editing: s.editing,
        review: s.review,
    }
}

fn said(cmd: &Command, s: &State) -> [(&'static str, &'static str, &'static str); 10] {
    let rules = cmd.rules(&open(cmd, s));
    let all = rules.before == Before::All;
    let either = |is: bool, one: &'static str, other: &'static str| if is { one } else { other };
    [
        (
            "list",
            "closes",
            match rules.list {
                OnList::Closes => "closes",
                OnList::Ends => "closes, and nothing else",
                OnList::Stays | OnList::Refreshes => "stays",
            },
        ),
        (
            "page",
            "closes",
            match rules.page {
                OnPage::Closes => "closes",
                OnPage::Ends => "closes, and nothing else",
                OnPage::Focuses(Region::Terminal) => {
                    "closes, and only the terminal gets the keyboard"
                }
                OnPage::Focuses(_) => "closes, and only the pane gets the keyboard",
                OnPage::Stays => "stays",
            },
        ),
        (
            "reply",
            "goes on",
            either(
                rules.before != Before::Nothing && rules.stops_reply,
                "stops",
                "goes on",
            ),
        ),
        (
            "hands-free",
            "reply stops",
            either(
                rules.before == Before::Nothing,
                "reply goes on",
                "reply stops",
            ),
        ),
        (
            "before",
            "all",
            match rules.before {
                Before::All => "all",
                Before::Dictation => "only dictation ends",
                Before::Nothing => "nothing else closes",
            },
        ),
        (
            "find",
            "closes",
            either(all && rules.keeps_find, "stays", "closes"),
        ),
        (
            "field",
            "clears",
            match rules.field {
                OnField::Stays if all => "stays",
                OnField::KeepsSearch if all => "clears, its search goes on",
                _ => "clears",
            },
        ),
        (
            "menu",
            "closes",
            either(all && rules.keeps_manage, "stays", "closes"),
        ),
        (
            "after",
            "-",
            match (rules.records_place, rules.reveals_editor) {
                (true, _) => "Back returns to the place before",
                (_, true) => "looks at the file again",
                _ => "-",
            },
        ),
        (
            "click",
            "each",
            either(rules.once, "not the second of two", "each"),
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
    let stays = |cmd: &Command, s: &State, row, over| {
        let from = Open {
            row,
            over,
            ..open(cmd, s)
        };
        matches!(cmd.rules(&from).page, OnPage::Stays)
    };
    let names = |of: &dyn Fn(&Command, &State) -> bool| {
        let named = samples().into_iter().filter(|(_, cmd)| {
            let told: Vec<_> = states.iter().map(|s| of(cmd, s)).collect();
            assert!(told.iter().all(|it| *it == told[0]), "it depends on more");
            told[0]
        });
        named
            .map(|(name, _)| format!("{name}\n"))
            .collect::<String>()
    };
    out += &format!("\n{FROM_SETTINGS}\n");
    out += &names(&|cmd, s| !stays(cmd, s, true, false));
    out += &format!("\n{OVER_SETTINGS}\n");
    out += &names(&|cmd, s| stays(cmd, s, false, true) && !stays(cmd, s, false, false));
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
