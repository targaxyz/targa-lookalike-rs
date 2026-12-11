//! Replays the two corpora that guard the protected-list checks:
//!
//! - `innocent.json`: honest candidates next to a protected entry. None may
//!   give a finding of medium or high confidence.
//! - `lookalikes.json`: copies of a protected entry. Each must give a
//!   finding with the expected label and main reason.
//!
//! The files are plain JSON so the Python and JavaScript packages can replay
//! them. A row the checks get wrong on purpose or for now carries a `known`
//! note; the tests fail if such a row starts passing, so the note is removed
//! when the behaviour changes. Run with `--nocapture` to see the rates.

use serde_json::Value;
use targa_lookalike::{Confidence, Detail, Protected, REASON_CODES};

fn rows(file: &str) -> Vec<Value> {
    let path = format!("{}/tests/{file}", env!("CARGO_MANIFEST_DIR"));
    let json: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    json["pairs"].as_array().unwrap().clone()
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} in {row}"))
}

/// Runs one row with the default settings. Returns what the tests compare.
fn run(row: &Value) -> Option<(String, Confidence, String, f32)> {
    let list = Protected::new([text(row, "protected")]);
    let candidate = text(row, "candidate");
    let detail: Option<Detail> = match text(row, "mode") {
        "name" => list.name_detail(candidate),
        "username" => list.username_detail(candidate),
        "domain" => list.domain_detail(candidate),
        other => panic!("unknown mode {other}"),
    };
    let detail = detail?;
    assert!((0.0..=1.0).contains(&detail.score), "{row}");
    assert!(!detail.reasons.is_empty(), "{row}");
    for reason in &detail.reasons {
        assert!(REASON_CODES.contains(&reason.code.as_str()), "{row}");
        assert!(!reason.detail.is_empty(), "{row}");
    }
    assert_eq!(detail.protected, text(row, "protected"));
    Some((
        detail.label.to_owned(),
        detail.confidence,
        detail.main_reason().to_owned(),
        detail.score,
    ))
}

fn modes(rows: &[Value]) -> [usize; 3] {
    let count = |mode: &str| rows.iter().filter(|r| text(r, "mode") == mode).count();
    [count("name"), count("username"), count("domain")]
}

#[test]
fn innocent_pairs_give_no_confident_finding() {
    let rows = rows("innocent.json");
    assert!(rows.len() >= 300, "{} rows", rows.len());
    assert!(modes(&rows).iter().all(|&n| n >= 80), "{:?}", modes(&rows));
    let (mut silent, mut low, mut known) = (0, 0, 0);
    let mut wrong = Vec::new();
    for row in &rows {
        let result = run(row);
        let alarm = matches!(&result, Some((_, c, _, _)) if *c >= Confidence::Medium);
        let expected = row.get("known").is_some();
        if alarm != expected {
            wrong.push(format!("{row} -> {result:?}"));
        }
        match result {
            _ if alarm => known += 1,
            None => silent += 1,
            Some(_) => low += 1,
        }
    }
    let n = rows.len() as f64;
    println!(
        "innocent.json: {} pairs {:?}; no finding {silent} ({:.1}%), low-confidence hint {low} \
         ({:.1}%), medium or high {known} ({:.1}%)",
        rows.len(),
        modes(&rows),
        100.0 * silent as f64 / n,
        100.0 * low as f64 / n,
        100.0 * known as f64 / n,
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // The rows marked as known false alarms stay few.
    assert!(known * 50 <= rows.len(), "{known} known false alarms");
}

#[test]
fn lookalikes_are_found_with_the_expected_reason() {
    let rows = rows("lookalikes.json");
    assert!(rows.len() >= 300, "{} rows", rows.len());
    assert!(modes(&rows).iter().all(|&n| n >= 80), "{:?}", modes(&rows));
    let (mut found, mut reason, mut confident, mut known) = (0, 0, 0, 0);
    let mut wrong = Vec::new();
    for row in &rows {
        let result = run(row);
        let want = text(row, "reason");
        assert!(REASON_CODES.contains(&want), "{row}");
        let ok = match &result {
            Some((label, confidence, main, _)) => {
                found += 1;
                assert_eq!(label, text(row, "mode"));
                if *confidence >= Confidence::Medium {
                    confident += 1;
                }
                main == want
            }
            None => false,
        };
        reason += usize::from(ok);
        let expected_miss = row.get("known").is_some();
        known += usize::from(expected_miss);
        if ok == expected_miss {
            wrong.push(format!("{row} -> {result:?}"));
        }
    }
    let n = rows.len() as f64;
    println!(
        "lookalikes.json: {} pairs {:?}; found {found} ({:.1}%), with the expected main reason \
         {reason} ({:.1}%), at medium or high confidence {confident} ({:.1}%)",
        rows.len(),
        modes(&rows),
        100.0 * found as f64 / n,
        100.0 * reason as f64 / n,
        100.0 * confident as f64 / n,
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(known * 20 <= rows.len(), "{known} known misses");
}
