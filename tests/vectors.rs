//! Replays answers recorded from the Python package, so the ports stay in
//! step. `vectors.json` is copied from the JavaScript port (its
//! `scripts/make-vectors.py` writes it).

use serde_json::Value;
use targa_lookalike as tl;

fn vectors() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn list(v: &Value) -> Vec<&str> {
    v.as_array().unwrap().iter().map(text).collect()
}

#[test]
fn same_unicode_data_as_the_python_package() {
    let v = vectors();
    assert_eq!(tl::UNICODE_VERSION, text(&v["unicode"]));
    // The version of the Python package these answers were recorded from.
    // The crate has moved on (it adds the protected-list checks); the
    // functions replayed here still answer as that version does.
    assert_eq!("0.2.1", text(&v["python_package"]));
    let mut affixes = tl::DEFAULT_AFFIXES.to_vec();
    affixes.sort_unstable();
    assert_eq!(affixes, list(&v["default_affixes"]));
}

#[test]
fn single_strings() {
    let v = vectors();
    let rows = v["single"].as_array().unwrap();
    assert!(rows.len() >= 500);
    for row in rows {
        let s = text(&row["s"]);
        assert_eq!(tl::skeleton(s), text(&row["skeleton"]), "skeleton {s:?}");
        assert_eq!(
            Vec::from_iter(tl::scripts(s)),
            list(&row["scripts"]),
            "scripts {s:?}"
        );
        assert_eq!(
            tl::mixed_script(s),
            row["mixed"].as_bool().unwrap(),
            "mixed_script {s:?}"
        );
        assert_eq!(
            Vec::from_iter(tl::whole_script_confusables(s)),
            list(&row["whole"]),
            "whole_script_confusables {s:?}"
        );
    }
}

#[test]
fn pairs() {
    let v = vectors();
    let rows = v["pairs"].as_array().unwrap();
    assert!(rows.len() >= 600);
    for row in rows {
        let (a, b) = (text(&row["a"]), text(&row["b"]));
        assert_eq!(
            tl::is_confusable(a, b, false),
            row["confusable"].as_bool().unwrap(),
            "{a:?} {b:?}"
        );
        assert_eq!(
            tl::is_confusable(a, b, true),
            row["confusable_ignore_case"].as_bool().unwrap(),
            "ignore_case {a:?} {b:?}"
        );
        assert_eq!(
            tl::skeleton_distance(a, b) as u64,
            row["distance"].as_u64().unwrap(),
            "skeleton_distance {a:?} {b:?}"
        );
    }
}

#[test]
fn domains() {
    let v = vectors();
    let rows = v["domains"].as_array().unwrap();
    assert!(rows.len() >= 2000);
    for row in rows {
        let (a, b) = (text(&row["a"]), text(&row["b"]));
        assert_eq!(
            tl::is_lookalike_domain(a, b),
            row["lookalike"].as_bool().unwrap(),
            "{a:?} {b:?}"
        );
    }
}

#[test]
fn impersonation() {
    let v = vectors();
    let strings: Vec<&str> = v["single"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| text(&r["s"]))
        .collect();
    let protected: Vec<Vec<&str>> = v["protected_sets"]
        .as_array()
        .unwrap()
        .iter()
        .map(list)
        .collect();
    let affixes: Vec<Option<Vec<&str>>> = v["option_sets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o.get("affixes").map(list))
        .collect();
    let rows = v["impersonation"].as_array().unwrap();
    assert!(rows.len() >= 5000);
    for row in rows {
        let index = |i: usize| row[i].as_u64().unwrap() as usize;
        let (si, pi, oi) = (index(0), index(1), index(2));
        let o = &v["option_sets"][oi];
        let options = tl::Options {
            identical: o.get("identical").and_then(Value::as_bool).unwrap_or(false),
            max_distance: o.get("max_distance").and_then(Value::as_u64).unwrap_or(0) as usize,
            affixes: affixes[oi].as_deref(),
        };
        let got = tl::impersonates(strings[si], &protected[pi], &options);
        let got = got.map(|m| vec![m.protected, m.kind.as_str()]);
        let want = (!row[3].is_null()).then(|| list(&row[3]));
        assert_eq!(got, want, "impersonates({:?}, set {pi}, {o})", strings[si]);
    }
}
