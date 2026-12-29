//! Reading JSON that need not be as it should.

use serde_json::Value;

/// The text of a value. Numbers count too, since agents write ids as both.
pub(crate) fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

/// The text of a value, unless there is none.
pub(crate) fn some(value: &Value) -> Option<String> {
    Some(text(value)).filter(|text| !text.trim().is_empty())
}

/// A whole number, also one written as text or with a fraction.
pub(crate) fn number(value: &Value) -> Option<u64> {
    let whole = |it: f64| (0. ..9e15).contains(&it).then_some(it as u64);
    match value {
        Value::Number(number) => number.as_u64().or_else(|| number.as_f64().and_then(whole)),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

pub(crate) fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// Every field that was not shown in another way, so that nobody agrees to
/// something they could not see.
pub(crate) fn others(object: &Value, shown: &[&str]) -> String {
    let fields = object.as_object().into_iter().flatten();
    fields
        .filter(|(name, value)| !shown.contains(&name.as_str()) && !value.is_null())
        .map(|(name, value)| match value.as_str() {
            Some(text) => format!("\n{name}: {text}"),
            None => format!("\n{name}: {value}"),
        })
        .collect()
}

/// The first value of a field in the start of a message that could not be
/// read whole.
pub(crate) fn heading(head: &[u8], name: &str) -> String {
    let head = String::from_utf8_lossy(head);
    let mut parts = head.split('"').skip_while(|part| *part != name).skip(1);
    match parts.next().map(str::trim) {
        Some(":") => parts.next().unwrap_or_default().to_string(),
        _ => String::new(),
    }
}
