use super::*;
use crate::agents::tests::{found, silent};
use crate::models::list::SIGN_IN;

const PLAIN: &str = r#"{"aliases":[],"credentials":"set","default":true,"key_variable":"OPENAI_API_KEY","reasoning":["low"],"spec":"openai:gpt-tide"}"#;

fn models() -> Models {
    let plain = Catalogue::parse(PLAIN, r#"{"key":"reasoning","value":null}"#);
    Ok(Arc::new(plain.unwrap()))
}

fn known(found: &[Found]) -> Agents {
    Agents {
        found: found.to_vec(),
        ..Default::default()
    }
}

fn open(agents: &Agents) -> Picker {
    picker(models(), &Choice::default(), agents)
}

fn chose(id: &str, name: &str) -> Choice {
    Choice {
        agent: Some(Other {
            id: id.into(),
            name: name.into(),
        }),
        ..Default::default()
    }
}

fn search(p: &mut Picker, typed: &str) {
    let (list, rows) = p.shown_mut::<Everyone>().unwrap();
    list.search(rows, typed);
}

fn renew(p: &mut Picker, found: &[Found], typed: &str) {
    let (list, rows) = p.shown_mut::<Everyone>().unwrap();
    list.renew(rows, &Choice::default(), &known(found), typed);
}

fn heads(p: &Picker) -> &[Head] {
    &p.shown::<Everyone>().unwrap().0.heads
}

/// The list as it is drawn: heads with their state, and the rows between.
fn drawn(p: &Picker) -> Vec<String> {
    let (list, rows) = p.shown::<Everyone>().unwrap();
    let head = |h: &Head| format!("[{}|{}]", h.name, h.state);
    let mut lines = Vec::new();
    for (place, i) in p.matches.iter().enumerate() {
        lines.extend(list.heads_above(rows, place).iter().map(head));
        lines.push(list.look(&p.entries[*i]).title.to_owned());
    }
    lines.extend(list.heads_above(rows, p.matches.len()).iter().map(head));
    lines
}

fn row<'a>(p: &'a Picker, label: &str) -> &'a Entry {
    p.entries.iter().find(|e| e.label == label).unwrap()
}

fn selected(p: &Picker) -> Option<&str> {
    let entry = *p.matches.get(p.selected)?;
    Some(&p.entries[entry].label)
}

#[test]
fn each_agent_has_its_state_and_what_can_be_done_below_axios_models() {
    use crate::models::Command as Own;
    let p = open(&known(&[
        found("a", "Reef", "ready"),
        found("b", "Bay", "not_installed"),
        found("codex", "Cove", "not_signed_in"),
        found("c", "Creek", "not_signed_in"),
        found("d", "Dune", "too_old"),
        found("e", "Eddy", "unknown"),
        silent("f", "Fjord"),
    ]));
    assert_eq!(
        drawn(&p),
        [
            "[Axio|]",
            "Default model",
            "openai:gpt-tide",
            SIGN_IN,
            "[Reef|Ready · 2.4.1]",
            OWN_DEFAULT,
            "[Bay|Not installed]",
            CHECK,
            "[Cove|Not signed in]",
            "Sign in with Cove’s own program…",
            CHECK,
            "[Creek|Not signed in]",
            CHECK,
            "[Dune|Version 2.4.1 is too old]",
            CHECK,
            "[Eddy|Can’t tell]",
            TRY,
            CHECK,
            "[Fjord|Can’t tell]",
            CHECK,
        ]
    );
    // The words that a screen reader hears name the agent as well.
    assert!(matches!(
        row(&p, "Check again, Fjord").command,
        Command::Models(Own::CheckAgents)
    ));
    assert!(matches!(
        &row(&p, "Sign in with Cove’s own program…").command,
        Command::Models(Own::SignInAgent(other)) if other.id == "codex"
    ));
    assert!(matches!(
        &row(&p, "Try it anyway, Eddy").command,
        Command::Models(Own::Choose(Pick::Agent(other))) if other.id == "e"
    ));
    let heads = heads(&p);
    assert!(heads.iter().skip(2).all(|h| h.blocks && h.note.is_some()));
    assert!(!heads[1].blocks && heads[1].note.is_none());
}

#[test]
fn a_search_finds_an_agent_and_shows_only_heads_with_rows() {
    let agents = known(&[found("a", "Reef", "ready"), found("b", "Bay", "too_old")]);
    let mut p = open(&agents);
    search(&mut p, "reef");
    assert_eq!(drawn(&p), ["[Reef|Ready · 2.4.1]", OWN_DEFAULT]);
    search(&mut p, "check bay");
    assert_eq!(drawn(&p), ["[Bay|Version 2.4.1 is too old]", CHECK]);
    // An id that nobody listed is one of Axio's own.
    search(&mut p, "openai:reef");
    assert_eq!(drawn(&p), ["[Axio|]", "openai:reef"]);
    search(&mut p, "lagoon");
    assert!(drawn(&p).is_empty());
}

#[test]
fn the_first_look_and_one_that_fails_are_told_in_one_line() {
    let mut agents = Agents {
        checking: true,
        ..Default::default()
    };
    assert_eq!(
        drawn(&open(&agents))[3..],
        [SIGN_IN, "[Other agents|Checking…]"]
    );
    agents.checking = false;
    agents.problem = Some("Nobody answered.");
    let p = open(&agents);
    assert_eq!(
        drawn(&p)[3..],
        [SIGN_IN, "[Other agents|Can’t tell]", CHECK]
    );
    assert_eq!(heads(&p)[1].note.as_deref(), Some("Nobody answered."));
    // Those known before stay, also while Axio looks again.
    agents = known(&[found("a", "Reef", "ready")]);
    agents.checking = true;
    assert_eq!(
        drawn(&open(&agents))[4..],
        ["[Reef|Checking…]", OWN_DEFAULT]
    );
}

#[test]
fn after_a_look_that_failed_what_was_known_is_not_told_as_new() {
    let mut agents = known(&[
        found("a", "Reef", "ready"),
        found("b", "Bay", "not_installed"),
    ]);
    agents.problem = Some("Nobody answered.");
    let p = open(&agents);
    assert_eq!(
        drawn(&p)[4..],
        [
            "[Reef|Last seen: Ready · 2.4.1]",
            OWN_DEFAULT,
            "[Bay|Last seen: Not installed]",
            CHECK,
            "[Other agents|Can’t tell]",
            CHECK
        ]
    );
    let last = heads(&p).last().unwrap();
    assert_eq!(last.note.as_deref(), Some("Nobody answered."));
    assert!(last.blocks);
    // The next look is on its way, and the last one no longer counts.
    agents.checking = true;
    assert_eq!(
        drawn(&open(&agents))[4..],
        ["[Reef|Checking…]", OWN_DEFAULT, "[Bay|Checking…]", CHECK]
    );
}

#[test]
fn other_agents_can_be_chosen_when_axios_models_cannot_be_listed() {
    let agents = known(&[found("a", "Reef", "ready")]);
    let mut p = picker(Err("No list."), &Choice::default(), &agents);
    assert_eq!(drawn(&p), ["[Axio|]", "[Reef|Ready · 2.4.1]", OWN_DEFAULT]);
    assert_eq!(heads(&p)[0].note.as_deref(), Some("No list."));
    search(&mut p, "openai:reef");
    assert!(p.matches.is_empty());
    // With nothing to choose the lines still say why.
    let p = picker(Err("No list."), &Choice::default(), &Agents::default());
    assert_eq!(drawn(&p), ["[Axio|]"]);
}

#[test]
fn only_the_chosen_agent_is_marked() {
    let agents = known(&[found("a", "Reef", "ready"), found("b", "Bay", "ready")]);
    let marked = |choice: &Choice| {
        let p = picker(models(), choice, &agents);
        let marked = p.entries.iter().filter(|e| e.hint.starts_with("Chosen"));
        marked.map(|e| e.label.clone()).collect::<Vec<_>>()
    };
    assert_eq!(marked(&chose("b", "Bay")), ["Its own default, Bay"]);
    assert_eq!(marked(&Choice::default()), ["Default model"]);
}

// What comes late must not put another row under a finger that is already on
// its way to Return or to the mouse button.
#[test]
fn the_selection_stays_on_its_row_when_more_is_known() {
    let bay = |state| found("claude", "Bay", state);
    let mut p = open(&known(&[bay("not_signed_in")]));
    p.rows.keep(3);
    let sign_in = "Sign in with Bay’s own program…";
    assert_eq!(selected(&p), Some(sign_in));
    let ids = |p: &Picker| -> Vec<usize> { p.matches.iter().map(|row| p.id(*row)).collect() };
    let before = ids(&p);
    renew(
        &mut p,
        &[found("a", "Reef", "ready"), bay("not_signed_in")],
        "",
    );
    assert_eq!((p.selected, selected(&p)), (4, Some(sign_in)));
    // The name of a row on screen never stands for another row.
    assert!(ids(&p).iter().all(|id| !before.contains(id)));
    // Nor do the rows of an earlier look pile up.
    assert_eq!(p.entries.len(), p.matches.len());

    // It signed in meanwhile, so there is nothing to choose there.
    renew(&mut p, &[bay("ready")], "");
    assert!(p.choice().is_none());
    // Not even once more is known. Moving chooses again.
    renew(&mut p, &[bay("ready")], "");
    assert!(p.choice().is_none());
    p.step(true);
    assert!(p.choice().is_some());
    renew(&mut p, &[bay("ready")], "");
    assert!(p.choice().is_some());
}

#[test]
fn a_search_goes_on_when_more_is_known() {
    let mut p = open(&known(&[]));
    search(&mut p, "reef");
    assert!(p.matches.is_empty());
    renew(&mut p, &[found("a", "Reef", "ready")], "reef");
    assert_eq!(drawn(&p), ["[Reef|Ready · 2.4.1]", OWN_DEFAULT]);
    // It came by itself, so Return waits until the user goes there.
    assert!(p.choice().is_none());
    p.step(true);
    assert!(p.choice().is_some());
    // A new search selects its first row, also after the chosen one went.
    renew(&mut p, &[found("a", "Reef", "too_old")], "reef");
    assert!(p.choice().is_none());
    search(&mut p, "check");
    assert!(p.choice().is_some());
}

/// A row is the same if it does the same for the same agent, whatever it says.
#[test]
fn a_selected_row_is_found_by_its_agent_and_what_it_does() {
    let twins = |first, second| [found("a", "Reef", first), found("b", "Reef", second)];
    let own = "Its own default, Reef";
    let mut p = open(&known(&twins("ready", "ready")));
    p.rows.keep(4);
    // The first of the two is gone, and the other one has another name.
    renew(&mut p, &[found("b", "Bay", "ready")], "");
    assert_eq!(
        (p.selected, selected(&p)),
        (3, Some("Its own default, Bay"))
    );
    // The other way round, the row that stays is not the one that was meant.
    let mut p = open(&known(&twins("ready", "ready")));
    p.rows.keep(4);
    assert_eq!(selected(&p), Some(own));
    renew(&mut p, &twins("ready", "not_installed")[..1], "");
    assert!(p.choice().is_none(), "Return would choose the other Reef");
    // What it does changed, although the place and the agent are the same.
    let mut p = open(&known(&twins("ready", "ready")));
    p.rows.keep(4);
    renew(&mut p, &twins("ready", "unknown"), "");
    assert!(p.choice().is_none(), "it no longer says that it is ready");
}

#[test]
fn rows_that_come_into_an_empty_list_wait_for_a_choice() {
    let mut p = picker(Err("No list."), &Choice::default(), &Agents::default());
    assert!(p.matches.is_empty());
    let (list, rows) = p.shown_mut::<Everyone>().unwrap();
    let agents = known(&[found("a", "Reef", "ready")]);
    list.renew(rows, &Choice::default(), &agents, "");
    assert!(p.choice().is_none());
    p.step(true);
    assert_eq!(selected(&p), Some("Its own default, Reef"));
}

#[test]
fn an_answer_does_not_scroll_away_from_the_row_under_the_mouse() {
    let mut picker = open(&Agents::default());
    // A first frame has consumed the request to scroll to the first row.
    picker.rows.scroll = gpui::ScrollHandle::default();
    let scroll = &picker.rows.scroll;
    scroll.set_offset(gpui::point(px(0.), px(-38.)));
    // A scroll request only takes effect on the next frame. Comparing
    // offsets alone would miss a pending request.
    let before = format!("{scroll:?}");
    renew(&mut picker, &[found("a", "Reef", "ready")], "");
    assert_eq!(format!("{:?}", picker.rows.scroll), before);
    picker.step(true);
    picker.rows.scroll = gpui::ScrollHandle::default();
    renew(&mut picker, &[found("a", "Reef", "not_installed")], "");
    assert_ne!(
        format!("{:?}", picker.rows.scroll),
        format!("{:?}", gpui::ScrollHandle::default())
    );
}

#[test]
fn the_count_comes_back_after_moving_to_a_new_row() {
    let mut p = open(&known(&[found("a", "Reef", "ready")]));
    p.rows.keep(3);
    renew(&mut p, &[found("b", "Reef", "ready")], "");
    let (list, rows) = p.shown::<Everyone>().unwrap();
    assert!(list.no_selection(rows));
    p.step(true);
    let (list, rows) = p.shown::<Everyone>().unwrap();
    assert!(!list.no_selection(rows));
}

#[test]
fn heads_with_the_same_name_have_different_element_ids() {
    let mut agents = known(&[found("a", "Reef", "ready"), found("b", "Reef", "ready")]);
    agents.problem = Some(BAD);
    let p = open(&agents);
    let ids: std::collections::BTreeSet<_> = heads(&p).iter().map(Head::element_id).collect();
    assert_eq!(ids.len(), 4);
}

#[test]
fn the_list_says_what_starts_a_new_chat_before_the_choice() {
    let known = known(&[
        found("a", "Reef", "ready"),
        found("b", "Bay", "ready"),
        found("c", "Cove", "not_installed"),
    ]);
    let selected = chose("a", "Reef");
    let p = picker(models(), &selected, &known);
    let starts = |p: &Picker, name: &str| row(p, name).hint.starts_with("Starts a new chat");
    assert!(!starts(&p, "Its own default, Bay"));
    let mut p = for_chat(models(), &selected, &known, true);
    assert!(starts(&p, "Default model"));
    assert!(starts(&p, "Its own default, Bay"));
    assert!(!starts(&p, "Its own default, Reef"));
    assert!(!starts(&p, "Check again, Cove"));
    search(&mut p, "openai:unlisted");
    assert!(starts(&p, "openai:unlisted"));
    let (list, rows) = p.shown_mut::<Everyone>().unwrap();
    list.renew(rows, &selected, &known, "");
    assert!(starts(&p, "Its own default, Bay"));
}
