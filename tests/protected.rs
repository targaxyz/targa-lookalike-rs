//! The protected list: options, lists of many entries, and the rules that
//! keep honest names from being reported.

use targa_lookalike::{registrable_domain, Confidence, Finding, Kind, Protected, REASON_CODES};

fn summary(finding: Option<Finding>) -> Option<(String, String, Confidence)> {
    finding.map(|f| (f.value, f.reasons[0].code.clone(), f.confidence))
}

fn hit(value: &str, code: &str, confidence: Confidence) -> Option<(String, String, Confidence)> {
    Some((value.to_owned(), code.to_owned(), confidence))
}

const HIGH: Confidence = Confidence::High;
const MEDIUM: Confidence = Confidence::Medium;
const LOW: Confidence = Confidence::Low;

#[test]
fn findings_have_the_shared_shape() {
    let list = Protected::new(["Pavel Durov", "binance", "acme.com"]);
    let all = [
        list.check_name("Pаvel Durov Support"),
        list.check_username("b1nance_"),
        list.check_domain("acme-login.net"),
    ];
    for (finding, label) in all.into_iter().zip(["name", "username", "domain"]) {
        let finding = finding.unwrap();
        assert_eq!(finding.kind, Kind::Lookalike);
        assert_eq!(finding.label, label);
        assert_eq!(finding.span, None);
        assert_eq!(finding.field, None);
        assert!(!finding.reasons.is_empty());
        for reason in &finding.reasons {
            assert!(REASON_CODES.contains(&reason.code.as_str()));
            assert!(reason.detail.ends_with('.'), "{}", reason.detail);
        }
        // Reasons come strongest first, in the order of REASON_CODES.
        let order: Vec<usize> = finding
            .reasons
            .iter()
            .map(|r| REASON_CODES.iter().position(|c| *c == r.code).unwrap())
            .collect();
        assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?}");
    }
}

#[test]
fn reasons_name_the_characters() {
    let list = Protected::new(["Pavel Durov"]);
    let finding = list.check_name("Pаvеl Durov").unwrap();
    assert_eq!(
        finding.reasons[0].detail,
        "Look-alike characters: Cyrillic а (U+0430) in place of Latin a, \
         Cyrillic е (U+0435) in place of Latin e."
    );
    assert_eq!(
        finding.reasons[1].detail,
        "Letters of different scripts in one name: Cyrillic, Latin."
    );
    let detail = |name| list.check_name(name).unwrap().reasons[0].detail.clone();
    assert_eq!(
        detail("Pa\u{200b}vel Durov"),
        "Invisible characters inside the name: U+200B."
    );
    assert_eq!(
        detail("Pave1 Durov"),
        "Digits in place of letters: digit 1 in place of Latin l."
    );
    assert_eq!(
        detail("PaveI Durov"),
        "Letters that read alike: Latin I in place of Latin l."
    );
    assert_eq!(
        detail("Pavel Durov Official Support"),
        "The words “official”, “support” added to the protected name."
    );
    assert_eq!(
        detail("Pavel Duorv"),
        "One edit away from the protected name: “r” and “o” are swapped."
    );
    assert_eq!(
        detail("P.a.v.e.l D.u.r.o.v"),
        "Separators moved or changed inside the name."
    );
    assert_eq!(
        Protected::new(["binance"])
            .check_username("b.i.n.a.n.c.e")
            .unwrap()
            .reasons[0]
            .detail,
        "Separators added inside the user name: “.”."
    );
    assert_eq!(
        Protected::new(["telegram.org"])
            .check_domain("telegrarn.org")
            .unwrap()
            .reasons[0]
            .detail,
        "Letters that read alike: “rn” in place of Latin m."
    );
}

#[test]
fn the_first_listed_entry_wins_and_the_longest_name_is_preferred() {
    let list = Protected::new(["binance", "Binance Support", "binance.com"]);
    // Identical to one entry: that entry, so nothing to report.
    assert_eq!(list.check_name("binance support"), None);
    // The longer entry is the closer one.
    let finding = list.check_name("Binance Support Team").unwrap();
    assert_eq!(finding.value, "Binance Support");
    let finding = list.check_username("binance_team").unwrap();
    assert_eq!(finding.value, "binance");
    // Duplicates, empty and over-long entries are harmless.
    let long = "x".repeat(500);
    let list = Protected::new(["binance", "BINANCE", "", "  ", "@", long.as_str()]);
    assert_eq!(list.len(), 2);
    assert_eq!(list.check_username("b1nance").unwrap().value, "binance");
    assert_eq!(list.check_username(&long), None);
}

#[test]
fn options() {
    let list = Protected::new(["binance", "Pavel Durov"]);
    assert_eq!(list.check_name("Pavel Durov"), None);
    assert_eq!(list.check_username("@BINANCE"), None);
    assert_eq!(
        summary(list.check_username("binanse")),
        hit("binance", "typo", LOW)
    );
    assert_eq!(list.check_username("binansse"), None);

    let strict = list
        .clone()
        .identical(true)
        .max_typo_distance(0)
        .affixes(["vip"]);
    assert_eq!(
        summary(strict.check_name("PAVEL DUROV")),
        hit("Pavel Durov", "identical", MEDIUM)
    );
    assert_eq!(strict.check_username("binanse"), None);
    assert_eq!(strict.check_username("binance_support"), None);
    assert_eq!(
        summary(strict.check_username("binance_vip")),
        hit("binance", "added_word", MEDIUM)
    );
    // Other spellings of one name count once identical names are reported.
    assert_eq!(
        summary(strict.check_name("PavelDurov")),
        hit("Pavel Durov", "separators", MEDIUM)
    );
    assert_eq!(
        summary(list.check_name("PavelDurov")),
        hit("Pavel Durov", "separators", LOW)
    );

    let two = list.clone().max_typo_distance(9);
    assert_eq!(
        summary(two.check_name("Pavle Durow")),
        hit("Pavel Durov", "typo", LOW)
    );
    assert_eq!(two.check_username("binnansse"), None); // seven letters: one edit at most

    let allowed = list.allow(["Binance_Support", "@binance24"]);
    assert_eq!(allowed.check_username("binance_support"), None);
    assert_eq!(allowed.check_username("BINANCE24"), None);
    assert!(allowed.check_username("binance_supp0rt").is_some());
    assert!(allowed.check_username("binance25").is_some());
}

#[test]
fn weak_entries_stay_quiet() {
    let list = Protected::new(["Anna", "Li", "joe", "Alex"]);
    for name in [
        "Anna Support",
        "anna_",
        "Anna24",
        "j0e",
        "Alex Official",
        "Li 2",
        "Ana",
    ] {
        let finding = list.check_name(name);
        assert!(
            finding.as_ref().map_or(true, |f| f.confidence == LOW),
            "{name}: {finding:?}"
        );
    }
    // Look-alike characters are still worth a look.
    assert_eq!(
        summary(list.check_name("Аnna")),
        hit("Anna", "confusable_characters", MEDIUM)
    );
    // No typo matching at all.
    assert_eq!(list.check_name("Anno"), None);
    assert_eq!(list.check_name("Alexx"), None);
}

#[test]
fn capital_i_small_l_and_digit_one() {
    let list = Protected::new(["Ian", "paypal", "Bill Gates"]);
    assert_eq!(list.check_name("Lan"), None);
    assert_eq!(list.check_name("LAN"), None);
    assert_eq!(
        summary(list.check_name("lan")),
        hit("Ian", "ascii_lookalike", LOW)
    );
    assert_eq!(
        summary(list.check_username("paypaI")),
        hit("paypal", "ascii_lookalike", HIGH)
    );
    assert_eq!(
        summary(list.check_username("paypa1")),
        hit("paypal", "digit_substitution", HIGH)
    );
    assert_eq!(
        summary(list.check_username("PAYPA1")),
        hit("paypal", "digit_substitution", HIGH)
    );
    assert_eq!(
        summary(list.check_name("BiII Gates")),
        hit("Bill Gates", "ascii_lookalike", HIGH)
    );
    assert_eq!(
        summary(list.check_name("B1ll Gates")),
        hit("Bill Gates", "digit_substitution", HIGH)
    );
    assert_eq!(
        summary(list.check_name("BlLL GATES")),
        hit("Bill Gates", "ascii_lookalike", HIGH)
    );
}

#[test]
fn decoration_is_not_a_hidden_character() {
    let list = Protected::new(["Pavel Durov", "علیرضا"]);
    // An emoji with a variation selector and a joiner, after the name.
    assert_eq!(
        summary(list.check_name("Pavel Durov 👨\u{200d}💻\u{fe0f}")),
        hit("Pavel Durov", "separators", LOW)
    );
    // A zero-width non-joiner is ordinary spelling in Persian.
    let finding = list.check_name("علی\u{200c}رضا").unwrap();
    assert_eq!(finding.confidence, LOW);
    assert!(!finding.has_reason("invisible_characters"));
    // Between Latin letters it is a trick.
    assert_eq!(
        summary(list.check_name("Pavel Du\u{200c}rov")),
        hit("Pavel Durov", "invisible_characters", HIGH)
    );
}

#[test]
fn domains_are_judged_by_registrable_domain() {
    let list = Protected::new([
        "acme.co.uk",
        "https://www.example.org/about",
        "hr@example.net",
    ]);
    assert_eq!(list.check_domain("acme.co.uk"), None);
    assert_eq!(list.check_domain("jobs.eu.acme.co.uk"), None);
    assert_eq!(list.check_domain("HTTPS://Example.ORG:443/x?y#z"), None);
    assert_eq!(list.check_domain("mail.example.net"), None);
    assert_eq!(
        summary(list.check_domain("acme.ltd.uk")),
        hit("acme.co.uk", "tld_swap", LOW)
    );
    assert_eq!(
        summary(list.check_domain("acme.co.uk.example.com")),
        hit("acme.co.uk", "brand_in_subdomain", HIGH)
    );
    assert_eq!(
        summary(list.check_domain("example-careers.com")),
        hit("https://www.example.org/about", "combined_domain", MEDIUM)
    );
    // A wildcard rule and its exception: "*.ck" but "!www.ck".
    assert_eq!(
        registrable_domain("a.b.test.ck").as_deref(),
        Some("b.test.ck")
    );
    assert_eq!(registrable_domain("a.www.ck").as_deref(), Some("www.ck"));
    // Not domains.
    for input in [
        "",
        "acme",
        "10.0.0.1",
        "http://[2001:db8::1]/",
        "a b.com",
        "...",
        "@",
    ] {
        assert_eq!(list.check_domain(input), None, "{input:?}");
        assert_eq!(registrable_domain(input), None, "{input:?}");
    }
}

#[test]
fn a_name_entry_does_not_claim_domains() {
    let list = Protected::new(["Binance", "Pavel Durov"]);
    assert_eq!(list.check_domain("binance.com"), None);
    assert_eq!(list.check_domain("binance.io"), None);
    assert_eq!(list.check_domain("pavel-durov.com"), None);
    assert_eq!(
        summary(list.check_domain("b1nance.com")),
        hit("Binance", "digit_substitution", HIGH)
    );
    assert_eq!(
        summary(list.check_domain("binance-airdrop.com")),
        hit("Binance", "combined_domain", MEDIUM)
    );
    // An entry that looks like a domain but has no known ending is a name.
    let list = Protected::new(["john.smith"]);
    assert_eq!(list.check_username("john.smith"), None);
    assert_eq!(list.check_domain("john.smith"), None);
}

#[test]
fn internationalized_domains_show_both_forms() {
    let list = Protected::new(["paypal.com", "bücher.de"]);
    for input in ["xn--pypal-4ve.com", "pаypal.com", "XN--PYPAL-4VE.COM"] {
        let finding = list.check_domain(input).unwrap();
        assert_eq!(finding.reasons[0].code, "confusable_characters", "{input}");
        let punycode = finding.reasons.last().unwrap();
        assert_eq!(punycode.code, "punycode");
        assert_eq!(
            punycode.detail,
            "Internationalized domain name: it reads as pаypal.com and is encoded as \
             xn--pypal-4ve.com."
        );
    }
    // The protected name itself in either form is not a finding.
    assert_eq!(list.check_domain("xn--bcher-kva.de"), None);
    assert_eq!(list.check_domain("BÜCHER.de"), None);
    assert_eq!(
        summary(list.check_domain("bucher.de")),
        hit("bücher.de", "accent_marks", MEDIUM)
    );
}

#[test]
fn scores_rank_closer_copies_higher() {
    let list = Protected::new(["Pavel Durov", "acme.com"]);
    let score = |name| list.name_detail(name).unwrap().score;
    assert!(score("Pаvel Durov") > score("Pave1 Durov"));
    assert!(score("Pave1 Durov") > score("Pavel Durov Support"));
    assert!(score("Pavel Durov Support") > score("Pave1 Durov Support"));
    assert!(score("Pavel Durrov") > score("Pavel Durrov Support"));
    let score = |domain| list.domain_detail(domain).unwrap().score;
    assert!(score("acme.cm") > score("acme-login.com"));
    assert!(score("acme-login.com") > score("acme-anything.com"));
    for name in ["Pаvel Durov", "Pavel Durov Support Team Official 24"] {
        let detail = list.name_detail(name).unwrap();
        assert!(detail.score > 0.0 && detail.score < 1.0);
        assert_eq!(Finding::from(detail.clone()), detail.to_finding());
    }
}

#[cfg(feature = "serde")]
#[test]
fn findings_serialize() {
    let list = Protected::new(["binance"]);
    let finding = list.check_username("b1nance").unwrap();
    let json = serde_json::to_string(&finding).unwrap();
    assert_eq!(
        json,
        "{\"kind\":\"lookalike\",\"label\":\"username\",\"value\":\"binance\",\
         \"confidence\":\"high\",\"reasons\":[{\"code\":\"digit_substitution\",\
         \"detail\":\"Digits in place of letters: digit 1 in place of Latin i.\"}]}"
    );
    assert_eq!(serde_json::from_str::<Finding>(&json).unwrap(), finding);
}
