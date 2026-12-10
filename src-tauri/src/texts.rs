//! The texts the backend writes itself (the tray menu, the notices): the `tray.…` and `notice.…` keys of the UI's
//! locale files (`src/locales`), which `npm run locales` copies to `locales.json`. (What the UI shows of an error or
//! a status is sent as a key instead: see `msg`.)

use crate::config::Language;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

type Table = HashMap<String, String>;

fn tables() -> &'static HashMap<String, Table> {
    static T: OnceLock<HashMap<String, Table>> = OnceLock::new();
    T.get_or_init(|| {
        serde_json::from_str(include_str!("locales.json")).expect("locales.json is valid")
    })
}

/// The languages the UI is shown in (their codes: `zh-TW`, `ja`, `en`), as the locale files have them. An extension's
/// texts must be in each (mmk_ext::host::Host::load).
pub fn languages() -> Vec<String> {
    let mut l: Vec<String> = tables().keys().cloned().collect();
    l.sort();
    l
}

/// A key with no text is a bug (the tests keep it out), but it must not break a notice or the tray: the key shows in
/// its place, and the log says so once per key.
fn missing(key: &str, code: &str) {
    static SEEN: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let first = SEEN
        .get_or_init(Default::default)
        .lock()
        .map(|mut seen| seen.insert(format!("{code}/{key}")))
        .unwrap_or(false);
    if first {
        crate::log::warn(format_args!("texts: no text for {key} in {code}"));
    }
    debug_assert!(false, "no text for {key} in {code}");
}

/// The text of `key` in `lang` (`Auto` and `Region` must be resolved first: they read as 正體中文), with the
/// `{name}`s filled in.
pub fn text(lang: Language, key: &str, params: &[(&str, &str)]) -> String {
    let code = match lang {
        Language::Ja => "ja",
        Language::En => "en",
        _ => "zh-TW",
    };
    let Some(mut out) = tables().get(code).and_then(|t| t.get(key)).cloned() else {
        missing(key, code);
        return key.to_string();
    };
    for (name, value) in params {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_the_values_in_the_language() {
        assert_eq!(
            text(
                Language::En,
                "notice.duration.hm",
                &[("h", "1"), ("m", "30")]
            ),
            "1 h 30 min"
        );
        assert_eq!(
            text(
                Language::Ja,
                "notice.duration.hm",
                &[("h", "1"), ("m", "30")]
            ),
            "1時間30分"
        );
        assert_eq!(text(Language::ZhTw, "tray.quit", &[]), "結束");
    }

    #[test]
    fn every_language_has_every_text() {
        let t = tables();
        for code in ["ja", "en"] {
            let mut a: Vec<_> = t["zh-TW"].keys().collect();
            let mut b: Vec<_> = t[code].keys().collect();
            a.sort();
            b.sort();
            assert_eq!(a, b, "{code}");
        }
    }

    /// The keys the backend's sources ask `text` for exist in every language. Limit (known): it reads the sources as
    /// text, so a key put together at run time (`format!`) would not be found; there is none, and a new one needs a
    /// list of its own here.
    #[test]
    fn has_every_key_the_sources_use() {
        let mut used = std::collections::BTreeSet::new();
        for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let src = std::fs::read_to_string(&path).unwrap();
            for start in ["\"notice.", "\"tray."] {
                for (at, _) in src.match_indices(start) {
                    let key: String = src[at + 1..]
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '.')
                        .collect();
                    // `"notice.` alone is the prefix this test looks for, not a key.
                    if !key.ends_with('.') {
                        used.insert(key);
                    }
                }
            }
        }
        assert!(used.len() > 10, "found only {used:?}");
        let t = tables();
        for code in ["zh-TW", "ja", "en"] {
            let missing: Vec<_> = used.iter().filter(|k| !t[code].contains_key(*k)).collect();
            assert!(missing.is_empty(), "{code}: {missing:?}");
        }
    }
}
