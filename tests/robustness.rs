//! Inputs built to be slow or to break things. Every call must return, and
//! the whole file must finish quickly even in a debug build.

use std::time::{Duration, Instant};

use targa_lookalike::{self as tl, MatchKind, Options, Protected};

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

/// Every check of a protected list, with what must hold for any input.
fn check_all(list: &Protected, candidate: &str) {
    let details = [
        list.name_detail(candidate),
        list.username_detail(candidate),
        list.domain_detail(candidate),
    ];
    for detail in details.into_iter().flatten() {
        assert!((0.0..=1.0).contains(&detail.score));
        assert!(!detail.reasons.is_empty());
        assert!(tl::REASON_CODES.contains(&detail.main_reason()));
    }
    let _ = tl::registrable_domain(candidate);
}

#[test]
fn protected_lists_take_odd_inputs() {
    let odd = [
        "",
        " ",
        "@",
        "@@@@",
        ".",
        "...",
        "a.",
        ".a",
        "xn--",
        "xn--.com",
        "xn--a.xn--b.xn--c",
        "XN--\u{e9}.com",
        "xn--99999999999999999999999999999999999999999999999999.com",
        "xn--099ba.com", // decodes to lone surrogates
        "\0",
        "\0.com",
        "\u{10ffff}",
        "\u{200b}\u{200b}",
        "\u{200d}",
        "\u{301}\u{301}\u{301}",
        "a\u{301}\u{301}\u{301}\u{fe0f}",
        "\u{fdfa}",
        "\u{fdfa}.\u{fdfa}",
        "ǅ\u{130}ß\u{1e9e}ﬃ",
        "\u{3002}\u{ff0e}\u{ff61}",
        "0123456789",
        "1",
        "l",
        "I",
        "rn",
        "cl",
        "vv",
        "rnrnrnrn",
        "-",
        "--",
        "a-",
        "-a-",
        "a--b.com",
        "://",
        "http://",
        "http://@",
        "http://@/",
        "http://a@b@c.com:99999999999999999999/",
        "http://[",
        "[::1]",
        "1.2.3.4",
        "a.b.c.d.e.f.g.h.i.j.k.l.m.n.o.p.com",
        "com",
        "co.uk",
        "*.ck",
        "!www.ck",
        "www.ck",
        "github.io",
        "a b.com",
        "a\tb",
        "\u{202e}moc.elpmaxe",
        "👨\u{200d}👩\u{200d}👧",
        "李⼩龙",
        "अमित",
        "علی\u{200c}رضا",
    ];
    let lists = [
        Protected::new(odd),
        Protected::new(odd)
            .identical(true)
            .max_typo_distance(2)
            .affixes(odd)
            .allow(odd),
        Protected::new([
            "binance",
            "Pavel Durov",
            "acme.com",
            "amazon.co.uk",
            "例子.中国",
        ])
        .identical(true)
        .max_typo_distance(2),
        Protected::new(Vec::<&str>::new()),
        Protected::new(["a"])
            .affixes(Vec::<&str>::new())
            .max_typo_distance(0),
    ];
    for list in &lists {
        for a in odd {
            check_all(list, a);
            for b in odd {
                check_all(list, &format!("{a}{b}"));
                check_all(list, &format!("{a}binance{b}"));
                check_all(list, &format!("{a}.acme.com.{b}"));
            }
        }
    }
}

#[test]
fn protected_lists_handle_every_character() {
    let list = Protected::new(["binance", "a", "acme.com"]).max_typo_distance(2);
    let mut name = String::new();
    for ch in '\0'..=char::MAX {
        name.clear();
        name.push_str("bin");
        name.push(ch);
        name.push_str("ance");
        // One character changes a name in a small number of ways.
        if let Some(detail) = list.name_detail(&name) {
            assert!(detail.reasons.len() <= 4, "U+{:04X}", ch as u32);
        }
        if ch as u32 % 16 == 0 {
            let _ = list.username_detail(&ch.to_string());
            name.push_str(".com");
            let _ = list.domain_detail(&name);
        }
    }
}

#[test]
fn protected_checks_are_bounded_on_long_and_hostile_input() {
    let n = 200_000;
    let hostile = [
        "a".repeat(n),
        "1".repeat(n),       // every position starts and ends a run of digits
        "the".repeat(n / 3), // every third position ends an affix
        "supportofficialteam".repeat(n / 19),
        "\u{fdfa}".repeat(n / 3), // 18 key characters each
        "\u{301}".repeat(n),
        "\u{200b}".repeat(n),
        "m\u{200b}".repeat(n / 2),
        "rn".repeat(n / 2),
        "b1nance".repeat(n / 7),
        "binance_".repeat(n / 8),
        ".".repeat(n),
        "a.".repeat(n / 2),
        "-a".repeat(n / 2),
        format!("http://{}", "a@".repeat(n / 2)),
        format!("http://{}/", "acme.com.".repeat(20)),
        format!("https://acme.com/{}", "a".repeat(n)),
        format!("xn--{}.com", "a".repeat(n)),
        format!("xn--{}-{}.com", "a".repeat(100), "9".repeat(100)),
        format!("{}.acme.com.evil.example", "a.".repeat(120)),
        format!("{}binance{}", "1".repeat(60), "1".repeat(60)),
        format!("{}binanse{}", "the".repeat(20), "bot".repeat(20)),
    ];
    // Affixes built to make every position both the end of one run of
    // affixes and the start of another.
    let lists = [
        Protected::new(["binance", "Pavel Durov", "acme.com", "a", "aa", "aaaaaaaa"])
            .max_typo_distance(2),
        Protected::new(["binance", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaab"])
            .affixes(["a", "aa", "aaa", "1", "the", "t", "h", "e"])
            .max_typo_distance(2)
            .identical(true),
        Protected::new(hostile.iter().map(String::as_str)),
    ];
    timed("hostile candidates", || {
        for list in &lists {
            for s in &hostile {
                for _ in 0..20 {
                    check_all(list, s);
                }
            }
        }
    });
}

#[test]
fn checking_does_not_slow_down_with_the_length_of_the_list() {
    // 60,000 distinct names, six to sixteen letters, and their domains.
    let mut state = 7u32;
    let mut next = |n: u32| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 16) % n
    };
    let mut names: Vec<String> = Vec::new();
    for i in 0..60_000 {
        let mut name: String = (0..6 + next(10))
            .map(|_| char::from(b'a' + next(26) as u8))
            .collect();
        name.push_str(&i.to_string());
        if i % 3 == 0 {
            name.push_str(".com");
        }
        names.push(name);
    }
    names.push("binance".into());
    names.push("acme.com".into());
    let candidates = [
        "b1nance_support",
        "bіnance",
        "binanse",
        "official.binance.team",
        "someone_else_entirely",
        "acme-careers.net",
        "acme.com.evil.example",
        "unrelated-domain.example",
    ];
    let mut list = None;
    timed("building a list of 60,000", || {
        list = Some(Protected::new(&names).max_typo_distance(2));
    });
    let list = list.unwrap();
    assert_eq!(list.len(), names.len());
    timed("8,000 checks against 60,000 entries", || {
        for _ in 0..1_000 {
            for c in candidates {
                check_all(&list, c);
            }
        }
    });
    assert_eq!(
        list.check_username("b1nance_support").unwrap().value,
        "binance"
    );
    assert_eq!(list.check_username("binanse").unwrap().value, "binance");
    assert_eq!(
        list.check_domain("acme-careers.net").unwrap().value,
        "acme.com"
    );
    assert_eq!(list.check_username(&names[10]), None);
}
