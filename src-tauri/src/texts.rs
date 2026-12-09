//! The texts the backend writes itself (the tray menu, the notices): the `tray.…` and `notice.…` keys of the UI's
//! locale files (`src/locales`), which `npm run locales` copies to `locales.json`. (What the UI shows of an error or
//! a status is sent as a key instead: see `msg`.)

use crate::config::Language;
use std::collections::HashMap;
use std::sync::OnceLock;

type Table = HashMap<String, String>;

fn tables() -> &'static HashMap<String, Table> {
    static T: OnceLock<HashMap<String, Table>> = OnceLock::new();
    T.get_or_init(|| {
        serde_json::from_str(include_str!("locales.json")).expect("locales.json is valid")
    })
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
        debug_assert!(false, "no text for {key} in {code}");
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
}
