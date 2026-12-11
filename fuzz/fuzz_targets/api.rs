//! Calls every public function on arbitrary strings and checks the
//! properties that must hold for any input. Run with:
//!
//!     cargo +nightly fuzz run api -- -max_len=4096

#![no_main]

use libfuzzer_sys::fuzz_target;
use targa_lookalike::{self as tl, Confidence, Kind, MatchKind, Options, Protected};

fuzz_target!(|input: (u8, &str, &str, &str)| {
    let (flags, a, b, c) = input;

    // Confusable means "same skeleton", and every string matches itself.
    let skeleton = tl::skeleton(a);
    assert!(tl::is_confusable(a, a, false));
    assert!(tl::is_confusable(a, a, true));
    assert_eq!(tl::is_confusable(a, b, false), tl::is_confusable(b, a, false));
    assert_eq!(tl::is_confusable(a, b, false), skeleton == tl::skeleton(b));

    // Script checks: a string's own scripts are never reported as look-alikes.
    let scripts = tl::scripts(a);
    let _ = tl::mixed_script(a);
    assert!(tl::whole_script_confusables(a).is_disjoint(&scripts));

    // Distance is symmetric and 0 exactly for confusable strings.
    let distance = tl::skeleton_distance(a, b);
    assert_eq!(distance, tl::skeleton_distance(b, a));
    assert_eq!(distance == 0, tl::is_confusable(a, b, false));
    assert!(distance <= skeleton.chars().count().max(tl::skeleton(b).chars().count()));

    // Domains: symmetric, and a domain is never a look-alike of itself.
    assert!(!tl::is_lookalike_domain(a, a));
    assert_eq!(tl::is_lookalike_domain(a, b), tl::is_lookalike_domain(b, a));

    // Impersonation: a match names one of the protected strings.
    let affixes = [c, "vip"];
    let mut options = Options::new().identical(flags & 1 != 0).max_distance(usize::from(flags >> 4));
    if flags & 2 != 0 {
        options = options.affixes(&affixes);
    }
    let protected = [b, c, "binance"];
    if let Some(hit) = tl::impersonates(a, &protected, &options) {
        assert!(protected.contains(&hit.protected));
        assert!(options.identical || hit.kind != MatchKind::Identical);
        assert!(options.max_distance > 0 || hit.kind != MatchKind::Typo);
    }
    // A name always matches itself when identical names are reported, unless
    // nothing is left of it after trimming.
    let just = [a];
    let own = tl::impersonates(a, &just, &Options::new().identical(true));
    assert!(own.map_or(true, |hit| hit.kind == MatchKind::Identical));

    // The protected list: every finding names an entry of the list, carries
    // known reason codes and a score between 0 and 1.
    let entries = [b, c, "binance", "Pavel Durov", "acme.com", "amazon.co.uk"];
    let mut list = Protected::new(entries)
        .identical(flags & 1 != 0)
        .max_typo_distance(usize::from(flags >> 6));
    if flags & 2 != 0 {
        list = list.affixes(affixes);
    }
    if flags & 4 != 0 {
        list = list.allow([c]);
    }
    let details = [
        ("name", list.name_detail(a)),
        ("username", list.username_detail(a)),
        ("domain", list.domain_detail(a)),
    ];
    for (label, detail) in details {
        let Some(detail) = detail else { continue };
        assert_eq!(detail.label, label);
        assert!(entries.contains(&detail.protected));
        assert!((0.0..=1.0).contains(&detail.score));
        assert!(!detail.reasons.is_empty());
        for reason in &detail.reasons {
            assert!(tl::REASON_CODES.contains(&reason.code.as_str()));
            assert!(!reason.detail.is_empty());
        }
        assert!(flags & 1 != 0 || detail.main_reason() != "identical");
        assert!(flags >> 6 != 0 || detail.reasons.iter().all(|r| r.code != "typo"));
        let finding = detail.to_finding();
        assert_eq!(finding.kind, Kind::Lookalike);
        assert_eq!(finding.value, detail.protected);
        assert!(detail.score < 1.0 || detail.main_reason() == "identical");
        // A typo alone never makes a confident finding of a name.
        if label != "domain" && detail.main_reason() == "typo" {
            assert!(detail.confidence <= Confidence::Medium);
        }
    }
    // An allowed name is never a finding, whatever else is in the list.
    // (Names past 128 characters are neither listed nor allowed.)
    let short = |s: &str| s.chars().count() <= 128;
    if flags & 4 != 0 && short(c) {
        assert!(list.check_name(c).is_none());
        assert!(list.check_username(c).is_none());
    }
    // A list never reports its own entries unless asked to.
    if flags & 1 == 0 && short(b) {
        assert!(list.check_name(b).is_none());
        assert!(list.check_username(b).is_none());
    }
    assert!(list.check_domain("jobs.acme.com").is_none());

    // The registrable domain of a host is its own registrable domain.
    if let Some(domain) = tl::registrable_domain(a) {
        assert!(!domain.is_empty());
        assert_eq!(tl::registrable_domain(&domain).as_deref(), Some(domain.as_str()));
    }
});
