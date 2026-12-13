//! The app's own texts for the UI (an error, a status) are not written here: the backend sends a `Msg`, and the UI
//! puts it in its language. A `Msg` is a key of the UI's locale files (`src/locales`, the ones under `err.` and
//! `status.`) with the values of its `{name}`s, or a text that is not ours (an error of the system) to show as it is.
//! The UI's `host()` reads it (src/lib/i18n.ts).

use serde::Serialize;
use std::collections::BTreeMap;
use std::fmt::Display;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(untagged)]
pub enum Msg {
    // A text of the system or of another program (an error of the OS, a device's name): shown as it is.
    Text(String),
    // A text of the app's own: the key, and the value of each `{name}` in its text.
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
    /// A text with nothing to fill in.
    pub fn key(key: &str) -> Self {
        Msg::Key {
            key: key.to_string(),
            params: BTreeMap::new(),
        }
    }

    /// A text with the values of its `{name}`s.
    pub fn with(key: &str, params: &[(&str, &dyn Display)]) -> Self {
        Msg::Key {
            key: key.to_string(),
            params: params
                .iter()
                .map(|(k, v)| ((*k).to_string(), v.to_string()))
                .collect(),
        }
    }

    /// A text that is not ours, shown as it is.
    pub fn text(text: impl Display) -> Self {
        Msg::Text(text.to_string())
    }
}

/// A text from the system or another program (`?` on its errors makes one).
impl From<String> for Msg {
    fn from(text: String) -> Self {
        Msg::Text(text)
    }
}

/// Where only a text can go on (a command line tool, a log), the key and its values written out.
impl From<Msg> for String {
    fn from(m: Msg) -> Self {
        m.to_string()
    }
}

/// A text from the system or another program, written in the code. (An own text is `Msg::key`: a test reads the
/// sources for a key written as a plain text.)
impl From<&str> for Msg {
    fn from(text: &str) -> Self {
        Msg::Text(text.to_string())
    }
}

/// For the log: the key and its values, or the text.
impl Display for Msg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Msg::Text(t) => f.write_str(t),
            Msg::Key { key, params } if params.is_empty() => f.write_str(key),
            Msg::Key { key, params } => write!(f, "{key} {params:?}"),
        }
    }
}
