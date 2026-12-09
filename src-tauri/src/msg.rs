//! The app's own texts (an error, a status) are not written here: the backend sends a key of the UI's locale files
//! (`src/locales`, the ones under `err.` and `status.`), and the UI puts it in its language. A text with a varying
//! part is sent with its values.

use std::fmt::Display;

/// `key`, then the values of the `{name}`s of its text as JSON: `err.update.badSignature {"e":"…"}`.
pub fn with(key: &str, params: &[(&str, &dyn Display)]) -> String {
    let values: serde_json::Map<String, serde_json::Value> = params
        .iter()
        .map(|(k, v)| ((*k).to_string(), serde_json::Value::String(v.to_string())))
        .collect();
    format!("{key} {}", serde_json::Value::Object(values))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_the_values_as_json() {
        assert_eq!(
            with("err.tailscale.noResponse", &[("e", &"a \"b\"")]),
            r#"err.tailscale.noResponse {"e":"a \"b\""}"#
        );
    }
}
