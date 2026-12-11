//! The Python package's tests, ported one for one.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use targa_lookalike::{self as tl, Match, MatchKind, Options};

const CYR_A: &str = "\u{430}"; // CYRILLIC SMALL LETTER A
const CYR_O: &str = "\u{43e}"; // CYRILLIC SMALL LETTER O
const GRK_O: &str = "\u{3bf}"; // GREEK SMALL LETTER OMICRON

fn set(items: &[&'static str]) -> BTreeSet<&'static str> {
    items.iter().copied().collect()
}

#[test]
fn unicode_version_is_known() {
    let parts: Vec<&str> = tl::UNICODE_VERSION.split('.').collect();
    assert_eq!(parts.len(), 3);
    assert!(parts
        .iter()
        .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())));
}

// skeleton / is_confusable

#[test]
fn cyrillic_letter_in_latin_name() {
    let fake = format!("P{CYR_A}vel");
    assert!(tl::is_confusable(&fake, "Pavel", false));
    assert_eq!(tl::skeleton(&fake), tl::skeleton("Pavel"));
}

#[test]
fn known_lookalikes() {
    let greek_cyrillic = format!("g{GRK_O}{CYR_O}gle");
    for (fake, real) in [
        ("telegrarn", "telegram"), // rn ~ m
        ("paypa1", "paypal"),      // 1 ~ l
        ("G00GLE", "GOOGLE"),      // 0 ~ O
        (greek_cyrillic.as_str(), "google"),
        ("Ｐａｖｅｌ", "Pavel"), // fullwidth letters
    ] {
        assert!(tl::is_confusable(fake, real, false), "{fake}");
    }
}

#[test]
fn zero_width_characters_are_ignored() {
    assert!(tl::is_confusable("pa\u{200b}vel", "pavel", false));
    assert!(tl::is_confusable("pa\u{ad}vel", "pavel", false)); // soft hyphen
}

#[test]
fn digit_zero_only_matches_capital_o() {
    // confusables.txt maps 0 to O, not to o; documented in the README.
    assert!(!tl::is_confusable("g00gle", "google", false));
}

#[test]
fn different_names_are_not_confusable() {
    assert!(!tl::is_confusable("Pavel", "Pablo", false));
    assert!(!tl::is_confusable("telegram", "instagram", false));
}

#[test]
fn identical_strings_are_confusable_per_uts39() {
    assert!(tl::is_confusable("Pavel", "Pavel", false));
}

#[test]
fn case_is_kept_unless_asked() {
    assert!(!tl::is_confusable("PAVEL", "pavel", false));
    assert!(tl::is_confusable("PAVEL", "pavel", true));
    assert!(tl::is_confusable("STRASSE", "Straße", true)); // full case folding
}

#[test]
fn skeleton_of_plain_ascii_word_is_stable() {
    assert_eq!(tl::skeleton("hello"), tl::skeleton(&tl::skeleton("hello")));
    assert_eq!(tl::skeleton(""), "");
}

// scripts / mixed_script

#[test]
fn scripts() {
    assert_eq!(tl::scripts("Pavel"), set(&["Latin"]));
    assert_eq!(
        tl::scripts(&format!("P{CYR_A}vel")),
        set(&["Latin", "Cyrillic"])
    );
    assert_eq!(tl::scripts("Привет"), set(&["Cyrillic"]));
    assert_eq!(tl::scripts("123 !?"), set(&[]));
}

#[test]
fn mixed() {
    for s in [
        &format!("P{CYR_A}vel"),
        &format!("g{GRK_O}ogle"),
        "Telegram Телеграм",
    ] {
        assert!(tl::mixed_script(s), "{s}");
    }
}

#[test]
fn not_mixed() {
    for s in [
        "Pavel",
        "Привет",
        "Pavel 2024!",
        "東京タワー",               // Han + Katakana: Japanese
        "ひらがなとカタカナと漢字", // Hiragana + Katakana + Han
        "한국어 漢字",              // Hangul + Han: Korean
        "Ελληνικά",
        "",
        "123",
    ] {
        assert!(!tl::mixed_script(s), "{s}");
    }
}

// whole_script_confusables

#[test]
fn all_cyrillic_word_that_passes_for_latin() {
    let word = "\u{430}\u{440}\u{435}"; // Cyrillic "аре"
    assert!(!tl::mixed_script(word));
    assert!(tl::whole_script_confusables(word).contains("Latin"));
}

#[test]
fn latin_word_that_cyrillic_can_fake() {
    assert!(tl::whole_script_confusables("scope").contains("Cyrillic"));
}

#[test]
fn no_whole_script_confusable() {
    assert_eq!(tl::whole_script_confusables("Привет"), set(&[]));
    assert_eq!(tl::whole_script_confusables("123"), set(&[]));
    assert_eq!(tl::whole_script_confusables(""), set(&[]));
}

#[test]
fn whole_script_excludes_own_script() {
    assert!(!tl::whole_script_confusables("scope").contains("Latin"));
}

// is_lookalike_domain

#[test]
fn lookalike_domains() {
    assert!(tl::is_lookalike_domain("telegrarn.org", "telegram.org"));
    assert!(tl::is_lookalike_domain(
        &format!("p{CYR_A}ypal.com"),
        "paypal.com"
    ));
}

#[test]
fn punycode_domain_is_decoded() {
    // "pаypal.com" with a Cyrillic "а", IDNA-encoded.
    assert!(tl::is_lookalike_domain("xn--pypal-4ve.com", "paypal.com"));
}

#[test]
fn same_domain_is_not_a_lookalike() {
    assert!(!tl::is_lookalike_domain("telegram.org", "TELEGRAM.org."));
    assert!(!tl::is_lookalike_domain("telegram.org", "telegram.com"));
    assert!(!tl::is_lookalike_domain("example.com", "example.net"));
}

#[test]
fn capital_i_spoof() {
    // UTS #39 makes the capital I, not the lower-case i, confusable with l.
    assert!(tl::is_lookalike_domain("paypaI.com", "paypal.com"));
    assert!(tl::is_lookalike_domain("teIegram.org", "telegram.org"));
    // Upper-case letters elsewhere in the name still get their own mapping.
    assert!(tl::is_lookalike_domain("TEIEGRAM.ORG", "telegram.org"));
    assert!(tl::is_lookalike_domain("teIegraM.org", "telegram.org"));
    assert!(tl::is_lookalike_domain("telegram.org", "TEIEGRAM.ORG"));
    assert!(!tl::is_lookalike_domain("TELEGRAM.ORG", "telegram.org"));
    assert!(tl::is_lookalike_domain("PayPaI.com", "paypal.com"));
    assert!(!tl::is_lookalike_domain("PAYPAL.COM", "paypal.com"));
}

#[test]
fn ideographic_and_fullwidth_dots() {
    assert!(tl::is_lookalike_domain(
        "telegrarn\u{3002}org",
        "telegram.org"
    ));
    assert!(tl::is_lookalike_domain(
        "telegrarn\u{ff0e}org",
        "telegram.org"
    ));
    assert!(tl::is_lookalike_domain(
        "xn--pypal-4ve\u{ff61}com",
        "paypal.com"
    ));
    assert!(!tl::is_lookalike_domain(
        "telegram\u{3002}org",
        "telegram.org"
    ));
}

#[test]
fn bad_punycode_does_not_panic() {
    assert!(!tl::is_lookalike_domain("xn--!!!.com", "example.com"));
}

// skeleton_distance

#[test]
fn skeleton_distance() {
    assert_eq!(tl::skeleton_distance(&format!("P{CYR_A}vel"), "Pavel"), 0);
    assert_eq!(tl::skeleton_distance("telgram", "telegram"), 1); // deletion
    assert_eq!(tl::skeleton_distance("teelgram", "telegram"), 1); // adjacent swap
    assert_eq!(tl::skeleton_distance("", "abc"), 3);
    assert_eq!(tl::skeleton_distance("abc", ""), 3);
}

// impersonates

const ADMINS: [&str; 3] = ["binance", "Pavel Durov", "@targa_admin"];

fn check(name: &str) -> Option<Match<'static>> {
    tl::impersonates(name, &ADMINS, &Options::new())
}

fn kind(name: &str) -> Option<MatchKind> {
    check(name).map(|m| m.kind)
}

#[test]
fn impersonates_same_name_is_not_a_match_by_default() {
    assert_eq!(check("Binance"), None);
    assert_eq!(check("@binance"), None);
}

#[test]
fn impersonates_identical_on_request() {
    let m = tl::impersonates("pavel durov", &ADMINS, &Options::new().identical(true));
    assert_eq!(
        m,
        Some(Match {
            protected: "Pavel Durov",
            kind: MatchKind::Identical
        })
    );
}

#[test]
fn impersonates_confusable() {
    assert_eq!(kind("P\u{430}vel Durov"), Some(MatchKind::Confusable)); // Cyrillic а
    assert_eq!(kind("b1nance"), Some(MatchKind::Confusable));
    assert_eq!(kind("binan\u{441}e"), Some(MatchKind::Confusable)); // Cyrillic с
}

#[test]
fn impersonates_separator() {
    assert_eq!(kind("bin_ance"), Some(MatchKind::Separator));
    assert_eq!(kind("b.i.n.a.n.c.e"), Some(MatchKind::Separator));
    assert_eq!(kind("PavelDurov"), Some(MatchKind::Separator));
}

#[test]
fn impersonates_affix() {
    for name in [
        "binance_support",
        "Official Binance",
        "real_binance_24",
        "binancesupportteam",
        "TheBinanceAdmin",
    ] {
        assert_eq!(
            check(name),
            Some(Match {
                protected: "binance",
                kind: MatchKind::Affix
            }),
            "{name}"
        );
    }
    assert_eq!(
        check("targa_admin_support").map(|m| m.protected),
        Some("@targa_admin")
    );
}

#[test]
fn impersonates_affix_with_lookalike_letters() {
    assert_eq!(kind("b1nance_supp0rt"), Some(MatchKind::Affix));
    assert_eq!(kind("bin\u{430}nce-official"), Some(MatchKind::Affix)); // Cyrillic а
}

#[test]
fn impersonates_typo_is_opt_in() {
    let typos = Options::new().max_distance(1);
    assert_eq!(check("binnance"), None);
    assert_eq!(
        tl::impersonates("binnance", &ADMINS, &typos).map(|m| m.kind),
        Some(MatchKind::Typo)
    );
    assert_eq!(tl::impersonates("abc", &["abd"], &typos), None); // too short
}

#[test]
fn impersonates_unrelated_names() {
    for name in [
        "alice",
        "support",
        "official",
        "",
        "@",
        "balance",
        "finance team",
    ] {
        assert_eq!(check(name), None, "{name}");
    }
}

#[test]
fn impersonates_custom_affixes() {
    let vip = Options::new().affixes(&["vip"]);
    assert_eq!(check("binance_vip"), None);
    assert_eq!(
        tl::impersonates("binance_vip", &ADMINS, &vip).map(|m| m.kind),
        Some(MatchKind::Affix)
    );
    assert_eq!(tl::impersonates("binance_support", &ADMINS, &vip), None);
}

#[test]
fn impersonates_exact_match_wins_over_typo() {
    let m = tl::impersonates(
        "binance_support",
        &["binanse", "binance"],
        &Options::new().max_distance(1),
    );
    assert_eq!(
        m,
        Some(Match {
            protected: "binance",
            kind: MatchKind::Affix
        })
    );
}

#[test]
fn long_names_stay_fast() {
    // A fixed pseudo-random run of 400 affixes.
    let mut state = 3u32;
    let junk: String = (0..400)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ["the", "bot", "ceo", "mod"][(state >> 16) as usize % 4]
        })
        .collect();
    let start = Instant::now();
    let names = ["binance"];
    assert_eq!(
        tl::impersonates(&junk, &names, &Options::new().max_distance(2)),
        None
    );
    assert_eq!(
        tl::impersonates(&format!("{junk}binance{junk}"), &names, &Options::new()),
        Some(Match {
            protected: "binance",
            kind: MatchKind::Affix
        })
    );
    assert_eq!(
        tl::impersonates(
            &format!("{junk}binanse{junk}"),
            &names,
            &Options::new().max_distance(1)
        ),
        Some(Match {
            protected: "binance",
            kind: MatchKind::Typo
        })
    );
    assert!(start.elapsed() < Duration::from_secs(1));
}

// Rust-only: owned strings work as protected names.

#[test]
fn protected_names_can_be_owned_strings() {
    let names = vec![String::from("binance")];
    let m = tl::impersonates("binance_support", &names, &Options::default());
    assert_eq!(m.map(|m| m.protected), Some("binance"));
}
