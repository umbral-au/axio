//! What a new session shows somebody who has set nothing up, in the size
//! most terminals open with: how to sign in, that a list goes on, the
//! commands to start with, and texts whose words stay whole.

use super::super::Workspace;
use super::{Session, fixture};

fn session(workspace: &Workspace, cols: u16, script: bool) -> Session {
    let answer = fixture("answer.json");
    let mut session = Session::start(workspace, script.then_some(answer.as_path()));
    session.resize(cols, 24);
    session.shows("Ask Axio");
    session
}

fn close(mut session: Session) {
    session.send(b"\x04");
    assert!(session.exit().success());
}

#[test]
fn chatgpt_is_offered_with_its_sign_in_before_an_account_exists() {
    let workspace = Workspace::new();
    let mut session = session(&workspace, 80, false);
    session.shows("axio auth login chatgpt");
    session.type_until(b"/provider\r", "Needs a sign-in");
    session.shows("ChatGPT");
    // It stands for an account, so it is not counted as a model.
    let models = |screen: &str| {
        let line = screen.lines().find(|line| line.contains("Choose a model"));
        line.map(str::to_owned)
    };
    let before = models(&session.visible()).unwrap();
    session.send(b"\x1b");
    session.until("the picker to close", |s| !s.contains("Needs a sign-in"));
    session.type_until(b"/provider chatgpt\r", "Not signed in");
    session.shows("Run axio auth login chatgpt");
    assert_eq!(models(&session.visible()).unwrap(), before);
    assert!(!before.contains("chatgpt"), "{before}");
    // Neither key uses it or saves it as a model.
    session.send(b"\r\t\r\x13");
    session.shows("← providers");
    assert!(session.visible().contains("Run axio auth login chatgpt"));
    session.send(b"\x1b");
    session.until("the picker to close again", |s| {
        !s.contains("Needs a sign-in")
    });
    close(session);
    assert!(!workspace.data().exists(), "nothing was made to find out");
}

#[test]
fn an_account_that_cannot_be_read_is_not_called_signed_out() {
    let workspace = Workspace::new();
    workspace.put("data/credentials/chatgpt.bin", "unavailable");
    let mut session = session(&workspace, 80, false);
    session.type_until(b"/provider\r", "Choose a model");
    assert!(!session.visible().contains("Needs a sign-in"));
    session.send(b"\x1b");
    session.until("the picker to close", |s| !s.contains("Choose a model"));
    close(session);
}

#[test]
fn the_command_menu_says_how_many_commands_there_are() {
    let workspace = Workspace::new();
    let mut session = session(&workspace, 80, true);
    session.type_until(b"/", " of 28 · ");
    let first = session.visible();
    assert!(first.contains("1–"), "{first}");
    // The numbers follow the choice down the list.
    session.type_until(&b"\x1b[6~".repeat(8), "–28 of 28 · ");
    // A list that shows whole needs no numbers.
    session.type_until(b"\x15/re", "/reasoning");
    session.until("a short list", |s| {
        !s.contains(" of ") && s.contains("Enter")
    });
    session.resize(40, 24);
    session.type_until(b"\x15/", " of 28 · ");
    session.shows("Esc hide");
    session.type_until(b"\x03", "Ask Axio");
    close(session);
}

#[test]
fn help_leaves_the_commands_to_start_with_on_the_screen() {
    for script in [true, false] {
        let workspace = Workspace::new();
        let mut session = session(&workspace, 80, script);
        session.type_until(b"/help\r", "Close this session and return to the shell");
        let screen = session.visible();
        for command in ["/help", "/model [ID]", "/provider [NAME]", "/new", "/exit"] {
            assert!(screen.contains(command), "{command} is gone:\n{screen}");
        }
        // Every command is still listed, above.
        for command in ["/inspect", "/theme [NAME]", "/queue [ACTION]"] {
            session.shows(command);
        }
        close(session);
    }
}

/// The words between two texts, row by row as the window shows them, so a
/// word that a row's end cuts in two counts as two.
fn words(session: &mut Session, from: &str, to: &str) -> String {
    let rows = session.contents();
    let start = rows.rfind(from).unwrap();
    let end = start + rows[start..].find(to).unwrap() + to.len();
    let words: Vec<&str> = rows[start..end].split_whitespace().collect();
    words.join(" ")
}

#[test]
fn permissions_and_status_wrap_at_words() {
    let workspace = Workspace::new();
    let mut session = session(&workspace, 47, true);
    session.type_until(b"/permissions\r", "Without a matching rule");
    session.until("the end of the rules", |rows| {
        rows.split_whitespace()
            .collect::<String>()
            .contains("callsask.")
    });
    assert_eq!(
        words(&mut session, "Without a matching rule", "ask."),
        "Without a matching rule, reads inside the workspace run, as do task updates, saved \
         output reads and polling or stopping background commands started here. Other calls ask."
    );
    session.resize(34, 24);
    session.type_until(b"/status\r", "/status fields");
    session.shows("footer");
    assert_eq!(
        words(&mut session, "/permissions shows", "footer"),
        "/permissions shows the active rules · /usage shows totals /status fields changes the \
         footer"
    );
    close(session);
}
