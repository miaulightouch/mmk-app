//! The e2e test data (e2e/fixtures/<id>.json, made by e2e_fixtures.rs) still has the shape the app sends now: each part
//! is read back into the app's own types and written again, and must come out the same. A field renamed, added,
//! dropped or retyped since the data was made fails here, instead of the UI tests passing on the old shape.
use std::path::PathBuf;

use mmk_meter::hits::HitLog;
use mmk_meter::view::{FightSummary, TimelineDetail};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::replay::ReplayFrame;

/// `v` read as a `T` and written again (an error names what does not fit).
fn again<T: DeserializeOwned + Serialize>(v: &Value) -> Result<Value, String> {
    let t: T = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
    serde_json::to_value(t).map_err(|e| e.to_string())
}

/// The first place `a` and `b` differ, as a JSON path, or none.
fn differs(a: &Value, b: &Value, path: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys()) {
                match (x.get(k), y.get(k)) {
                    (Some(p), Some(q)) => {
                        if let Some(d) = differs(p, q, &format!("{path}.{k}")) {
                            return Some(d);
                        }
                    }
                    (Some(_), None) => {
                        return Some(format!("{path}.{k}: in the data, not in the type"));
                    }
                    (None, Some(_)) => {
                        return Some(format!("{path}.{k}: in the type, not in the data"));
                    }
                    (None, None) => {}
                }
            }
            None
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .enumerate()
            .find_map(|(i, (p, q))| differs(p, q, &format!("{path}[{i}]"))),
        // Numbers: the same value, written either way (1 and 1.0).
        (Value::Number(x), Value::Number(y)) if x.as_f64() == y.as_f64() => None,
        _ if a == b => None,
        _ => Some(format!(
            "{path}: {a} in the data, {b} as the type writes it"
        )),
    }
}

/// One part of a fight's file, checked: the problems found, as "<file> <path>: what".
fn check<T: DeserializeOwned + Serialize>(file: &str, path: &str, v: &Value) -> Option<String> {
    match again::<T>(v) {
        Err(e) => Some(format!("{file} {path}: {e}")),
        Ok(w) => differs(v, &w, path).map(|d| format!("{file} {d}")),
    }
}

#[derive(serde::Deserialize, Serialize)]
struct Hits {
    who: Vec<u64>,
    log: HitLog,
}

#[test]
fn e2e_fixtures_have_the_shape_the_app_sends() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../e2e/fixtures");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_stem()
                .is_some_and(|s| s.to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
        })
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no fight files in {}", dir.display());
    let mut problems = vec![];
    for p in &files {
        let file = p.file_name().unwrap().to_string_lossy().into_owned();
        let d: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
        let keys: Vec<_> = d.as_object().unwrap().keys().cloned().collect();
        if keys != ["detail", "frames", "hits", "summary"] {
            problems.push(format!("{file}: parts {keys:?}"));
        }
        problems.extend(check::<FightSummary>(&file, "$.summary", &d["summary"]));
        problems.extend(check::<Vec<ReplayFrame>>(&file, "$.frames", &d["frames"]));
        problems.extend(check::<TimelineDetail>(&file, "$.detail", &d["detail"]));
        problems.extend(check::<Vec<Hits>>(&file, "$.hits", &d["hits"]));
    }
    assert!(
        problems.is_empty(),
        "{} differences from the app's types in {} fixture files:\n{}",
        problems.len(),
        files.len(),
        problems.join("\n")
    );
}

#[test]
fn a_changed_shape_is_found() {
    let ok =
        serde_json::json!({ "who": [1], "log": serde_json::to_value(HitLog::default()).unwrap() });
    assert_eq!(check::<Hits>("f", "$", &ok), None);
    let mut extra = ok.clone();
    extra["log"]["gone"] = Value::Bool(true);
    assert_eq!(
        check::<Hits>("f", "$", &extra).unwrap(),
        "f $.log.gone: in the data, not in the type"
    );
    let mut wrong = ok.clone();
    wrong["who"] = serde_json::json!(["x"]);
    assert!(
        check::<Hits>("f", "$", &wrong)
            .unwrap()
            .starts_with("f $: invalid type")
    );
    let mut missing = ok;
    let log = missing["log"].as_object_mut().unwrap();
    let first = log.keys().next().unwrap().clone();
    log.remove(&first);
    assert!(check::<Hits>("f", "$", &missing).is_some());
}
