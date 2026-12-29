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
