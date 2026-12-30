//! What the settings are and where each comes from, in words. Endpoints and
//! approval rules are shown only as counts, since an endpoint names where
//! requests and keys go and a rule's pattern can name private paths.

use axio_runtime::settings::{Entry, Layer, Settings, Shape, supported};
use serde_json::{Value, json};

use super::{Loaded, Standing};

pub(crate) const LAYERS: [Layer; 6] = [
    Layer::Flag,
    Layer::Environment,
    Layer::Local,
    Layer::Project,
    Layer::User,
    Layer::Default,
];

pub(crate) fn layer_name(layer: Layer) -> &'static str {
    match layer {
        Layer::Default => "default",
        Layer::User => "user",
        Layer::Project => "project",
        Layer::Local => "local",
        Layer::Environment => "environment",
        Layer::Flag => "flag",
    }
}

pub(crate) fn trust_name(loaded: &Loaded) -> &'static str {
    if loaded.found.waiting().next().is_none() {
        return "no project settings";
    }
    match loaded.standing {
        Standing::Trusted => "trusted",
        Standing::Declined => "declined",
        Standing::Changed => "changed since you decided",
        Standing::Unknown => "decided without recording the settings",
        Standing::Unusable => "no decision can be used",
        Standing::Undecided => "not trusted yet",
    }
}

/// One setting as it applies: a value with its origin, or for a list the
/// number of entries and the layers they come from.
pub(crate) fn setting(settings: &Settings, key: &str, shape: Shape) -> Value {
    let count = match shape {
        Shape::Value => None,
        // Endpoints count by name, as a later one replaces an earlier one.
        Shape::Endpoints => Some(settings.endpoints().len()),
        Shape::Rules | Shape::Thresholds => Some(settings.all(key).len()),
    };
    if let Some(count) = count {
        let mut layers: Vec<&str> = Vec::new();
        for entry in settings.all(key) {
            let name = layer_name(entry.layer);
            if !layers.contains(&name) {
                layers.push(name);
            }
        }
        return json!({ "key": key, "count": count, "layers": layers });
    }
    match settings.get(key) {
        Some(Entry {
            value, layer, file, ..
        }) if !value.is_null() => {
            let mut found = json!({ "key": key, "value": value, "layer": layer_name(*layer) });
            if let Some(file) = file {
                found["file"] = file.as_str().into();
            }
            found
        }
        _ => json!({ "key": key, "value": null }),
    }
}

/// One plain line for a setting from [`setting`].
pub(crate) fn line(setting: &Value, shape: Shape) -> String {
    let key = setting["key"].as_str().unwrap_or("");
    if let Some(count) = setting["count"].as_u64() {
        let noun = match (shape, count) {
            (Shape::Endpoints, _) => "defined",
            (Shape::Thresholds, 1) => "model",
            (Shape::Thresholds, _) => "models",
            (_, 1) => "rule",
            _ => "rules",
        };
        let layers: Vec<&str> = setting["layers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        return match layers.is_empty() {
            true => format!("{key}: none"),
            false => format!("{key}: {count} {noun} ({})", layers.join(", ")),
        };
    }
    let value = match &setting["value"] {
        Value::Null => return format!("{key}: not set"),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let layer = setting["layer"].as_str().unwrap_or("");
    match setting["file"].as_str() {
        Some(file) => format!("{key}: {value} ({layer}, {file})"),
        None => format!("{key}: {value} ({layer})"),
    }
}

pub(crate) fn effective(settings: &Settings) -> Vec<String> {
    let precedence: Vec<&str> = LAYERS.iter().map(|layer| layer_name(*layer)).collect();
    let mut lines = vec![format!(
        "Precedence, highest first: {}.",
        precedence.join(", ")
    )];
    lines.extend(supported().map(|(key, shape)| line(&setting(settings, key, shape), shape)));
    lines
}
