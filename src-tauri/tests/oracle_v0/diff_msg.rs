//! `msg`: old and new give the same JSON, text and `Debug` for the same inputs.

use super::msg as old;
use crate::msg as new;
use proptest::prelude::*;
use std::fmt::Display;

/// A value of a `{name}`: the kinds of value the app passes (text, numbers, a flag).
#[derive(Clone, Debug)]
enum V {
    S(String),
    I(i64),
    F(f64),
    B(bool),
}

impl Display for V {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            V::S(s) => s.fmt(f),
            V::I(i) => i.fmt(f),
            V::F(x) => x.fmt(f),
            V::B(b) => b.fmt(f),
        }
    }
}

fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => "[a-z.]{0,12}",
        2 => "[ -~]{0,20}",
        2 => any::<String>(),
        1 => Just("a \"b\" \\ c\n\t é 漢".to_string()),
        1 => Just(String::new()),
    ]
}

fn value() -> impl Strategy<Value = V> {
    prop_oneof![
        3 => text().prop_map(V::S),
        1 => any::<i64>().prop_map(V::I),
        1 => any::<f64>().prop_map(V::F),
        1 => any::<bool>().prop_map(V::B),
    ]
}

proptest! {
    #[test]
    fn a_key_with_values_is_the_same(
        key in text(),
        // Few names, so that a name repeats (the last value wins).
        ps in proptest::collection::vec((prop_oneof![Just("a".to_string()), Just("b".to_string()), text()], value()), 0..6),
    ) {
        let refs: Vec<(&str, &dyn Display)> = ps.iter().map(|(k, v)| (k.as_str(), v as &dyn Display)).collect();
        let o = old::Msg::with(&key, &refs);
        let n = new::Msg::with(&key, &refs);
        prop_assert_eq!(serde_json::to_string(&o).unwrap(), serde_json::to_string(&n).unwrap());
        prop_assert_eq!(o.to_string(), n.to_string());
        prop_assert_eq!(format!("{o:?}"), format!("{n:?}"));
        prop_assert_eq!(String::from(o.clone()), String::from(n.clone()));
        prop_assert_eq!(o.clone() == o.clone(), n.clone() == n.clone());
        prop_assert_eq!(serde_json::to_string(&o.clone()).unwrap(), serde_json::to_string(&n.clone()).unwrap());
    }

    #[test]
    fn a_key_alone_a_text_and_the_conversions_are_the_same(s in text()) {
        let pairs = [
            (old::Msg::key(&s), new::Msg::key(&s)),
            (old::Msg::text(&s), new::Msg::text(&s)),
            (old::Msg::from(s.clone()), new::Msg::from(s.clone())),
            (old::Msg::from(s.as_str()), new::Msg::from(s.as_str())),
            (old::Msg::text(7u32), new::Msg::text(7u32)),
        ];
        for (o, n) in pairs {
            prop_assert_eq!(serde_json::to_string(&o).unwrap(), serde_json::to_string(&n).unwrap());
            prop_assert_eq!(o.to_string(), n.to_string());
            prop_assert_eq!(format!("{o:?}"), format!("{n:?}"));
        }
    }
}

#[test]
fn the_default_is_the_same() {
    let (o, n) = (old::Msg::default(), new::Msg::default());
    assert_eq!(
        serde_json::to_string(&o).unwrap(),
        serde_json::to_string(&n).unwrap()
    );
    assert_eq!(format!("{o:?}"), format!("{n:?}"));
}
