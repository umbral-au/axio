//! Made-up models for the tests of the rows and of the picker.

use axio_runtime::models::Catalogue;
use axio_runtime::reasoning::Level;
use axio_settings::settings::Endpoint;

use super::{Row, rows};

pub(crate) const CATALOGUE: &str = r#"{"format": 1, "models": [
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
