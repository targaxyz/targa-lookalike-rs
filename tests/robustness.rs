//! Inputs built to be slow or to break things. Every call must return, and
//! the whole file must finish quickly even in a debug build.

use std::time::{Duration, Instant};

use targa_lookalike::{self as tl, MatchKind, Options};

/// Generous for a debug build on a slow machine; a quadratic or cubic
/// blow-up on these inputs would take minutes or longer.
const BUDGET: Duration = Duration::from_secs(10);

fn timed(what: &str, f: impl FnOnce()) {
    let start = Instant::now();
    f();
    let took = start.elapsed();
    assert!(took < BUDGET, "{what} took {took:?}");
}

#[test]
fn surrogates_from_punycode_are_compared_like_python() {
    // "xn--099ba" decodes to two lone surrogates in Python.
    assert!(tl::is_lookalike_domain(
        "xn--099ba.paypaI.com",
        "xn--099ba.paypal.com"
    ));
    assert!(tl::is_lookalike_domain(
        "xn--099ba.telegrarn.org",
        "XN--099BA.telegram.org"
    ));
    assert!(!tl::is_lookalike_domain(
        "xn--099ba.paypaI.com",
        "xn--999b.paypal.com"
    ));
    assert!(!tl::is_lookalike_domain("xn--099ba.org", "XN--099BA.org"));
    assert!(!tl::is_lookalike_domain("xn--099ba.org", "xn--999b.org"));
}

#[test]
fn odd_inputs_do_not_panic() {
    let odd = [
        "",
        " ",
        "@",
        "@@@@",
        ".",
        "...",
        "xn--",
        "xn---",
        "xn--a",
        "XN--\u{e9}",
        "xn--99999999999999999999999999999999999999999999999999",
        "xn--zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
        "\0",
        "\u{10ffff}",
        "\u{e000}",
        "\u{fffe}\u{ffff}",
        "\u{200b}\u{200b}",
        "\u{301}\u{301}\u{301}",
        "\u{fdfa}", // the longest prototype in confusables.txt
        "ǅ\u{130}ß\u{1e9e}ﬃ",
        "\u{3002}\u{ff0e}\u{ff61}",
        "0123456789",
        "l",
    ];
    let everything = Options::new()
        .identical(true)
        .max_distance(usize::MAX)
        .affixes(&["", "l", "\u{200b}", "0"]);
    for a in odd {
        let _ = tl::skeleton(a);
        let _ = tl::scripts(a);
        let _ = tl::mixed_script(a);
        let _ = tl::whole_script_confusables(a);
        for b in odd {
            let _ = tl::is_confusable(a, b, true);
            let _ = tl::is_lookalike_domain(a, b);
            let _ = tl::skeleton_distance(a, b);
            let _ = tl::impersonates(a, &[b], &Options::new());
            let _ = tl::impersonates(a, &odd, &everything);
        }
    }
}

#[test]
fn every_character_is_handled() {
    for ch in '\0'..=char::MAX {
        let s = ch.to_string();
        let skeleton = tl::skeleton(&s);
        assert!(skeleton.chars().count() <= 18, "U+{:04X}", ch as u32);
        let _ = tl::mixed_script(&s);
        let _ = tl::whole_script_confusables(&s);
        let _ = tl::is_lookalike_domain(&s, "a");
    }
}

#[test]
fn long_strings_take_linear_time() {
    let n = 60_000;
    let inputs = [
        "a".repeat(n),
        "\u{301}".repeat(n),                    // one long run of combining marks
        "\u{323}\u{301}".repeat(n / 2),         // marks that all need reordering
        "\u{fdfa}".repeat(n / 10),              // 18 characters of prototype each
        "m\u{200b}".repeat(n / 2),              // ignorables and expansions
        "\u{430}\u{4e00}\u{3b1}".repeat(n / 3), // three scripts over and over
        "\u{d55c}".repeat(n),                   // Hangul syllables
        "xn--".repeat(n / 4),
        ".".repeat(n),
        format!("xn--{}-{}", "a".repeat(n), "a".repeat(n)), // n punycode insertions
        format!("xn--{}", "9".repeat(n)),
    ];
    timed("linear functions", || {
        for s in &inputs {
            let _ = tl::skeleton(s);
            let _ = tl::is_confusable(s, s, true);
            let _ = tl::scripts(s);
            let _ = tl::mixed_script(s);
            let _ = tl::whole_script_confusables(s);
            let _ = tl::is_lookalike_domain(s, "paypal.com");
            let _ = tl::is_lookalike_domain(s, &s.to_uppercase());
        }
    });
}

#[test]
fn impersonation_stays_fast_on_long_runs_of_affixes() {
    // Every position is both the end of a run of affixes and the start of
    // one, the worst case for taking affixes off a name.
    let n = 100_000;
    let name = "a".repeat(n);
    let affixes = ["a", "aa", "aaa"];
    let protected = [
        format!("{}b", "a".repeat(n / 2)),
        "a".repeat(n / 2),
        "binance".into(),
    ];
    timed("affixes", || {
        let options = Options::new().affixes(&affixes);
        let hit = tl::impersonates(&name, &protected, &options);
        assert_eq!(
            hit.map(|m| (m.protected.len(), m.kind)),
            Some((n / 2, MatchKind::Affix))
        );
        assert_eq!(tl::impersonates(&name, &protected[..1], &options), None);
    });

    // The default affixes, repeated, around a name and on their own.
    let junk = "thebotceomodsupportofficialteamreal".repeat(3_000);
    timed("default affixes", || {
        let names = ["binance", "Pavel Durov"];
        assert_eq!(tl::impersonates(&junk, &names, &Options::new()), None);
        let hit = tl::impersonates(&format!("{junk}b1nance{junk}"), &names, &Options::new());
        assert_eq!(hit.map(|m| m.kind), Some(MatchKind::Affix));
    });
}

#[test]
fn typo_search_is_bounded() {
    // 12,000 possible starts, each compared within a band of five cells.
    let junk = "thebotceomod".repeat(1_000);
    let names = ["binance", "telegram", "Pavel Durov"];
    timed("typos", || {
        let options = Options::new().max_distance(2);
        assert_eq!(tl::impersonates(&junk, &names, &options), None);
        let hit = tl::impersonates(&format!("{junk}binanse{junk}"), &names, &options);
        assert_eq!(hit.map(|m| m.kind), Some(MatchKind::Typo));
    });
    // A limit larger than any name is the same as no limit, not an overflow.
    timed("huge limit", || {
        let options = Options::new().max_distance(usize::MAX);
        let hit = tl::impersonates("zzzzzzzz", &["binance"], &options);
        assert_eq!(hit.map(|m| m.kind), Some(MatchKind::Typo));
    });
}

#[test]
fn distance_is_quadratic_at_worst() {
    // 3,000 by 3,000 characters: nine million cells.
    let a = "ab".repeat(1_500);
    let b = "ba".repeat(1_500);
    timed("distance", || {
        assert_eq!(tl::skeleton_distance(&a, &b), 2);
        assert_eq!(tl::skeleton_distance(&a, ""), 3_000);
    });
}
