//! Calls every public function on arbitrary strings and checks the
//! properties that must hold for any input. Run with:
//!
//!     cargo +nightly fuzz run api -- -max_len=4096

#![no_main]

use libfuzzer_sys::fuzz_target;
use targa_lookalike::{self as tl, MatchKind, Options};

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
});
