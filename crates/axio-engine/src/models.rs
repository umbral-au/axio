//! The models a person can choose, one row each: those of the bundled registry
//! for the built-in providers and those the user's endpoints list, each with
//! what is known of its window, prices and reasoning levels and whether its
//! key is missing.

use axio_providers::credentials::PROVIDERS as BUILT_IN;
use axio_providers::provider::chatgpt::Account;
use axio_runtime::models::Model;
use axio_runtime::reasoning::Level;
use axio_settings::settings::Endpoint;

#[cfg(test)]
pub(crate) mod sample;
#[cfg(test)]
mod tests;

/// One model the session can choose.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Row {
    /// What the model setting takes: `openai:ID`, `anthropic:ID` or
    /// `NAME:ID` for an endpoint.
    pub spec: String,
    /// `openai`, `anthropic` or the endpoint's name.
    pub provider: String,
    pub id: String,
    pub aliases: Vec<String>,
    pub window: Option<u64>,
    /// Picodollars per input and output token, when both are known.
    pub prices: Option<(u64, u64)>,
    pub levels: Option<Vec<Level>>,
    /// Whether it is known to read pictures.
    pub pictures: bool,
    /// Whether Axio Desktop can let it search the web.
    pub web_search: bool,
    /// The variable its key comes from, if it takes one.
    pub key: Option<String>,
    /// Whether a key is present locally or no key is needed.
    pub key_set: bool,
    pub saved_key: bool,
    /// Its window, prices and reasoning levels, where known.
    pub details: String,
    /// `local`, or the variable its key needs.
    pub note: Option<String>,
}

/// What a model outside the registry and the endpoints' lists shows.
const UNLISTED: &str = "unlisted";

/// The models the session can choose: the user's `endpoints`, then
/// `models` from the registry for the built-in providers. `key_variable`
/// names the variable a built-in provider's key comes from, and `set`
/// says whether a variable is set.
pub fn rows(
    models: &[Model],
    endpoints: &[Endpoint],
    key_variable: &dyn Fn(&str) -> Option<&'static str>,
    set: &dyn Fn(&str) -> bool,
    saved: &dyn Fn(&str) -> bool,
) -> Vec<Row> {
    let mut rows = Vec::new();
    for endpoint in endpoints {
        let conflict = endpoint.name == "chatgpt";
        let key_set = !conflict && endpoint.key_variable.as_deref().is_none_or(set);
        let note = if conflict {
            Some("rename the custom endpoint named chatgpt".to_owned())
        } else if endpoint.local && key_set {
            Some("local".to_owned())
        } else {
            endpoint
                .key_variable
                .as_deref()
                .filter(|_| !key_set)
                .map(|variable| needs(variable, &endpoint.name))
        };
        for id in &endpoint.models {
            let window = endpoint.window(id);
            let mut details = vec!["endpoint".to_owned()];
            details.extend(window.map(|window| format!("{} window", tokens(window))));
            details.extend(endpoint.reasoning.as_deref().map(reasoning));
            rows.push(Row {
                spec: format!("{}:{id}", endpoint.name),
                provider: endpoint.name.clone(),
                id: id.clone(),
                aliases: Vec::new(),
                window,
                prices: None,
                levels: endpoint.reasoning.clone(),
                pictures: false,
                web_search: false,
                key: endpoint.key_variable.clone(),
                key_set,
                saved_key: false,
                details: details.join(" · "),
                note: note.clone(),
            });
        }
    }
    let mut available = std::collections::HashMap::new();
    for model in models
        .iter()
        .filter(|model| BUILT_IN.contains(&model.provider.as_str()))
    {
        let mut details = Vec::new();
        details.extend(
            model
                .context_window
                .map(|window| format!("{} window", tokens(window))),
        );
        let prices = model
            .prices
            .as_ref()
            .and_then(|prices| Some((prices.base.input?, prices.base.output?)));
        if let Some((input, output)) = prices {
            details.push(format!(
                "{} in, {} out per 1M tokens",
                dollars(input),
                dollars(output)
            ));
        }
        details.extend(
            model
                .reasoning
                .as_ref()
                .map(|known| reasoning(&known.levels)),
        );
        let key = key_variable(&model.provider);
        let configured = key.is_none_or(set);
        let saved_key = !configured
            && *available
                .entry(&model.provider)
                .or_insert_with(|| saved(&model.provider));
        let key_set = configured || saved_key;
        rows.push(Row {
            spec: format!("{}:{}", model.provider, model.id),
            provider: model.provider.clone(),
            id: model.id.clone(),
            aliases: model.aliases.clone(),
            window: model.context_window,
            prices,
            levels: model.reasoning.as_ref().map(|known| known.levels.clone()),
            pictures: model.reads_pictures(),
            web_search: crate::provider::searches_with_a_key(&model.provider),
            key: key.map(str::to_owned),
            key_set,
            saved_key,
            details: details.join(" · "),
            note: key
                .filter(|_| !key_set)
                .map(|variable| needs(variable, &model.provider)),
        });
    }
    rows
}

/// Only a verified, active account supplies plan models. A failed lookup
/// must leave API key models available and must never open a browser.
/// Returns whether nobody is signed in, which a failed lookup cannot tell.
pub fn add_plan(rows: &mut Vec<Row>) -> bool {
    if rows.iter().any(|row| row.provider == "chatgpt") {
        return false;
    }
    let Ok(store) = crate::saved::chatgpt() else {
        return false;
    };
    let Ok(choices) = store.models() else {
        return false;
    };
    let signed_out = choices.is_empty() && store.accounts().is_ok_and(|all| signed_out(&all));
    rows.extend(choices.into_iter().map(plan_row));
    signed_out
}

/// Signing out of the active account leaves the others signed in but none
/// active, and then no models are listed either.
fn signed_out(accounts: &[Account]) -> bool {
    accounts.iter().all(|account| !account.signed_in)
}

pub fn plan_row((id, label): (String, String)) -> Row {
    let pictures = crate::provider::plan_reads_pictures(&id);
    let web_search = crate::provider::plan_searches(&id);
    Row {
        spec: format!("chatgpt:{id}"),
        provider: "chatgpt".into(),
        id,
        aliases: Vec::new(),
        window: None,
        prices: None,
        levels: None,
        pictures,
        web_search,
        key: None,
        key_set: true,
        saved_key: false,
        details: format!("{label} · Using ChatGPT plan"),
        note: None,
    }
}

/// What a row whose key `variable` is missing says: a built-in
/// provider's official key can also be saved with `axio auth`.
pub fn needs(variable: &str, provider: &str) -> String {
    if BUILT_IN.contains(&provider) && variable != crate::provider::DEV_KEY_VARIABLE {
        format!(
            "needs {variable} or {} auth set {provider}",
            crate::launcher::name()
        )
    } else {
        format!("needs {variable}")
    }
}

/// Adds the model `spec` in use when no row lists it, such as an id
/// named with its provider. Nothing about it is known, so it takes only
/// the key state of another row of its provider, without reading keys.
pub fn with_active(rows: &mut Vec<Row>, spec: &str) {
    if rows.iter().any(|row| row.spec == spec) {
        return;
    }
    let Some((provider, id)) = spec.split_once(':') else {
        return;
    };
    let sibling = rows.iter().find(|row| row.provider == provider);
    let row = Row {
        spec: spec.to_owned(),
        provider: provider.to_owned(),
        id: id.to_owned(),
        aliases: Vec::new(),
        window: None,
        prices: None,
        levels: None,
        pictures: false,
        web_search: crate::provider::searches_with_a_key(provider),
        key: sibling.and_then(|row| row.key.clone()),
        key_set: provider != "chatgpt" && sibling.is_none_or(|row| row.key_set),
        saved_key: sibling.is_some_and(|row| row.saved_key),
        details: UNLISTED.to_owned(),
        note: if provider == "chatgpt" {
            Some(crate::launcher::hint("check axio auth login chatgpt").into_owned())
        } else {
            sibling.and_then(|row| row.note.clone())
        },
    };
    rows.push(row);
}

/// Puts the model in use, `active`, first, then the rows ready to use,
/// then those that need a key, each in its listed order. An `active`
/// model no row lists is added.
pub fn order(rows: &mut Vec<Row>, active: Option<&str>) {
    if let Some(active) = active {
        with_active(rows, active);
    }
    rows.sort_by_key(|row| (Some(row.spec.as_str()) != active, !row.key_set));
}

/// A model's reasoning levels, in a few words.
fn reasoning(levels: &[Level]) -> String {
    match levels {
        [] => "no reasoning levels".into(),
        [only] => format!("reasoning {only}"),
        [first, .., last] => format!("reasoning {first} to {last}"),
    }
}

/// The rows whose spec holds every word of `query`, ignoring case.
pub fn filter(rows: &[Row], query: &str) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    rows.iter()
        .enumerate()
        .filter(|(_, row)| {
            let spec = row.spec.to_lowercase();
            words.iter().all(|word| spec.contains(word.as_str()))
        })
        .map(|(index, _)| index)
        .collect()
}

/// A token count as the picker shows it, such as `400K` or `1M`.
pub fn tokens(count: u64) -> String {
    match count {
        1_000_000.. => format!("{}M", trimmed(count as f64 / 1e6, 1)),
        1_000.. => format!("{}K", count / 1_000),
        _ => count.to_string(),
    }
}

/// A price in picodollars per token as dollars per million tokens, whole or
/// with at least two decimals.
pub(crate) fn dollars(picodollars: u64) -> String {
    let price = trimmed(picodollars as f64 / 1e6, 6);
    match price.split_once('.') {
        Some((_, cents)) if cents.len() == 1 => format!("${price}0"),
        _ => format!("${price}"),
    }
}

/// `value` with at most `places` decimals and no trailing zeros.
fn trimmed(value: f64, places: usize) -> String {
    let text = format!("{value:.places$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    }
}
