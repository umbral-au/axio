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
