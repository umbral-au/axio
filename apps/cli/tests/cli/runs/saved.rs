//! Which turn the chat's log says a prompt is from.
use super::*;

/// The prompts in the log of the chat `id`.
fn prompts(w: &Workspace, id: &str) -> Vec<Value> {
    let log = w.get(&format!("data/sessions/{id}.jsonl"));
    let records = log.lines().map(|it| serde_json::from_str(it).unwrap());
    records
        .filter(|it: &Value| it["kind"] == "prompt")
        .map(|it| it["body"].clone())
        .collect()
}

#[test]
fn the_log_names_the_folder_of_each_desktop_turn_and_of_no_other() {
    let w = Workspace::new();
    let mut turn = begin(&w, "alone", json!([shell("env", "env")]), &[]);
    let events = turn.end();
    assert_eq!(result(&events)["outcome"], "completed", "{}", turn.errors());
    let first = turn.dir.file_name().unwrap().to_str().unwrap();
    let chat = events[0]["session"].as_str().unwrap();

    // A command of the turn finds no number that it could give to an Axio
    // of its own.
    #[cfg(unix)]
    {
        let mut outputs = events.iter().filter_map(|it| it["item"]["output"].as_str());
        let output = outputs.find(|it| it.contains("PATH=")).unwrap();
        assert!(!output.contains(first), "{output}");
    }
    w.put("script.json", r#"{"replies":[[{"text":"finished"}]]}"#);
    let mut own = axio_in(&w, &["--print", "--session", chat, "From a shell."]);
    let own = start(own.env(SCRIPT, w.0.join("script.json")))
        .wait_with_output()
        .unwrap();
    assert!(own.status.success(), "{}", text(&own.stderr));

    let dir = prepare(&w, "second", &about("read"));
    let mut turn = Turn {
        child: start(engine(&w, "second", &dir).args(["--session", chat])),
        dir,
    };
    assert_eq!(result(&turn.end())["outcome"], "completed");

    let runs: Vec<Value> = prompts(&w, chat)
        .iter()
        .map(|it| it["run"].clone())
        .collect();
    assert_eq!(json!(runs), json!([first, null, "second"]));
    let page = ["sessions", "export", chat, "--json", "--page", "latest"];
    let page = start(&mut axio_in(&w, &page)).wait_with_output().unwrap();
    let page: Value = serde_json::from_slice(&page.stdout).unwrap();
    let parts = page["parts"].as_array().unwrap().iter();
    let turns: Vec<_> = parts.map(|it| it["turn"].clone()).collect();
    assert_eq!(
        json!(turns),
        json!([first, first, null, null, "second", "second"])
    );
}
