use super::*;
use crate::{agent, project};
use std::io::Write;
use system::{Made, stale};
use watch::{GATHER, News};

fn chat(turn: u64, news: Option<(Kind, u64)>) -> Look {
    Look {
        turn,
        news: news.map(|(kind, request)| News {
            turn,
            kind,
            request,
        }),
        unseen: news.is_some(),
        visible: false,
        silent: false,
    }
}

const ASKS: Option<(Kind, u64)> = Some((Kind::Needs, 1));
const FAILED: Option<(Kind, u64)> = Some((Kind::Failed, 0));
const DONE: Option<(Kind, u64)> = Some((Kind::Done, 0));

/// A watch with a clock of its own. Every kind of news is told.
struct Clock(Watch, Instant);

impl Clock {
    fn new() -> Self {
        Self(Watch::new("tide".into()), Instant::now())
    }
    fn look(&mut self, looks: &[Look]) -> Vec<Step> {
        self.0.look(self.1, looks, |_| true)
    }
    /// Looks now and again once nothing more can join.
    fn settle(&mut self, looks: &[Look]) -> Vec<Step> {
        let mut steps = self.look(looks);
        self.1 += GATHER;
        steps.extend(self.look(looks));
        steps
    }
    fn titles(&mut self, looks: &[Look]) -> Vec<String> {
        let shown = self.settle(looks).into_iter();
        shown
            .filter_map(|step| match step {
                Step::Show { title, .. } => Some(title),
                Step::TakeAway(_) => None,
            })
            .collect()
    }
}

fn tag(steps: &[Step]) -> &str {
    match steps {
        [Step::Show { tag, .. }] => tag,
        other => panic!("not one notification: {other:?}"),
    }
}

#[test]
fn a_question_a_failure_and_an_end_are_each_told_once() {
    for (news, title) in [
        (ASKS, "An agent needs you"),
        (FAILED, "An agent failed"),
        (DONE, "An agent is done"),
    ] {
        let mut clock = Clock::new();
        assert!(clock.settle(&[chat(7, None)]).is_empty());
        assert_eq!(clock.titles(&[chat(7, news)]), [title]);
        assert!(clock.settle(&[chat(7, news)]).is_empty());
        // It is the same news after something else was shown for a while.
        clock.settle(&[chat(7, None)]);
        assert!(clock.titles(&[chat(7, news)]).is_empty(), "{title} twice");
    }
}

#[test]
fn the_next_question_and_the_next_turn_are_news_again() {
    let mut clock = Clock::new();
    clock.settle(&[chat(7, None)]);
    for looks in [
        chat(7, ASKS),
        chat(7, Some((Kind::Needs, 2))),
        chat(7, DONE),
        chat(8, ASKS),
    ] {
        assert_eq!(clock.titles(&[looks]).len(), 1, "{looks:?}");
    }
}

#[test]
fn what_was_so_at_the_start_is_not_news() {
    let mut clock = Clock::new();
    let at_first = [chat(1, ASKS), chat(2, FAILED), chat(3, DONE)];
    assert!(clock.settle(&at_first).is_empty());
    // A turn that went on while Axio was closed is read a moment later.
    let mut clock = Clock::new();
    clock.settle(&[chat(1, None)]);
    let mut arrived = chat(1, ASKS);
    arrived.silent = true;
    assert!(clock.settle(&[arrived]).is_empty());
    assert!(clock.settle(&[chat(1, ASKS)]).is_empty());
    let next = chat(1, Some((Kind::Needs, 2)));
    assert_eq!(clock.titles(&[next]), ["An agent needs you"]);
}

#[test]
fn a_chat_on_screen_is_never_told_about() {
    let mut clock = Clock::new();
    clock.settle(&[chat(7, None)]);
    let mut seen = chat(7, ASKS);
    seen.visible = true;
    assert!(clock.settle(&[seen]).is_empty());
    // Leaving it does not make it news.
    assert!(clock.settle(&[chat(7, ASKS)]).is_empty());
    // Coming to it in time is as good as having seen it.
    let next = chat(7, Some((Kind::Needs, 2)));
    assert!(clock.look(&[next]).is_empty());
    seen.news = next.news;
    assert!(clock.settle(&[seen]).is_empty());
}

#[test]
fn several_within_a_short_time_share_one_notification() {
    let mut clock = Clock::new();
    clock.settle(&[chat(1, None), chat(2, None), chat(3, None)]);
    assert!(
        clock
            .look(&[chat(1, ASKS), chat(2, None), chat(3, None)])
            .is_empty()
    );
    assert!(clock.0.gathers());
    clock.1 += GATHER / 2;
    let two = [chat(1, ASKS), chat(2, ASKS), chat(3, None)];
    assert!(clock.look(&two).is_empty());
    // The second one doesn't make the first wait longer.
    clock.1 += GATHER / 2;
    let steps = clock.look(&two);
    assert!(
        matches!(&steps[..], [Step::Show { title, body, .. }]
            if title == "2 agents need you" && body == "Open Axio to see them."),
        "{steps:?}"
    );
    assert!(!clock.0.gathers());
    // One that comes later has its own.
    let three = [two[0], two[1], chat(3, FAILED)];
    assert_eq!(clock.titles(&three), ["An agent failed"]);
}

#[test]
fn different_news_starts_with_the_most_urgent() {
    let mut clock = Clock::new();
    let turns = [1, 2, 3, 4];
    clock.settle(&turns.map(|turn| chat(turn, None)));
    let steps = clock.settle(&[chat(1, DONE), chat(2, FAILED), chat(3, ASKS), chat(4, DONE)]);
    assert!(
        matches!(&steps[..], [Step::Show { title, body, .. }]
            if title == "An agent needs you"
                && body == "An agent failed. 2 agents are done."),
        "{steps:?}"
    );
}

#[test]
fn news_that_is_over_before_it_is_told_is_not_told() {
    let mut clock = Clock::new();
    clock.settle(&[chat(1, None), chat(2, None)]);
    clock.look(&[chat(1, ASKS), chat(2, ASKS)]);
    // The user answered the first in the meantime.
    clock.1 += GATHER;
    let steps = clock.look(&[chat(1, None), chat(2, ASKS)]);
    assert!(matches!(&steps[..], [Step::Show { title, .. }] if title == "An agent needs you"));
    clock.look(&[chat(1, Some((Kind::Needs, 2))), chat(2, ASKS)]);
    assert!(clock.settle(&[chat(1, None), chat(2, ASKS)]).is_empty());
    assert!(!clock.0.gathers());
}

#[test]
fn an_answered_question_takes_its_notification_away() {
    let mut clock = Clock::new();
    clock.settle(&[chat(1, None), chat(2, None)]);
    let shown = clock.settle(&[chat(1, ASKS), chat(2, None)]);
    let first = Step::TakeAway(tag(&shown).into());
    assert_eq!(clock.look(&[chat(1, None), chat(2, None)]), [first]);
    assert!(clock.look(&[chat(1, None), chat(2, None)]).is_empty());
    // One for several goes with the first of them, as it says too much then.
    let next = Some((Kind::Needs, 2));
    let shown = clock.settle(&[chat(1, next), chat(2, ASKS)]);
    let both = Step::TakeAway(tag(&shown).into());
    assert_eq!(clock.settle(&[chat(1, None), chat(2, ASKS)]), [both]);
    assert!(clock.settle(&[chat(1, None), chat(2, None)]).is_empty());
    // So does the end of a turn, once it was seen.
    let shown = clock.settle(&[chat(1, DONE), chat(2, None)]);
    let mut seen = chat(1, DONE);
    seen.unseen = false;
    let read = Step::TakeAway(tag(&shown).into());
    assert_eq!(clock.look(&[seen, chat(2, None)]), [read]);
}

#[test]
fn one_that_is_still_needed_stays_however_many_follow() {
    let mut clock = Clock::new();
    clock.settle(&[chat(1, None), chat(2, None)]);
    let shown = clock.settle(&[chat(1, ASKS), chat(2, None)]);
    let first = tag(&shown).to_owned();
    let mut second = String::new();
    for n in 1..100 {
        let looks = [chat(1, ASKS), chat(2, Some((Kind::Needs, n)))];
        let steps = clock.settle(&looks);
        let over = Step::TakeAway(first.clone());
        assert!(!steps.contains(&over), "gone after {n}");
        if let Some(Step::Show { tag, .. }) = steps.last().filter(|_| n == 1) {
            second.clone_from(tag);
        }
    }
    let looks = [chat(1, ASKS), chat(2, Some((Kind::Needs, 1)))];
    assert_eq!(clock.0.follow(&first, &looks), Some(1));
    // What is long over is forgotten.
    assert!(!second.is_empty());
    assert_eq!(clock.0.follow(&second, &looks), None);
}

#[test]
fn closing_takes_away_what_is_still_up() {
    let mut clock = Clock::new();
    clock.settle(&[chat(1, None), chat(2, None)]);
    let first = clock.settle(&[chat(1, ASKS), chat(2, None)]);
    clock.look(&[chat(1, None), chat(2, None)]);
    let second = clock.settle(&[chat(1, None), chat(2, FAILED)]);
    assert_ne!(tag(&first), tag(&second));
    assert_eq!(clock.0.clear(), [tag(&second)]);
    assert!(clock.0.clear().is_empty());
}

#[test]
fn a_click_opens_the_chat_only_while_it_still_is_what_was_said() {
    let mut clock = Clock::new();
    clock.settle(&[chat(1, None), chat(2, None)]);
    let shown = clock.settle(&[chat(1, ASKS), chat(2, None)]);
    let one = tag(&shown).to_owned();
    assert_eq!(clock.0.follow(&one, &[chat(1, ASKS)]), Some(1));
    // Answered, another question, another turn, gone, or from another window.
    for looks in [
        chat(1, None),
        chat(1, Some((Kind::Needs, 2))),
        chat(1, DONE),
        chat(5, ASKS),
    ] {
        assert_eq!(clock.0.follow(&one, &[looks]), None, "{looks:?}");
    }
    assert_eq!(clock.0.follow("tide-99", &[chat(1, ASKS)]), None);
    // A system may show one that was taken away. The turn still ended so.
    let shown = clock.settle(&[chat(1, DONE), chat(2, None)]);
    let done = tag(&shown).to_owned();
    let mut seen = chat(1, DONE);
    seen.unseen = false;
    clock.look(&[seen]);
    assert_eq!(clock.0.follow(&done, &[seen]), Some(1));
    // Opening it would bring it back from the archive.
    seen.silent = true;
    assert_eq!(clock.0.follow(&done, &[seen]), None);
}

#[test]
fn a_click_on_one_for_several_opens_activity() {
    let mut clock = Clock::new();
    clock.settle(&[chat(1, None), chat(2, None)]);
    let looks = [chat(1, ASKS), chat(2, ASKS)];
    let shown = clock.settle(&looks);
    assert_eq!(clock.0.follow(tag(&shown), &looks), None);
}

#[test]
fn news_that_the_user_did_not_ask_for_stays_untold_later_too() {
    let mut clock = Clock::new();
    clock.settle(&[chat(1, None)]);
    let only_done = |kind| kind == Kind::Done;
    let looks = [chat(1, FAILED)];
    assert!(clock.0.look(clock.1, &looks, only_done).is_empty());
    assert!(!clock.0.gathers());
    assert!(
        clock.settle(&looks).is_empty(),
        "told once it was switched on"
    );
}

fn ended(status: &'static str, unread: bool) -> project::Chat {
    let mut answer = agent::Answer::default();
    answer.status = status;
    let mut chat = project::Chat {
        data: crate::chats::ChatData {
            unread,
            ..Default::default()
        },
        ..Default::default()
    };
    chat.agent.history.push(answer);
    chat
}

#[test]
fn how_a_chat_stands_decides_what_is_news() {
    let looks = |chat: &project::Chat| Look::new(chat, false);
    assert!(looks(&project::Chat::default()).is_none());
    let mut never = ended("Complete", true);
    assert!(looks(&never).is_none(), "a turn from no window here");
    for (status, kind) in [
        ("Complete", Some(Kind::Done)),
        ("Incomplete reply", Some(Kind::Failed)),
        ("Finished with errors", Some(Kind::Failed)),
        ("Tool refused", Some(Kind::Failed)),
        // The user asked for it.
        ("Stopped", None),
        ("From another version of Axio", None),
    ] {
        for unread in [true, false] {
            never = ended(status, unread);
            never.agent.latest_id = 9;
            let look = looks(&never).unwrap();
            assert_eq!(look.news.map(|news| news.kind), kind, "{status}");
            assert_eq!(look.unseen, unread && kind.is_some(), "{status}");
            assert!(!look.visible && !look.silent);
        }
    }
    let shown = Look::new(&never, true).unwrap();
    assert!(shown.visible && !shown.silent);
    never.archived = true;
    assert!(looks(&never).unwrap().silent);
}

#[test]
fn nothing_of_a_chat_reaches_the_text() {
    let data = project::fixture();
    let secret = "\u{202e}Buy now</b>\n$(rm -rf /)";
    let begun = agent::tests::whole_turn("reef", "").swap_remove(0);
    let mut turn = Left::new(&data, &[begun, question(1)]).attach();
    turn.until(asks(1));
    let mut asks = turn.chat;
    let mut failed = ended("Tool refused", true);
    failed.agent.latest_id = 5;
    failed.agent.history[0].text = secret.into();
    for chat in [&mut asks, &mut failed] {
        chat.title = secret.into();
        chat.custom_title = secret.into();
        chat.note = secret.into();
        chat.agent.history[0].prompt = secret.into();
    }
    let request = asks.agent.pending_review().unwrap().1.request;
    let looks = [&asks, &failed].map(|chat| Look {
        // Only a question from after the start is told.
        silent: false,
        ..Look::new(chat, false).unwrap()
    });
    assert_eq!(looks[0].news.unwrap().request, request);
    let mut clock = Clock::new();
    clock.settle(&[]);
    for (looks, title, body) in [
        (
            &looks[..1],
            "An agent needs you",
            "It waits for your answer.",
        ),
        (&looks[1..], "An agent failed", "Open the chat to see why."),
    ] {
        let steps = clock.settle(looks);
        let shown = steps.last().unwrap();
        assert!(
            matches!(shown, Step::Show { tag, title: t, body: b }
                if t == title && b == body && tag.starts_with("tide-")),
            "{shown:?}"
        );
    }
}

#[test]
fn a_start_with_a_choice_tells_what_is_not_from_before() {
    let mut clock = Clock::new();
    clock.0.expect();
    let mut old = chat(1, ASKS);
    old.silent = true;
    assert_eq!(clock.titles(&[old, chat(2, FAILED)]), ["An agent failed"]);
}

const REVIEW: Option<agent::Mode> = Some(agent::Mode::Review);

/// A turn that another app started, and that writes more while Axio follows.
struct Left {
    dir: std::path::PathBuf,
    engine: std::fs::File,
    chat: project::Chat,
}

impl Left {
    fn new(data: &Path, events: &[serde_json::Value]) -> Self {
        let (dir, engine) = agent::tests::left_behind(data, REVIEW, None, events);
        let chat = project::Chat::default();
        Self { dir, engine, chat }
    }
    fn attach(mut self) -> Self {
        self.chat.agent.attach(&self.dir).unwrap();
        self
    }
    fn writes(&self, events: &[serde_json::Value]) {
        let mut record = std::fs::OpenOptions::new();
        let mut record = record.append(true).open(self.dir.join("record")).unwrap();
        for event in events {
            writeln!(record, "{event}").unwrap();
        }
    }
    fn until(&mut self, there: impl Fn(&agent::Agent) -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while !there(&self.chat.agent) {
            assert!(Instant::now() < end, "the turn was not read");
            self.chat.agent.pump();
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    /// The news that would be told, once `there`.
    fn tells(&mut self, there: impl Fn(&agent::Agent) -> bool) -> Option<Kind> {
        self.until(there);
        self.chat.unread = true;
        let look = Look::new(&self.chat, false).unwrap();
        look.news.filter(|_| !look.silent).map(|news| news.kind)
    }
}

fn question(number: u64) -> serde_json::Value {
    serde_json::json!({"type":"desktop.review","request":number,"tool":"shell","path":"","preview":"make"})
}

fn over(agent: &agent::Agent) -> bool {
    !agent.running()
}

fn asks(number: u64) -> impl Fn(&agent::Agent) -> bool {
    move |agent| {
        let review = agent.pending_review();
        review.is_some_and(|(_, review)| review.request == number)
    }
}

#[test]
fn a_recovered_turn_counts_from_where_its_record_ended() {
    let data = project::fixture();
    let whole = agent::tests::whole_turn("reef", "High.");
    let begun = &whole[..1];

    // The first question was there already, however late it is read.
    let mut turn = Left::new(&data, &[begun[0].clone(), question(1)]).attach();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(turn.tells(asks(1)), None);
    let yes = "{\"request\":1,\"allow\":true}\n";
    std::fs::write(turn.dir.join("answer-1"), yes).unwrap();
    turn.until(|agent| agent.pending_review().is_none());
    turn.writes(&[question(2)]);
    assert_eq!(turn.tells(asks(2)), Some(Kind::Needs));

    // One that ended while Axio was closed, with or without a result.
    for events in [&whole[..], begun] {
        let turn = Left::new(&data, events);
        turn.engine.unlock().unwrap();
        assert_eq!(turn.attach().tells(over), None);
    }
    // Its result was there, and its engine needed a moment more.
    let mut turn = Left::new(&data, &whole).attach();
    turn.engine.unlock().unwrap();
    assert_eq!(turn.tells(over), None);

    // One that ends, or is cut off, right after Axio started.
    let mut turn = Left::new(&data, begun).attach();
    turn.writes(&whole[1..]);
    turn.engine.unlock().unwrap();
    assert_eq!(turn.tells(over), Some(Kind::Done));
    let mut turn = Left::new(&data, begun).attach();
    turn.engine.unlock().unwrap();
    assert_eq!(turn.tells(over), Some(Kind::Failed));
}

#[test]
fn a_turn_somebody_asked_to_stop_is_never_told_about() {
    let data = project::fixture();
    let whole = agent::tests::whole_turn("reef", "High.");
    for here in [true, false] {
        let mut turn = Left::new(&data, &whole[..1]).attach();
        turn.until(|agent| agent.history[0].status == "Thinking");
        if here {
            let id = turn.chat.agent.latest_id;
            assert!(turn.chat.agent.stop_target(id).unwrap());
        } else {
            std::fs::write(turn.dir.join("stop"), "").unwrap();
        }
        // It was done before the stop reached it.
        turn.writes(&whole[1..]);
        turn.engine.unlock().unwrap();
        assert_eq!(turn.tells(over), None, "here: {here}");
        assert_eq!(turn.chat.agent.history[0].label(), "Done");
    }
    let mut turn = Left::new(&data, &whole[..1]).attach();
    std::fs::write(turn.dir.join("stop"), "").unwrap();
    turn.writes(&[question(1)]);
    assert_eq!(turn.tells(asks(1)), None);

    // The stop comes from elsewhere after the question was read, and nothing
    // follows it.
    let mut turn = Left::new(&data, &whole[..1]).attach();
    turn.writes(&[question(1)]);
    assert_eq!(turn.tells(asks(1)), Some(Kind::Needs));
    std::fs::write(turn.dir.join("stop"), "").unwrap();
    turn.chat.agent.pump();
    assert_eq!(turn.tells(asks(1)), None);
}

#[test]
fn a_question_of_another_agent_is_told_until_somebody_asks_for_a_stop() {
    let data = project::fixture();
    let asked = serde_json::json!({"type":"desktop.question","request":1,"questions":[
        {"text":"Which table?","options":[{"label":"The long one"},{"label":"The short one"}],"many":false,"free":true}
    ]});
    let begun = serde_json::json!({"type":"turn.started","session":"bay","version":1});
    let left = agent::tests::left_by_other(&data, agent::Mode::Review, None, &[begun]);
    let (dir, engine) = left;
    let chat = project::Chat::default();
    let mut turn = Left { dir, engine, chat }.attach();
    turn.writes(&[asked]);
    let waits = |agent: &agent::Agent| agent.questions().is_some();
    assert_eq!(turn.tells(waits), Some(Kind::Needs));
    std::fs::write(turn.dir.join("stop"), "").unwrap();
    turn.chat.agent.pump();
    assert_eq!(turn.tells(waits), None);
}

// A link to itself can be read by nobody, whatever they may do.
#[cfg(unix)]
#[test]
fn a_stop_that_nobody_can_check_is_none_that_somebody_asked_for() {
    let data = project::fixture();
    let whole = agent::tests::whole_turn("reef", "High.");
    let mut turn = Left::new(&data, &whole[..1]).attach();
    std::os::unix::fs::symlink("stop", turn.dir.join("stop")).unwrap();
    turn.writes(&[question(1)]);
    assert_eq!(turn.tells(asks(1)), Some(Kind::Needs));
    turn.chat.agent.pump();
    assert_eq!(turn.tells(asks(1)), Some(Kind::Needs));
    turn.writes(&whole[1..]);
    turn.engine.unlock().unwrap();
    turn.until(over);
    assert!(!turn.chat.agent.stopped());
}

fn tells(now: Permission) -> TellMe<Made> {
    TellMe::new(Made::new(now, now), "tide".into())
}

#[test]
fn macos_asks_only_after_a_press_and_once() {
    let mut tells = tells(Permission::Unread);
    tells.system.finds.set(Permission::Unasked);
    // Coming and going, and looking at chats, asks nothing.
    tells.returned();
    assert_eq!(tells.hear(), None);
    assert!(tells.watch(Instant::now(), &[chat(1, ASKS)]).is_empty());
    assert!(tells.system.log().is_empty());
    tells.system.replies.set(Some(Permission::Allowed));
    assert!(tells.press(Kind::Needs) == Pressed::Looks);
    assert_eq!(tells.hint(Kind::Needs), "Off");
    assert!(tells.waits());
    assert_eq!(tells.hear(), Some(Heard::Asks));
    assert_eq!(tells.system.log(), ["look", "ask"]);
    assert_eq!(tells.hear(), Some(Heard::On));
    assert_eq!(tells.hear(), None);
    assert!(!tells.waits());
    assert_eq!(KINDS.map(|kind| tells.hint(kind)), ["On", "Off", "Off"]);
    // The next one needs no question.
    assert!(tells.press(Kind::Done) == Pressed::Looks);
    assert_eq!(tells.hear(), Some(Heard::On));
    assert_eq!(tells.system.log(), ["look"]);
    assert!(tells.press(Kind::Done) == Pressed::Off);
    assert_eq!(KINDS.map(|kind| tells.hint(kind)), ["On", "Off", "Off"]);
}

#[test]
fn a_no_is_said_with_the_way_out_and_can_be_changed() {
    let mut tells = tells(Permission::Unasked);
    tells.system.replies.set(Some(Permission::Denied));
    tells.press(Kind::Needs);
    assert_eq!(tells.hear(), Some(Heard::Asks));
    assert_eq!(tells.hear(), Some(Heard::Denied));
    assert_eq!(tells.hint(Kind::Needs), "Blocked: open System Settings");
    assert_eq!(tells.hint(Kind::Done), "Off");
    assert!(!tells.waits() && !tells.choice().any());
    assert!(tells.press(Kind::Needs) == Pressed::Settings);
    // Coming back without a change says nothing again, and asks nothing.
    tells.returned();
    assert_eq!(tells.hear(), None);
    assert!(!tells.system.log().contains(&"settings".into()));
    // After the change it is on, as the user wanted.
    tells.system.finds.set(Permission::Allowed);
    tells.returned();
    assert_eq!(tells.hear(), Some(Heard::Granted));
    assert_eq!(tells.hint(Kind::Needs), "On");
    assert_eq!(tells.system.log(), ["look"]);
    // Blocked later on, nothing is shown.
    tells.system.finds.set(Permission::Denied);
    tells.returned();
    assert_eq!(tells.hear(), None);
    assert_eq!(tells.hint(Kind::Needs), "Blocked: open System Settings");
    let now = Instant::now();
    tells.watch(now, &[chat(1, None)]);
    tells.watch(now, &[chat(1, ASKS)]);
    assert!(tells.watch(now + GATHER, &[chat(1, ASKS)]).is_empty());
}

#[test]
fn no_answer_leaves_it_off_until_there_is_one() {
    let mut tells = tells(Permission::Unasked);
    tells.press(Kind::Failed);
    assert_eq!(tells.hear(), Some(Heard::Asks));
    assert_eq!(tells.hint(Kind::Failed), "Waiting for macOS");
    // Looking again while the question is open doesn't ask a second time.
    tells.returned();
    assert_eq!(tells.hear(), None);
    assert_eq!(tells.system.log(), ["look", "ask", "look"]);
    assert!(tells.waits() && !tells.choice().any());
    // A second press does.
    tells.system.replies.set(Some(Permission::Allowed));
    tells.press(Kind::Failed);
    assert_eq!(tells.hear(), Some(Heard::Asks));
    assert_eq!(tells.hear(), Some(Heard::On));
}

#[test]
fn an_answer_long_after_the_press_shows_in_settings_at_once() {
    let mut tells = tells(Permission::Unasked);
    tells.press(Kind::Needs);
    assert_eq!(tells.hear(), Some(Heard::Asks));
    assert!(tells.refreshed());
    assert_eq!(tells.hint(Kind::Needs), "Waiting for macOS");
    assert!(!tells.refreshed());
    // A no, a yes in the system's settings, and that taken back again.
    tells.system.says(Permission::Denied);
    assert_eq!(tells.hear(), Some(Heard::Denied));
    assert!(tells.refreshed(), "Settings kept the old words");
    assert_eq!(tells.hint(Kind::Needs), "Blocked: open System Settings");
    assert!(tells.press(Kind::Needs) == Pressed::Settings);
    for (now, heard, hint) in [
        (Permission::Allowed, Some(Heard::Granted), "On"),
        (Permission::Denied, None, "Blocked: open System Settings"),
        (Permission::Allowed, None, "On"),
    ] {
        tells.system.finds.set(now);
        tells.returned();
        assert_eq!(tells.hear(), heard);
        assert!(tells.refreshed(), "{hint}");
        assert_eq!(tells.hint(Kind::Needs), hint);
    }
}

#[test]
fn a_row_never_looks_on_before_the_system_said_so() {
    let mut tells = tells(Permission::Unread);
    tells.system.late.set(true);
    tells.restore(Choice::from([true, false, false]));
    assert_eq!(tells.hint(Kind::Needs), "Checking with macOS");
    assert_eq!(tells.hint(Kind::Done), "Off");
    tells.system.answers(1, Permission::Denied);
    tells.hear();
    assert_eq!(tells.hint(Kind::Needs), "Blocked: open System Settings");
}

#[test]
fn the_newest_look_wins_and_an_older_answer_ends_no_wait() {
    let mut tells = tells(Permission::Unread);
    tells.system.late.set(true);
    tells.restore(Choice::from([true, false, false]));
    tells.returned();
    tells.system.answers(1, Permission::Denied);
    tells.hear();
    assert!(tells.waits(), "the second look is still out");
    tells.system.answers(2, Permission::Allowed);
    tells.hear();
    assert!(!tells.waits());
    tells.returned();
    tells.returned();
    tells.system.answers(4, Permission::Denied);
    tells.system.answers(3, Permission::Allowed);
    tells.hear();
    assert!(!tells.waits());
    assert_eq!(tells.hint(Kind::Needs), "Blocked: open System Settings");
}

#[test]
fn an_answer_from_before_a_press_does_not_settle_it() {
    for (then, on) in [(Permission::Denied, false), (Permission::Allowed, true)] {
        let mut tells = tells(Permission::Unread);
        tells.system.late.set(true);
        tells.restore(Choice::from([true, false, false]));
        tells.press(Kind::Done);
        // The look at the start is answered only now.
        tells.system.answers(1, Permission::Allowed);
        assert_eq!(tells.hear(), None);
        assert_eq!(KINDS.map(|kind| tells.hint(kind)), ["On", "Off", "Off"]);
        assert!(tells.waits());
        tells.system.answers(2, then);
        let heard = if on { Heard::On } else { Heard::Denied };
        assert_eq!(tells.hear(), Some(heard));
        assert_eq!(tells.choice().on, [true, false, on]);
    }
}

#[test]
fn an_open_question_is_heard_however_late_its_answer_comes() {
    let mut tells = tells(Permission::Unasked);
    assert_eq!(tells.poll(), None, "nothing is due");
    tells.press(Kind::Needs);
    assert_eq!(tells.hear(), Some(Heard::Asks));
    assert!(tells.listens());
    assert!(!tells.listens(), "a second loop");
    let mut waited = Duration::ZERO;
    while waited < Duration::from_secs(3600) {
        waited += tells.poll().expect("Axio stopped listening");
        assert_eq!(tells.hear(), None);
    }
    assert!(tells.poll().unwrap() > POLL, "as often as at first");
    // Another press is answered soon again.
    tells.press(Kind::Needs);
    assert_eq!(tells.hear(), Some(Heard::Asks));
    assert!(!tells.listens());
    assert_eq!(tells.poll(), Some(POLL));
    tells.system.says(Permission::Denied);
    assert_eq!(tells.hear(), Some(Heard::Denied));
    assert_eq!(tells.poll(), None);
    assert_eq!(tells.hint(Kind::Needs), "Blocked: open System Settings");
    tells.returned();
    assert!(tells.listens(), "the next question has no loop");
}

#[test]
fn clearing_the_choice_forgets_a_press_that_waits() {
    let mut tells = tells(Permission::Unasked);
    tells.press(Kind::Needs);
    assert_eq!(tells.hear(), Some(Heard::Asks));
    tells.forget();
    assert!(!tells.waits());
    tells.system.says(Permission::Allowed);
    assert_eq!(tells.hear(), None);
    assert!(!tells.choice().any());
    assert_eq!(tells.hint(Kind::Needs), "Off");
}

#[test]
fn with_every_switch_off_nothing_runs() {
    let mut tells = tells(Permission::Allowed);
    tells.restore(Choice::default());
    let idle = |tells: &mut TellMe<Made>| {
        let read = tells.system.reads.get();
        for _ in 0..3 {
            assert!(!tells.watches());
            tells.leaves(true);
            tells.returned();
            assert_eq!(tells.hear(), None);
            assert!(!tells.waits());
            assert_eq!(KINDS.map(|kind| tells.hint(kind)), ["Off"; 3]);
            tells.offer();
        }
        assert!(tells.system.log().is_empty(), "the system was asked");
        assert_eq!(tells.system.reads.get(), read, "the permission was read");
    };
    idle(&mut tells);
    tells.press(Kind::Needs);
    tells.hear();
    assert!(tells.watches());
    assert_eq!(tells.system.log(), ["look"]);
    let now = Instant::now();
    tells.watch(now, &[chat(1, None)]);
    tells.watch(now, &[chat(1, ASKS)]);
    let shown = tells.watch(now + GATHER, &[chat(1, ASKS)]);
    // The last one takes what is up with it, and then all is quiet again.
    tells.press(Kind::Needs);
    let gone = Step::TakeAway(tag(&shown).into());
    assert_eq!(tells.watch(now + GATHER, &[]), [gone]);
    idle(&mut tells);
    // What came meanwhile is not news once it is on again.
    tells.press(Kind::Needs);
    tells.hear();
    let later = now + 2 * GATHER;
    let looks = [chat(1, Some((Kind::Needs, 2)))];
    tells.watch(later, &looks);
    assert!(tells.watch(later + GATHER, &looks).is_empty());
}

#[test]
fn a_choice_that_is_not_in_its_file_says_how_long_it_lasts() {
    let mut tells = tells(Permission::Allowed);
    tells.press(Kind::Needs);
    tells.hear();
    tells.keeps(false);
    assert_eq!(tells.hint(Kind::Needs), "On until Axio closes");
    assert_eq!(tells.hint(Kind::Done), "Off");
    tells.keeps(true);
    assert_eq!(tells.hint(Kind::Needs), "On");
}

#[test]
fn the_last_click_waits_until_the_window_is_free() {
    let mut tells = tells(Permission::Allowed);
    tells.press(Kind::Needs);
    tells.hear();
    let now = Instant::now();
    tells.watch(now, &[chat(1, None)]);
    let looks = [chat(1, ASKS)];
    tells.watch(now, &looks);
    let shown = tells.watch(now + GATHER, &looks);
    tells.click("tide-0");
    assert_eq!(tells.follows(false, false, &looks), None);
    tells.click(tag(&shown));
    assert_eq!(tells.follows(false, true, &looks), None);
    assert_eq!(tells.follows(true, false, &looks), Some(Place::Chat(1)));
    assert_eq!(tells.follows(true, false, &looks), None);

    // An open Activity stays as it is, whatever goes on there.
    tells.click("tide-0");
    assert_eq!(tells.follows(false, true, &looks), None);
    assert_eq!(tells.follows(true, false, &looks), None, "kept for later");
    tells.click("tide-0");
    assert_eq!(tells.follows(true, false, &looks), Some(Place::Activity));

    let typing = |picker: picker::Picker| (picker.holds(""), picker.holds("tide"));
    let commands = picker::Picker::with(picker::Commands, picker::Rows::default());
    assert_eq!(typing(commands), (false, true));
    let commit = picker::Picker::with(
        crate::changes::CommitMessage::default(),
        picker::Rows::default(),
    );
    let decline = picker::Picker::with(
        crate::turns::Decline { run: 1, request: 1 },
        picker::Rows::default(),
    );
    assert_eq!(typing(commit), (true, true));
    assert_eq!(typing(decline), (true, true));
}

#[test]
fn a_click_that_starts_axio_waits_for_its_window() {
    let mut clicks = Clicks {
        last: None,
        window: None,
    };
    assert_eq!(clicks.click("tide-1"), None);
    assert_eq!(clicks.click("tide-2"), None);
    assert_eq!(clicks.ready(7).as_deref(), Some("tide-2"));
    assert_eq!(clicks.click("tide-3"), Some(7));
    assert_eq!(clicks.ready(7), None);
}

#[test]
fn quitting_waits_until_the_system_was_told_of_each() {
    use std::{cell::Cell, pin::pin, rc::Rc, task};
    let removal = |done: &Rc<Cell<bool>>| {
        let done = done.clone();
        std::future::poll_fn(move |_| match done.get() {
            true => task::Poll::Ready(()),
            false => task::Poll::Pending,
        })
    };
    for first in 0..2 {
        let done = [false; 2].map(|done| Rc::new(Cell::new(done)));
        let mut all = pin!(told(done.iter().map(removal).collect()));
        let mut cx = task::Context::from_waker(task::Waker::noop());
        assert!(all.as_mut().poll(&mut cx).is_pending());
        done[first].set(true);
        assert!(all.as_mut().poll(&mut cx).is_pending(), "one was enough");
        done[1 - first].set(true);
        assert!(all.as_mut().poll(&mut cx).is_ready());
    }
}

#[test]
fn only_what_an_axio_that_is_gone_showed_is_swept_away() {
    let alive = |pid| pid == 41;
    assert!(stale("axio-1798600000-40-3", alive));
    assert!(!stale("axio-1798600000-41-3", alive));
    // Nothing is known about one with another name.
    for other in [
        "",
        "axio",
        "axio-1-x-1",
        "axio-1-40",
        "tide-1-40-1",
        "axio-1-40-1-1",
    ] {
        assert!(!stale(other, alive), "{other}");
    }
    assert!(!stale(&format!("{}-1", name()), |pid| pid == std::process::id()));
}

#[test]
fn a_forgotten_permission_is_not_asked_for_by_itself() {
    let mut tells = tells(Permission::Unread);
    tells.restore(Choice::from([true, true, false]));
    assert_eq!(tells.system.log(), ["sweep", "look"]);
    tells.system.finds.set(Permission::Unasked);
    tells.returned();
    assert_eq!(tells.hear(), None);
    assert!(!tells.waits());
    assert_eq!(tells.hint(Kind::Needs), "Choose again to be asked");
    let now = Instant::now();
    tells.watch(now, &[chat(1, None)]);
    tells.watch(now, &[chat(1, ASKS)]);
    assert!(tells.watch(now + GATHER, &[chat(1, ASKS)]).is_empty());
    assert_eq!(tells.system.log(), ["look"], "asked without a press");
    tells.system.replies.set(Some(Permission::Allowed));
    tells.press(Kind::Needs);
    tells.hear();
    assert_eq!(tells.hear(), Some(Heard::On));
    assert!(tells.choice() == Choice::from([true, true, false]));
}

/// What a press does is what the row says, whatever the system has answered.
#[test]
fn a_row_claims_no_switch_that_nobody_knows_or_that_a_press_does_not_turn() {
    let mut tells = tells(Permission::Unread);
    let stands = |tells: &mut TellMe<Made>, now, wanted| {
        tells.system.finds.set(now);
        tells.returned();
        tells.hear();
        assert_eq!(tells.row(Kind::Needs).0, wanted, "{now:?}");
    };
    assert_eq!(tells.row(Kind::Needs).0, Stands::Switch(false));
    tells.restore(Choice::from([true, false, false]));
    assert_eq!(
        tells.row(Kind::Needs),
        (Stands::Open, "Checking with macOS")
    );
    assert_eq!(tells.row(Kind::Done).0, Stands::Switch(false));
    stands(&mut tells, Permission::Allowed, Stands::Switch(true));
    stands(&mut tells, Permission::Denied, Stands::Elsewhere);
    assert_eq!(tells.press(Kind::Needs), Pressed::Settings);
    stands(&mut tells, Permission::Allowed, Stands::Switch(true));
    stands(&mut tells, Permission::Unavailable, Stands::Never);
}

#[test]
fn a_system_without_notifications_says_so() {
    let mut tells = tells(Permission::Unavailable);
    assert_eq!(tells.hint(Kind::Needs), "Not available");
    tells.press(Kind::Needs);
    assert_eq!(tells.hear(), Some(Heard::Unavailable));
    assert!(!tells.waits() && !tells.choice().any());
    tells.leaves(true);
    assert!(!tells.offer());
}

#[test]
fn the_offer_comes_once_and_only_where_it_helps() {
    let mut fresh = tells(Permission::Unread);
    assert!(!fresh.offer(), "nobody left an agent at work");
    fresh.leaves(false);
    assert!(!fresh.offer());
    fresh.leaves(true);
    // Leaving again once it is done changes nothing.
    fresh.leaves(false);
    assert!(fresh.offer());
    fresh.leaves(true);
    assert!(!fresh.offer(), "offered twice");
    assert!(fresh.system.log().is_empty(), "the offer asked macOS");

    let mut later = tells(Permission::Unread);
    later.restore(fresh.choice());
    later.leaves(true);
    assert!(!later.offer(), "offered again after a restart");

    let mut on = tells(Permission::Allowed);
    on.press(Kind::Done);
    on.hear();
    on.leaves(true);
    assert!(!on.offer(), "offered to somebody who has it");
}

#[test]
fn only_what_was_chosen_is_shown() {
    let mut tells = tells(Permission::Allowed);
    tells.press(Kind::Needs);
    tells.hear();
    let now = Instant::now();
    tells.watch(now, &[chat(1, None), chat(2, None)]);
    let looks = [chat(1, ASKS), chat(2, DONE)];
    tells.watch(now, &looks);
    let steps = tells.watch(now + GATHER, &looks);
    assert!(
        matches!(&steps[..], [Step::Show { title, body, .. }]
            if title == "An agent needs you" && body == "It waits for your answer."),
        "{steps:?}"
    );
    // Switching it off takes away what is up.
    let shown = tag(&steps).to_owned();
    assert!(tells.press(Kind::Needs) == Pressed::Off);
    let later = now + GATHER + Duration::from_secs(1);
    assert_eq!(tells.watch(later, &looks), [Step::TakeAway(shown)]);
}

#[test]
fn every_message_says_what_to_do_or_what_happens_now() {
    for kind in KINDS {
        assert!(kind.row().starts_with("Tell me when an agent "));
    }
    assert!(Heard::Denied.says().contains("System Settings"));
    assert!(OFFER.contains("Settings") && OFFER.len() < 90);
}

// UserNotifications ends a program that is not an app, such as this one.
#[cfg(all(axio_appkit, not(feature = "navigation-trial")))]
#[test]
fn without_an_app_macos_is_never_called() {
    let system = system::Real;
    let (answers, now) = system.permission();
    assert_eq!(now, Permission::Unavailable);
    // The look comes after the sweep, so its answer ends both.
    system.sweep();
    system.look(false);
    let end = Instant::now() + Duration::from_secs(5);
    while system.permission().0 == answers {
        assert!(Instant::now() < end, "no answer");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(system.permission().1, Permission::Unavailable);
    // Answers can overtake each other. The newest look counts.
    unsafe extern "C" {
        fn axio_notifications_learn(number: u64, answer: u64);
        fn axio_notifications_answer() -> u64;
        fn axio_notifications_reached() -> u64;
    }
    // SAFETY: only reads a number.
    assert_eq!(
        unsafe { axio_notifications_reached() },
        0,
        "macOS was called"
    );
    // SAFETY: both only touch a number of their own.
    let answer = unsafe {
        axio_notifications_learn(1000, 3);
        axio_notifications_learn(999, 2);
        axio_notifications_answer()
    };
    assert_eq!((answer / 8, answer % 8), (1000, 3));
}

#[test]
fn a_session_without_a_bus_has_no_notifications() {
    let data = project::fixture();
    let with = |name: &'static str, value: std::path::PathBuf| {
        system::session_bus(move |asked| (asked == name).then(|| value.clone().into()))
    };
    assert!(!system::session_bus(|_| None));
    assert!(!with("DBUS_SESSION_BUS_ADDRESS", "".into()));
    assert!(with(
        "DBUS_SESSION_BUS_ADDRESS",
        "unix:abstract=tide".into()
    ));
    assert!(!with("XDG_RUNTIME_DIR", data.to_path_buf()));
    std::fs::write(data.join("bus"), "").unwrap();
    assert!(with("XDG_RUNTIME_DIR", data.to_path_buf()));
}
