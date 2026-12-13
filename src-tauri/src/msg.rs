//! `Msg`: a text for the UI, a key of its locale files with values, or a text that is not ours. Spec: spec/fs-log-msg.md.

use std::collections::BTreeMap;
use std::fmt::{self, Display};

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(untagged)]
pub enum Msg {
    // Text the system itself produced, shown as it is.
    Text(String),
    // A key for the page to translate, with the values to put into it.
    Key {
        key: String,
        params: BTreeMap<String, String>,
    },
}

impl Default for Msg {
    fn default() -> Self {
        Msg::Text(String::new())
    }
}

impl Msg {
    pub fn key(key: &str) -> Self {
        Msg::Key {
            key: key.to_string(),
            params: BTreeMap::new(),
        }
    }

    pub fn with(key: &str, params: &[(&str, &dyn Display)]) -> Self {
        Msg::Key {
            key: key.to_string(),
            params: params
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
        }
    }

    pub fn text(text: impl Display) -> Self {
        Msg::Text(text.to_string())
    }
}

impl From<String> for Msg {
    fn from(text: String) -> Self {
        Msg::Text(text)
    }
}

impl From<&str> for Msg {
    fn from(text: &str) -> Self {
        Msg::Text(text.to_string())
    }
}

impl From<Msg> for String {
    fn from(msg: Msg) -> Self {
        msg.to_string()
    }
}

impl Display for Msg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Msg::Text(text) => f.write_str(text),
            Msg::Key { key, params } if params.is_empty() => f.write_str(key),
            Msg::Key { key, params } => write!(f, "{key} {params:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_sent_with_its_values() {
        let m = Msg::with("err.tailscale.noResponse", &[("e", &"a \"b\"")]);
        assert_eq!(
            serde_json::to_string(&m).unwrap(),
            r#"{"key":"err.tailscale.noResponse","params":{"e":"a \"b\""}}"#
        );
        let k = Msg::key("err.capture.noNic");
        assert_eq!(
            serde_json::to_string(&k).unwrap(),
            r#"{"key":"err.capture.noNic","params":{}}"#
        );
    }

    #[test]
    fn a_text_of_the_system_is_sent_as_it_is() {
        let m = Msg::text("os error 5");
        assert_eq!(serde_json::to_string(&m).unwrap(), r#""os error 5""#);
        assert_eq!(Msg::default(), Msg::Text(String::new()));
    }

    #[test]
    fn values_are_sorted_and_the_last_of_a_name_wins() {
        let m = Msg::with("k", &[("b", &2), ("a", &1), ("b", &3)]);
        match &m {
            Msg::Key { params, .. } => {
                let all: Vec<_> = params.iter().collect();
                assert_eq!(all.len(), 2);
                assert_eq!(all[0], (&"a".to_string(), &"1".to_string()));
                assert_eq!(all[1], (&"b".to_string(), &"3".to_string()));
            }
            Msg::Text(_) => panic!("not a key"),
        }
    }

    #[test]
    fn conversions_and_display() {
        assert_eq!(Msg::from("x"), Msg::Text("x".into()));
        assert_eq!(Msg::from(String::from("x")), Msg::Text("x".into()));
        assert_eq!(String::from(Msg::key("a.b")), "a.b");
        assert_eq!(Msg::text(5).to_string(), "5");
        let m = Msg::with("k", &[("file", &"a.json"), ("aside", &"a.json.bad")]);
        assert_eq!(
            m.to_string(),
            r#"k {"aside": "a.json.bad", "file": "a.json"}"#
        );
    }

    #[test]
    fn a_key_in_the_sources_is_made_with_key_or_with() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut bad = Vec::new();
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            if path.to_string_lossy().ends_with("msg.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let mut before = "";
            for (i, line) in text.lines().enumerate() {
                let made = |l: &str| l.contains("Msg::key(") || l.contains("Msg::with(");
                if !line.trim_start().starts_with("//")
                    && (line.contains("\"err.") || line.contains("\"status."))
                    && !made(line)
                    && !made(before)
                {
                    bad.push(format!("{}:{}: {}", path.display(), i + 1, line.trim()));
                }
                before = line;
            }
        }
        assert!(bad.is_empty(), "keys not made with Msg::key/with: {bad:#?}");
    }
}
