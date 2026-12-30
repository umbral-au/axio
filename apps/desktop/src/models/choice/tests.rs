use super::*;

const MODELS: &str = concat!(
    r#"{"aliases":["gpt-tide-2026-01-02"],"credentials":"set","default":true,"id":"gpt-tide","key_variable":"OPENAI_API_KEY","provider":"openai","reasoning":["off","low","high"],"spec":"openai:gpt-tide"}"#,
    "\n",
    r#"{"aliases":[],"credentials":"missing","default":false,"id":"claude-reef","key_variable":"ANTHROPIC_API_KEY","provider":"anthropic","reasoning":["low","medium"],"spec":"anthropic:claude-reef"}"#,
    "\n",
    r#"{"aliases":[],"credentials":"set","default":false,"id":"gpt-tide","key_variable":null,"provider":"chatgpt","reasoning":null,"spec":"chatgpt:gpt-tide"}"#,
    "\n",
    r#"{"aliases":[],"credentials":"none","default":false,"id":"shell","key_variable":null,"provider":"cove","reasoning":[],"spec":"cove:shell"}"#,
    "\n",
);

fn catalogue(reasoning: &str) -> Catalogue {
    Catalogue::parse(MODELS, reasoning).unwrap()
}
fn unset() -> Catalogue {
    catalogue(r#"{"key":"reasoning","value":null}"#)
}
fn choose(model: &str, reasoning: Option<&'static str>) -> Choice {
    Choice {
        model: (!model.is_empty()).then(|| model.into()),
        reasoning,
        agent: None,
    }
}
impl Plan {
    fn own(&self) -> &Own {
        match self {
            Self::Own(own) => own,
            Self::Other(plan) => panic!("{} got it", plan.name()),
        }
    }
}

fn other() -> Choice {
    Choice {
        agent: Some(Other {
            id: "reef-1".into(),
            name: "Reef agent".into(),
        }),
        ..choose("chatgpt:gpt-tide", Some("high"))
    }
}

// The model beside it is Axio's own and must not get what is meant for the
// other agent.
#[test]
fn what_is_meant_for_another_agent_never_goes_to_a_model_of_axio() {
    let list = unset();
    let mut choice = other();
    assert_eq!(choice.label(), "Reef agent");
    assert_eq!(choice.on_plan(), None);
    // The model needs a sign-in that isn't there.
    let out: String = MODELS
        .split_inclusive('\n')
        .filter(|line| !line.contains("chatgpt:"))
        .collect();
    let out = Catalogue::parse(&out, r#"{"key":"reasoning","value":null}"#).unwrap();
    let own = choose("chatgpt:gpt-tide", None);
    assert_eq!(out.lacks(&own), Some(Lacks::SignIn));
    assert_eq!(out.lacks(&choice), None);
    let error = list.plan(&choice).unwrap_err();
    assert!(error.contains("Reef agent") && error.contains("Nothing was sent"));
    let none = MODELS.replace("\"default\":true", "\"default\":false");
    let none = Catalogue::parse(&none, r#"{"key":"reasoning","value":null}"#).unwrap();
    choice.model = None;
    assert!(!none.undecided(&choice) && none.plan(&choice).is_err());

    // Choosing a model goes back to Axio's own agent.
    list.select(&mut choice, Some("openai:gpt-tide".into()));
    assert_eq!(choice, choose("openai:gpt-tide", Some("high")));
}

#[test]
fn default_resolves_to_the_effective_model_and_pins_what_was_confirmed() {
    let plan = unset().plan(&Choice::default()).unwrap();
    assert_eq!(
        (plan.own().model(), plan.own().reasoning()),
        ("openai:gpt-tide", "default")
    );
    assert_eq!(plan.own().title(), "Send via openai:gpt-tide?");
    assert_eq!(
        plan.own().detail(),
        "Model: openai:gpt-tide (your Axio default)\nReasoning: the model's default"
    );
    let plan = catalogue(r#"{"key":"reasoning","layer":"user","value":"high"}"#)
        .plan(&Choice::default())
        .unwrap();
    assert_eq!(plan.own().reasoning(), "high");
    assert!(
        plan.own()
            .detail()
            .ends_with("Reasoning: high (your Axio setting)")
    );
}

#[test]
fn a_chat_choice_overrides_the_configured_model_and_level() {
    let plan = catalogue(r#"{"key":"reasoning","value":"high"}"#)
        .plan(&choose("openai:gpt-tide", Some("low")))
        .unwrap();
    assert_eq!(
        (plan.own().model(), plan.own().reasoning()),
        ("openai:gpt-tide", "low")
    );
    assert_eq!(
        plan.own().detail(),
        "Model: openai:gpt-tide (chosen for this chat)\nReasoning: low (chosen for this chat)"
    );
    assert_eq!(plan.label(), "openai:gpt-tide · low");
}

#[test]
fn a_setting_the_model_cannot_use_is_never_shown_as_applied() {
    let high = catalogue(r#"{"key":"reasoning","value":"high"}"#);
    let detail = |spec| high.plan(&choose(spec, None)).unwrap().own().detail();
    assert!(detail("chatgpt:gpt-tide").ends_with(
        "Reasoning: the model's default. Your setting, high, is not sent because this model's levels are not known."
    ));
    assert!(detail("cove:shell").ends_with("Reasoning: none. This model has no levels."));
    let medium = catalogue(r#"{"key":"reasoning","value":"medium"}"#);
    // Two levels are as near, and the engine takes the higher.
    assert!(
        medium
            .plan(&Choice::default())
            .unwrap()
            .own()
            .detail()
            .ends_with("Reasoning: high, the nearest this model has to your setting, medium")
    );
}

#[test]
fn an_unsupported_level_stops_the_send_instead_of_being_adjusted() {
    let list = unset();
    for (spec, level) in [
        ("openai:gpt-tide", "medium"),
        ("chatgpt:gpt-tide", "high"),
        ("cove:shell", "low"),
        ("openai:gpt-unlisted", "low"),
    ] {
        let error = list.plan(&choose(spec, Some(level))).unwrap_err();
        assert!(error.contains(spec) && error.contains(level), "{error}");
    }
    let mut choice = choose("openai:gpt-tide", Some("high"));
    assert!(list.select(&mut choice, None).is_none());
    assert_eq!(choice, choose("", Some("high")));
    let said = list
        .select(&mut choice, Some("chatgpt:gpt-tide".into()))
        .unwrap();
    assert!(said.contains("high"), "{said}");
    assert_eq!(choice, choose("chatgpt:gpt-tide", None));
}

#[test]
fn a_turn_that_cannot_start_is_refused_before_confirmation() {
    let list = unset();
    let error = |spec| list.plan(&choose(spec, None)).unwrap_err();
    assert!(
        error("anthropic:claude-reef").contains("Settings → Sign-in and keys → Anthropic key…")
    );
    let gone = error("chatgpt:gpt-gone");
    assert!(gone.contains("does not list chatgpt:gpt-gone"), "{gone}");
    assert!(
        gone.contains("Settings → Sign-in and keys → ChatGPT sign-in…"),
        "{gone}"
    );
    assert!(error("cove:gone").contains("cove:gone"));
    let none = MODELS.replace("\"default\":true", "\"default\":false");
    let none = Catalogue::parse(&none, r#"{"key":"reasoning","value":null}"#).unwrap();
    assert!(
        none.plan(&Choice::default())
            .unwrap_err()
            .contains("No default model")
    );
    assert!(none.plan(&choose("openai:gpt-tide", None)).is_ok());
    assert!(none.undecided(&Choice::default()));
    assert!(!none.undecided(&choose("openai:gpt-tide", None)));
    assert!(!unset().undecided(&Choice::default()));
}

// The engine lists the plan's models only for an account in use, and names
// a default of the plan without one as missing its credentials.
#[test]
fn a_model_of_the_chatgpt_plan_asks_for_a_sign_in_and_never_for_a_key() {
    let parse = |rows: &str| Catalogue::parse(rows, r#"{"key":"reasoning","value":null}"#).unwrap();
    let list = unset();
    assert!(list.signed_in());
    for spec in ["chatgpt:gpt-tide", "chatgpt:gpt-gone", "openai:gpt-tide"] {
        assert_eq!(list.lacks(&choose(spec, None)), None, "{spec}");
    }
    let keys: String = MODELS
        .lines()
        .filter(|row| !row.contains("chatgpt"))
        .map(|row| format!("{row}\n"))
        .collect();
    let wanted = r#"{"aliases":[],"credentials":"missing","default":true,"id":"gpt-gone","key_variable":null,"provider":"chatgpt","reasoning":null,"spec":"chatgpt:gpt-gone"}"#;
    let with_default = format!(
        "{wanted}\n{}",
        keys.replace("\"default\":true", "\"default\":false")
    );
    for (rows, choice) in [
        (keys.as_str(), choose("chatgpt:gpt-tide", None)),
        (&with_default, Choice::default()),
    ] {
        let out = parse(rows);
        assert!(!out.signed_in());
        assert_eq!(out.lacks(&choice), Some(Lacks::SignIn));
        let error = out.plan(&choice).unwrap_err();
        let spec = choice.model.as_deref().unwrap_or("chatgpt:gpt-gone");
        assert_eq!(
            error,
            format!(
                "{spec} needs a ChatGPT sign-in. Sign in under Settings → Sign-in and keys → ChatGPT sign-in…"
            )
        );
    }
    // Signed in, but the account no longer has the model of the settings.
    let gone = parse(&format!(
        "{wanted}\n{}",
        MODELS.replace("\"default\":true", "\"default\":false")
    ));
    assert_eq!(gone.lacks(&Choice::default()), None);
    assert!(
        gone.plan(&Choice::default())
            .unwrap_err()
            .contains("does not list")
    );
}

#[test]
fn a_row_says_what_pays_for_the_model() {
    let access = |spec: &str, rows: &str| {
        let list = Catalogue::parse(rows, r#"{"key":"reasoning","value":null}"#).unwrap();
        list.find(spec).unwrap().access()
    };
    for (spec, ready, missing) in [
        (
            "openai:gpt-tide",
            "OpenAI API key",
            "Needs an OpenAI API key",
        ),
        (
            "anthropic:claude-reef",
            "Anthropic API key",
            "Needs an Anthropic API key",
        ),
        (
            "chatgpt:gpt-tide",
            "ChatGPT plan",
            "Needs a ChatGPT sign-in",
        ),
    ] {
        let all = |state: &str| {
            ["set", "none", "missing"]
                .iter()
                .fold(MODELS.to_owned(), |rows, old| {
                    rows.replace(
                        &format!("\"credentials\":\"{old}\""),
                        &format!("\"credentials\":\"{state}\""),
                    )
                })
        };
        assert_eq!(access(spec, &all("set")), ready);
        assert_eq!(access(spec, &all("missing")), missing);
    }
    assert_eq!(access("cove:shell", MODELS), "");
    let own = MODELS.replace(
        r#""credentials":"none","default":false,"id":"shell","key_variable":null"#,
        r#""credentials":"missing","default":false,"id":"shell","key_variable":"COVE_KEY""#,
    );
    assert_eq!(access("cove:shell", &own), "Needs COVE_KEY");
}

#[test]
fn a_missing_key_that_axio_can_save_is_named() {
    let list = unset();
    let missing = |spec| match list.lacks(&choose(spec, None)) {
        Some(Lacks::Key(p)) => Some(p.id),
        None => None,
        other => panic!("{other:?}"),
    };
    assert_eq!(missing("anthropic:claude-reef"), Some("anthropic"));
    // Every model of one provider needs the same key.
    assert_eq!(missing("anthropic:claude-unlisted"), Some("anthropic"));
    for ready in ["", "openai:gpt-tide", "chatgpt:gpt-tide", "cove:shell"] {
        assert_eq!(missing(ready), None, "{ready}");
    }
    // A provider from the user's settings reads its own variable.
    let own = MODELS.replace(
        r#""credentials":"none","default":false,"id":"shell","key_variable":null"#,
        r#""credentials":"missing","default":false,"id":"shell","key_variable":"COVE_KEY""#,
    );
    let own = Catalogue::parse(&own, r#"{"key":"reasoning","value":null}"#).unwrap();
    let choice = choose("cove:shell", None);
    assert_eq!(own.lacks(&choice), None);
    assert!(
        own.plan(&choice)
            .unwrap_err()
            .contains("COVE_KEY is not set")
    );
}

#[test]
fn only_an_explicit_id_of_a_built_in_provider_can_be_typed() {
    let list = unset();
    assert_eq!(
        list.typed(" openai:gpt-new ").as_deref(),
        Some("openai:gpt-new")
    );
    assert_eq!(
        list.typed("opencode-go:kelp").as_deref(),
        Some("opencode-go:kelp")
    );
    for refused in [
        "",
        "gpt-new",
        "openai:",
        ":gpt",
        "--model",
        "openai:a b",
        "openai:caf\u{e9}",
        "openai:a\u{202e}b",
        "chatgpt:gpt-new",
        "cove:other",
        "elsewhere:id",
        "openai:gpt-tide",
    ] {
        assert_eq!(list.typed(refused), None, "{refused:?}");
    }
    assert_eq!(list.typed(&format!("openai:{}", "a".repeat(300))), None);
    // An unlisted id can be sent, with nothing claimed about its levels.
    let plan = list.plan(&choose("openai:gpt-new", None)).unwrap();
    assert!(plan.own().detail().contains("not in Axio's list"));
}

#[test]
fn a_dated_alias_uses_the_levels_of_its_model() {
    let list = unset();
    let dated = choose("openai:gpt-tide-2026-01-02", Some("low"));
    assert_eq!(
        list.plan(&dated).unwrap().own().model(),
        "openai:gpt-tide-2026-01-02"
    );
    assert_eq!(list.levels(&dated), Some(&["off", "low", "high"][..]));
    assert_eq!(list.levels(&choose("chatgpt:gpt-tide", None)), None);
}

#[test]
fn damaged_or_unknown_listings_are_refused() {
    let unset = r#"{"key":"reasoning","value":null}"#;
    for models in [
        "",
        "[]",
        "{}",
        r#"{"spec":"openai:a b","credentials":"set","default":true,"reasoning":null}"#,
        r#"{"spec":"--help:x","credentials":"set","default":true,"reasoning":null}"#,
        r#"{"spec":"openai:a","credentials":"set","default":true,"reasoning":["extreme"]}"#,
        r#"{"spec":"openai:a","credentials":"odd","default":true,"reasoning":null}"#,
    ] {
        assert!(Catalogue::parse(models, unset).is_err(), "{models}");
    }
    for setting in [
        "",
        "{}",
        r#"{"key":"model","value":null}"#,
        r#"{"key":"reasoning","value":"extreme"}"#,
    ] {
        assert!(Catalogue::parse(MODELS, setting).is_err(), "{setting}");
    }
}

#[test]
fn the_result_names_what_the_engine_used() {
    let result = |text: &str| used(&serde_json::from_str(text).unwrap());
    assert_eq!(
        result(
            r#"{"provider":"openai","model":"gpt-tide","reasoning":{"requested":"medium","level":"high"}}"#
        ),
        "openai:gpt-tide · high"
    );
    assert_eq!(
        result(r#"{"provider":"chatgpt","model":"gpt-tide","reasoning":{"level":null}}"#),
        "chatgpt:gpt-tide"
    );
    for silent in [
        r#"{"provider":"script","model":null,"reasoning":{"level":null}}"#,
        r#"{"provider":"openai","model":"a\u202eb"}"#,
        "{}",
    ] {
        assert_eq!(result(silent), "");
    }
}

#[test]
fn labels_name_the_choice() {
    assert_eq!(Choice::default().label(), "Default model");
    assert_eq!(choose("", Some("low")).label(), "Default model · low");
    assert_eq!(choose("openai:gpt-tide", None).label(), "openai:gpt-tide");
}

// Runs the real engine's offline listing in an empty home.
#[test]
#[ignore = "requires locally built engine"]
fn bundled_engine_listing_is_understood() {
    let exe = std::env::var_os("AXIO_TEST_ENGINE").expect("engine");
    let fixture = crate::project::fixture();
    let home = fixture.join("home");
    std::fs::create_dir(&home).unwrap();
    let read = |args: &[&str]| {
        let out = std::process::Command::new(&exe)
            .args(args)
            .current_dir(&home)
            .env_clear()
            .env("HOME", &home)
            .env("AXIO_DIR", &home)
            .env("AXIO_MODEL", "openai:gpt-6-luna")
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    let list = Catalogue::parse(&read(&MODELS_ARGS), &read(&REASONING_ARGS)).unwrap();
    assert!(list.rows.len() > 10);
    assert_eq!(list.default_model(), Some("openai:gpt-6-luna"));
    assert!(list.levels(&Choice::default()).unwrap().contains(&"xhigh"));
}

#[test]
fn a_key_or_a_listed_plan_model_searches_the_web() {
    let list = Catalogue::parse(
        concat!(
            r#"{"credentials":"set","default":true,"reasoning":null,"spec":"openai:gpt-tide","web_search":true}"#,
            "\n",
            r#"{"credentials":"set","default":false,"reasoning":null,"spec":"anthropic:claude-reef","web_search":true}"#,
            "\n",
            r#"{"credentials":"set","default":false,"reasoning":null,"spec":"chatgpt:gpt-tide","web_search":true}"#,
            "\n",
            r#"{"credentials":"set","default":false,"reasoning":null,"spec":"chatgpt:gpt-reef","web_search":false}"#,
            "\n",
            r#"{"credentials":"none","default":false,"reasoning":null,"spec":"cove:shell","web_search":false}"#,
            "\n",
        ),
        r#"{"key":"reasoning","value":null}"#,
    )
    .unwrap();
    for (spec, offered, works) in [
        ("openai:gpt-tide", true, true),
        ("openai:unlisted", true, true),
        ("anthropic:claude-reef", true, true),
        ("chatgpt:gpt-tide", true, true),
        ("chatgpt:gpt-reef", true, false),
        ("cove:shell", false, false),
        ("opencode-go:kelp", false, false),
    ] {
        assert_eq!(searches(spec), offered, "{spec}");
        let Ok(plan) = list.plan(&choose(spec, None)) else {
            continue;
        };
        let without = plan.searching(false).unwrap().own().detail();
        assert!(!without.contains("Web search"));
        match list.plan(&choose(spec, None)).unwrap().searching(true) {
            Ok(plan) => {
                let detail = plan.own().detail();
                assert!(
                    works && detail.contains("Web search: on, at most 5"),
                    "{spec}"
                );
                assert_eq!(detail.contains("ChatGPT plan"), on_plan(spec), "{detail}");
            }
            Err(why) => {
                assert!(!works && why.contains(spec), "{why}");
                assert_eq!(why.contains("OpenAI doesn't list"), on_plan(spec));
            }
        }
    }
}

#[test]
fn consent_for_an_agent_expires_with_the_mode_or_the_chat() {
    use crate::agent::{Agent, Mode};
    let mut agent = Agent::default();
    agent.choice = other();
    let _ = agent.agree(Mode::Review);
    agent.consent = Some("reef".into());
    assert_eq!(agent.agreed("reef"), Some(Mode::Review));
    let _ = agent.agree(Mode::Alone);
    assert!(agent.agreed("reef").is_none());
    agent.consent = Some("reef".into());
    assert!(agent.next(true).agreed("reef").is_none());
}

#[test]
fn a_new_listing_binds_an_agent_to_one_folder_and_never_uses_the_previous_model() {
    let root = crate::project::fixture();
    let other_root = crate::project::fixture();
    let choice = other();
    let plan = |root: &Path| {
        let found = crate::models::agents::tests::found("reef-1", "Reef agent", "ready");
        Catalogue::others(root, vec![found]).plan(&choice).unwrap()
    };
    let got = plan(&root);
    assert_eq!(got.label(), "Reef agent");
    assert_ne!(got.provider(), "chatgpt");
    assert_eq!(got.provider(), plan(&root).provider());
    assert_ne!(got.provider(), plan(&other_root).provider());
    assert!(got.with(1).is_err());
}
