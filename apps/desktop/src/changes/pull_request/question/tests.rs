//! The words of the question, and that what follows is what they said.
use super::super::sea::{Sea, all, home, listed, script, view, words};
use super::super::{Done, Plan, State, Stop, Trouble, Words, carry_out};
use super::{question, says, verb, yes};
use crate::changes::tests::Repo;
use crate::changes::write::Own;
use serde_json::{Value, json};
use std::fs;
use std::time::{Duration, Instant};

impl Sea {
    /// Starts it, waits until the push has got as far as `started`, and stops.
    fn stopped(&self, plan: &Plan, words: Option<&Words>) -> String {
        self.stopping(plan, words).unwrap_err().say()
    }
    fn stopping(&self, plan: &Plan, words: Option<&Words>) -> Result<Done, Trouble> {
        let stop = Stop::default();
        std::thread::scope(|s| {
            let work = s.spawn(|| carry_out(&self.tools, plan, words, &stop, &|_| Own::default()));
            let end = Instant::now() + Duration::from_secs(20);
            while !self.file("started").exists() {
                assert!(Instant::now() < end && !work.is_finished());
                std::thread::sleep(Duration::from_millis(5));
            }
            let from = Instant::now();
            stop.now();
            let result = work.join().unwrap();
            assert!(from.elapsed() < Duration::from_secs(10));
            result
        })
    }
}

fn half(done: Result<Done, Trouble>) -> (String, Trouble) {
    match done.unwrap() {
        Done::Pushed { say, why } => (say, why),
        Done::All { say, .. } => panic!("opened: {say}"),
    }
}

#[test]
fn a_plan_names_everything_that_would_leave_and_what_stays() {
    let sea = Sea::new();
    sea.commit("docs: explain the moon", "");
    sea.work.write("story.txt", "two\n");
    sea.work.write("new.txt", "new\n");
    let plan = sea.plan();
    assert_eq!((plan.branch(), plan.commits()), ("tide-fix", 2));
    assert_eq!(plan.words().title, "feat: follow the tide");
    assert_eq!(
        plan.words().text,
        "- feat: follow the tide\n- docs: explain the moon"
    );
    let ids = sea.work.git(&["log", "--format=%h", "--abbrev=10", "-2"]);
    let ids: Vec<_> = ids.lines().collect();
    let folder = sea.work.0.file_name().unwrap().to_string_lossy();
    let from = format!(
        "From: tide-fix in the folder {folder}, at commit {}.",
        ids[0]
    );
    let first = format!("• {} docs: explain the moon", ids[0]);
    let second = format!("• {} feat: follow the tide", ids[1]);
    let expected = [
        from.as_str(),
        "To: tide-fix in example/project on github.example, which is public. Everyone can read it.",
        "2 commits go out:",
        &first,
        &second,
        "The pull request asks to merge them into main. Its title and text go to GitHub too.",
        "Not committed, so staying on this computer: 2 changed files.",
        "gh 2.63.2 is signed in as tide-keeper.",
    ];
    assert_eq!(says(&plan, 5), expected);
    assert_eq!(says(&plan, 1)[3..5], [first.as_str(), "and 1 more"]);
    assert_eq!(verb(&plan), "Push and open");
    let (title, detail) = question(&plan);
    assert_eq!(title, "Push tide-fix and open a pull request?");
    assert_eq!(detail, expected.join("\n"));
    // Nothing was sent yet, and the token was never asked for.
    assert_eq!(sea.there("tide-fix"), None);
    assert!(!sea.asked().contains("POST") && !sea.asked().contains("token"));
}

#[test]
fn a_fork_opens_its_pull_request_where_it_came_from() {
    let sea = Sea::new();
    sea.answers("home", &home(Some("example/project")));
    let plan = sea.plan();
    assert_eq!(plan.place().head.full(), "tide-keeper/project");
    assert!(
        says(&plan, 5)
            .iter()
            .any(|line| line.starts_with("The pull request opens in example/project, which"))
    );
    sea.carry_out(&plan, Some(&words())).unwrap();
    let sent: Value = serde_json::from_slice(&fs::read(sea.file("sent")).unwrap()).unwrap();
    assert_eq!(sent["head"], "tide-keeper:tide-fix");
    assert!(
        sea.asked()
            .contains("--method POST repos/example/project/pulls")
    );
}

#[test]
fn only_what_the_remote_has_now_is_left_out_of_the_count() {
    let sea = Sea::new();
    let line = |plan: &Plan, start: &str| {
        let lines = says(plan, 5);
        assert!(lines.iter().any(|l| l.starts_with(start)), "{lines:?}");
    };
    // Its first commit was on the remote once, in a branch that is gone now.
    sea.work
        .git(&["update-ref", "refs/remotes/origin/gone", "tide-fix"]);
    sea.commit("fix: a second one", "");
    let plan = sea.plan();
    assert_eq!(plan.commits(), 2);
    line(&plan, "2 commits go out:");

    // An old copy of main has this work, but main itself was put back.
    sea.work
        .git(&["update-ref", "refs/remotes/origin/main", "HEAD~1"]);
    assert_eq!(sea.plan().commits(), 2);

    // Main has moved to a commit that isn't here, so only the old copy is
    // left to count against, and that may miss some.
    let far = Repo::new();
    far.write("far.txt", "far\n");
    far.commit();
    let bare = sea.out.0.join("remote.git").display().to_string();
    far.git(&["push", "-q", "--force", &bare, "main"]);
    let plan = sea.plan();
    assert_eq!((plan.commits(), plan.floor()), (1, true));
    line(&plan, "At least 1 commit goes out:");
    let (_, say) = all(sea.carry_out(&plan, Some(&words())).unwrap());
    assert!(
        say.starts_with("Pushed at least 1 commit to example/project and opened"),
        "{say}"
    );

    // Once the branch is there, its own tip gives a sure number.
    sea.commit("fix: a third one", "");
    let plan = sea.plan();
    assert_eq!((plan.commits(), plan.floor()), (1, false));
    line(&plan, "1 commit goes out:");
}

#[test]
fn a_hook_is_named_before_it_runs_and_can_stop_the_push() {
    let sea = Sea::new();
    let hook = sea.work.0.join(".git/hooks/pre-push");
    script(&hook, "echo 'The tide test failed.' >&2\nexit 1\n");
    let plan = sea.plan();
    let said = says(&plan, 5).join(" ");
    assert!(
        said.contains("a program that can do whatever you can: .git/hooks/pre-push."),
        "{said}"
    );
    let said = sea.carry_out(&plan, Some(&words())).unwrap_err().say();
    assert_eq!(
        said,
        "The pre-push hook stopped the push. Nothing arrived on GitHub. It said: The tide test failed."
    );
    assert_eq!(sea.there("tide-fix"), None);
    script(&hook, "touch \"$HOME/ran\"\n");
    sea.carry_out(&sea.plan(), Some(&words())).unwrap();
    assert!(sea.out.0.join("ran").exists());
}

#[test]
fn a_push_stopped_in_the_middle_says_whether_it_arrived() {
    let sea = Sea::new();
    let plan = sea.plan();
    sea.does("receive", "touch \"$here/started\"; sleep 30");
    assert_eq!(
        sea.stopped(&plan, Some(&words())),
        "Stopped, but the commits could still arrive on GitHub. Look again before you push once more."
    );
    assert_eq!(sea.there("tide-fix"), None);

    fs::remove_file(sea.file("started")).unwrap();
    sea.does(
        "receive",
        "git receive-pack \"$here/../remote.git\"; touch \"$here/started\"; sleep 30",
    );
    // It had arrived, and that wins over the stop.
    let (said, why) = half(sea.stopping(&plan, Some(&words())));
    assert_eq!(
        said,
        "Pushed. You stopped before the pull request was opened."
    );
    assert_eq!(why, Trouble::Stopped);
    assert_eq!(sea.there("tide-fix"), Some(sea.head()));
    assert!(!sea.asked().contains("POST"));
    // The next look knows it, and offers only what is left to do.
    let plan = sea.plan();
    assert_eq!(
        (plan.pushes(), plan.commits(), verb(&plan).as_str()),
        (false, 0, "Open pull request")
    );

    sea.commit("fix: again", "");
    let plan = sea.plan();
    fs::remove_file(sea.file("started")).unwrap();
    sea.does("receive", "touch \"$here/started\"; sleep 30");
    sea.does("upload", "exit 1");
    assert_eq!(
        sea.stopped(&plan, Some(&words())),
        "Axio can’t tell whether the push arrived. Look again before you push once more."
    );
}

#[test]
fn pushing_and_opening_are_two_results_and_only_the_second_is_tried_again() {
    let sea = Sea::new();
    script(
        &sea.work.0.join(".git/hooks/pre-push"),
        "echo run >> \"$HOME/runs\"\n",
    );
    let mut plan = sea.plan();
    let opens = fs::read_to_string(sea.file("open")).unwrap();
    sea.does(
        "open",
        "cat > /dev/null; echo 'gh: Draft pull requests are not supported (HTTP 422)' >&2; exit 1",
    );
    let (said, _) = half(sea.carry_out(&plan, Some(&words())));
    assert!(
        said.starts_with("Pushed. The pull request couldn’t be opened: GitHub didn’t do that."),
        "{said}"
    );
    assert!(said.contains("Draft pull requests are not supported"));
    assert_eq!(sea.there("tide-fix"), Some(sea.head()));

    // From here on nothing can be pushed, and nothing needs to be.
    plan.pushed();
    assert_eq!(question(&plan).0, "Open a pull request for tide-fix?");
    assert!(!says(&plan, 5).join(" ").contains("hook"));
    sea.does("receive", "exit 1");
    // Signed out in the middle, so not even the second look works.
    let finds = fs::read_to_string(sea.file("find")).unwrap();
    sea.does(
        "open",
        "cat > /dev/null; echo 'exit 4' > \"$here/find\"; exit 4",
    );
    let (said, why) = half(sea.carry_out(&plan, Some(&words())));
    assert!(
        said.starts_with("Axio can’t tell whether the pull request was opened:"),
        "{said}"
    );
    assert_eq!(
        why.sign_in().unwrap(),
        "gh auth login --hostname github.example"
    );

    sea.does("find", &finds);
    sea.does("open", &opens);
    let (pull, say) = all(sea.carry_out(&plan, Some(&words())).unwrap());
    assert_eq!(pull.number, 12);
    assert_eq!(say, "Opened pull request #12 in example/project.");
    assert_eq!(fs::read_to_string(sea.out.0.join("runs")).unwrap(), "run\n");
}

#[test]
fn an_open_pull_request_is_shown_and_takes_more_commits() {
    let sea = Sea::new();
    sea.publish("tide-fix");
    let on_github = |state: &str| {
        let mut row = view(12);
        row["headRefOid"] = sea.there("tide-fix").into();
        row["state"] = state.into();
        sea.answers("view", &row);
        let state = if state == "OPEN" { "open" } else { "closed" };
        // The same branch name in somebody's fork is another branch.
        sea.answers(
            "find",
            &json!([
                listed(30, "open", "stranger"),
                listed(12, state, "Example"),
                listed(3, "closed", "example")
            ]),
        );
    };
    on_github("OPEN");
    let looked = sea.look().unwrap();
    assert_eq!(looked.pull.as_ref().unwrap().number, 12);
    assert_eq!(looked.glance.ahead, Some(0));
    assert!(
        looked
            .plan
            .unwrap_err()
            .say()
            .starts_with("GitHub already has every commit")
    );

    sea.commit("fix: a second one", "");
    let looked = sea.look().unwrap();
    assert_eq!(looked.glance.ahead, Some(1));
    let plan = looked.plan.unwrap();
    assert_eq!(
        (verb(&plan).as_str(), yes(&plan)),
        ("Push 1 commit", "Push")
    );
    assert!(says(&plan, 5).contains(&"They join pull request #12 into main.".to_owned()));
    assert_eq!(question(&plan).0, "Push 1 commit to pull request #12?");
    let (_, say) = all(sea.carry_out(&plan, None).unwrap());
    assert_eq!(
        say,
        "Pushed 1 commit to example/project, for pull request #12."
    );
    assert_eq!(sea.there("tide-fix"), Some(sea.head()));

    // It is merged between the review and the click.
    on_github("OPEN");
    sea.commit("fix: a third one", "");
    let plan = sea.plan();
    let before = sea.there("tide-fix");
    on_github("MERGED");
    let said = sea.carry_out(&plan, None).unwrap_err().say();
    assert!(
        said.starts_with("Pull request #12 is no longer open."),
        "{said}"
    );
    assert_eq!(sea.there("tide-fix"), before);
    // A merged one is shown, and new commits can have another.
    let looked = sea.look().unwrap();
    assert_eq!(looked.pull.unwrap().state, State::Merged);
    assert_eq!(verb(&looked.plan.unwrap()), "Push and open");
}
