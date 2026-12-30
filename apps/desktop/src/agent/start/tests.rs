use super::*;
use crate::project::fixture;
#[cfg(unix)]
use {serde_json::json, std::fs};

#[test]
fn a_turn_of_another_agent_comes_back_to_that_agent() {
    let data = fixture();
    let sent = run::About {
        mode: Mode::Review,
        prompt: "hello".into(),
        shown: Vec::new(),
        project: data.to_path_buf(),
        session: None,
        used: "Reef".into(),
        started: SystemTime::now(),
        web_search: false,
        agent: Some(crate::agents::tests::plan(&["review"]).who()),
        known: true,
    };
    let mut turn = run::Run::create(&data, &sent, &[]).unwrap().0;
    turn.leave();
    let dir = run::left(&data).unwrap().remove(0);
    let mut agent = Agent::default();
    agent.attach(&dir).unwrap();
    assert!(!agent.unreadable());
    assert_eq!(agent.choice.agent.as_ref().unwrap().id, "reef");
}

#[cfg(unix)]
#[test]
fn the_engine_hears_of_another_agent_only_through_the_folder() {
    let data = fixture();
    let started = json!({"type":"turn.started","session":"s-1","version":1});
    let ready = json!({"type":"agent.ready","agent":{"id":"codex","kind":"codex","name":"Codex"},"models":[{"id":"tide-1","efforts":["low"]}]});
    let script = format!(
        "echo \"$#\" > args; cp \"$run/about\" about; printf '%s\\n' '{started}' '{ready}'"
    );
    let mut agent = Agent {
        session: Some("s-1".into()),
        ..Default::default()
    };
    let plan = crate::agents::tests::plan(&["read"]);
    agent.choice.agent = crate::agents::Other::read(&json!({"id":"reef","name":"Reef"}));
    let mut cmd = Command::new("/bin/sh");
    cmd.current_dir(&*data).env("AXIO_DIR", data.join("data"));
    cmd.args(["-c", &format!("run=\"$AXIO_DIR/runs/$1\"\n{script}")]);
    agent
        .start_other(cmd, Mode::ReadOnly, plan.who(), "go")
        .unwrap();
    // It only reads, but nobody else can check that.
    assert!(!agent.reviewing() && agent.needs_folder());
    let end = Instant::now() + Duration::from_secs(10);
    while agent.running() && Instant::now() < end {
        agent.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        !agent.needs_folder() && !agent.running(),
        "the turn has ended"
    );
    let args = fs::read_to_string(data.join("args")).unwrap();
    assert_eq!(args.trim(), "1", "its id and no session");
    let text = fs::read_to_string(data.join("about")).unwrap();
    assert!(text.contains("\"session\":\"s-1\""), "{text}");
}
