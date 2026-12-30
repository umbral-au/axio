use axio_runtime::models::Catalogue;
use axio_runtime::reasoning::Level;
use axio_runtime::settings::Endpoint;

use super::{Row, dollars, filter, rows, tokens, with_active};

const CATALOGUE: &str = r#"{"format": 1, "models": [
    {"provider": "openai", "id": "gpt-wide", "context_window": 400000, "max_output": 128000,
     "limits": {"source": "https://example.com/l", "checked": "2026-01-01"},
     "reasoning": {"levels": ["low", "medium", "high"], "source": "https://example.com/r", "checked": "2026-01-01"},
     "prices": {"input": 1.25, "output": 10, "source": "https://example.com/p", "checked": "2026-01-01"}},
    {"provider": "openai", "id": "gpt-wide-mini", "context_window": 1000000,
     "limits": {"source": "https://example.com/l", "checked": "2026-01-01"},
     "reasoning": {"levels": [], "source": "https://example.com/r", "checked": "2026-01-01"}},
    {"provider": "anthropic", "id": "claude-test-1", "aliases": ["claude-test"],
     "prices": {"input": 3, "output": 15, "source": "https://example.com/p", "checked": "2026-01-01"}},
    {"provider": "elsewhere", "id": "other-model"}
]}"#;

fn endpoint(name: &str, models: &[&str], key: Option<&str>, local: bool) -> Endpoint {
    Endpoint {
        name: name.into(),
        base_url: "http://127.0.0.1:1/v1".into(),
        models: models.iter().map(|model| (*model).to_owned()).collect(),
        key_variable: key.map(str::to_owned),
        local,
        reasoning: local.then(|| vec![Level::Low, Level::High]),
        context_windows: Vec::new(),
        file: None,
    }
}

pub(crate) fn sample() -> Vec<Row> {
    let catalogue = Catalogue::parse(CATALOGUE).unwrap();
    let endpoints = [
        endpoint("lab", &["qwen-local"], None, true),
        endpoint("far", &["far-1", "far-2"], Some("FAR_KEY"), false),
    ];
    let variable = |provider: &str| match provider {
        "openai" => Some("OPENAI_API_KEY"),
        "anthropic" => Some("ANTHROPIC_API_KEY"),
        _ => None,
    };
    rows(
        &catalogue.models,
        &endpoints,
        &variable,
        &|variable| variable == "OPENAI_API_KEY",
        &|_| false,
    )
}

#[test]
fn rows_list_endpoints_then_the_registry_with_what_is_known() {
    let rows = sample();
    let shown: Vec<(&str, &str, Option<&str>)> = rows
        .iter()
        .map(|row| (row.spec.as_str(), row.details.as_str(), row.note.as_deref()))
        .collect();
    assert_eq!(
        shown,
        [
            (
                "lab:qwen-local",
                "endpoint · reasoning low to high",
                Some("local")
            ),
            ("far:far-1", "endpoint", Some("needs FAR_KEY")),
            ("far:far-2", "endpoint", Some("needs FAR_KEY")),
            (
                "openai:gpt-wide",
                "400K window · $1.25 in, $10 out per 1M tokens · reasoning low to high",
                None
            ),
            (
                "openai:gpt-wide-mini",
                "1M window · no reasoning levels",
                None
            ),
            (
                "anthropic:claude-test-1",
                "$3 in, $15 out per 1M tokens",
                Some("needs ANTHROPIC_API_KEY or axio auth set anthropic")
            ),
        ]
    );
}

#[test]
fn tokens_and_prices_read_as_people_write_them() {
    assert_eq!(tokens(1_000_000), "1M");
    assert_eq!(tokens(1_048_576), "1M");
    assert_eq!(tokens(400_000), "400K");
    assert_eq!(tokens(131_072), "131K");
    assert_eq!(tokens(2_000), "2K");
    assert_eq!(tokens(512), "512");
    assert_eq!(dollars(8_000_000), "$8");
    assert_eq!(dollars(1_250_000), "$1.25");
    assert_eq!(dollars(200_000), "$0.2");
    assert_eq!(dollars(37_500), "$0.0375");
}

#[test]
fn filtering_keeps_rows_holding_every_word() {
    let rows = sample();
    let specs = |query| -> Vec<&str> {
        filter(&rows, query)
            .into_iter()
            .map(|index| rows[index].spec.as_str())
            .collect()
    };
    assert_eq!(specs("").len(), rows.len());
    assert_eq!(specs("GPT"), ["openai:gpt-wide", "openai:gpt-wide-mini"]);
    assert_eq!(specs("wide mini"), ["openai:gpt-wide-mini"]);
    assert_eq!(specs("far 2"), ["far:far-2"]);
    assert!(specs("nothing-like-it").is_empty());
}

#[test]
fn saved_key_lookup_is_once_per_missing_provider() {
    let catalogue = Catalogue::parse(CATALOGUE).unwrap();
    let calls = std::cell::Cell::new(0);
    let offered = rows(
        &catalogue.models,
        &[],
        &|_| Some("TEST_KEY"),
        &|_| false,
        &|name| {
            calls.set(calls.get() + 1);
            name == "openai"
        },
    );
    assert_eq!(calls.get(), 2);
    assert!(
        offered
            .iter()
            .all(|row| row.key_set == (row.provider == "openai"))
    );
}

#[test]
fn an_unlisted_active_model_takes_its_providers_key_state() {
    let mut rows = sample();
    with_active(&mut rows, "anthropic:unlisted-2");
    let row = rows.iter().find(|row| row.id == "unlisted-2").unwrap();
    assert_eq!(row.provider, "anthropic");
    assert_eq!(row.key.as_deref(), Some("ANTHROPIC_API_KEY"));
    assert!(!row.key_set);
    assert_eq!(row.window, None);
    assert_eq!(row.prices, None);
    let before = rows.len();
    with_active(&mut rows, "openai:gpt-wide");
    assert_eq!(rows.len(), before);
}

#[test]
fn missing_keys_say_how_to_add_one() {
    let rows = sample();
    let note = |spec: &str| {
        rows.iter()
            .find(|row| row.spec == spec)
            .and_then(|row| row.note.clone())
    };
    assert_eq!(
        note("anthropic:claude-test-1").as_deref(),
        Some("needs ANTHROPIC_API_KEY or axio auth set anthropic")
    );
    // An endpoint's key comes only from its variable.
    assert_eq!(note("far:far-1").as_deref(), Some("needs FAR_KEY"));
}

#[test]
fn a_model_row_says_whether_axio_can_let_it_search() {
    let plan = |id: &str| super::plan_row((id.into(), "Example".into())).web_search;
    assert!(plan("gpt-6-luna") && !plan("example"));
    let mut list = sample();
    for (spec, searches) in [
        ("openai:unlisted", true),
        ("anthropic:unlisted", true),
        ("chatgpt:unlisted", false),
        ("local:unlisted", false),
    ] {
        with_active(&mut list, spec);
        let row = list.iter().find(|row| row.spec == spec).unwrap();
        assert_eq!(row.web_search, searches, "{spec}");
    }
}

#[test]
fn a_plan_model_reads_pictures_where_the_api_model_of_that_name_does() {
    let reads = |id: &str| super::plan_row((id.into(), "Example".into())).pictures;
    assert!(reads("gpt-6.2-sol") && reads("gpt-6.1-terra"));
    for unknown in [
        "example",
        "gpt-6.2-sol-next",
        "GPT-6.2-sol",
        "claude-fable-5-1",
        "",
    ] {
        assert!(!reads(unknown), "{unknown}");
    }
}
