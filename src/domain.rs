//! Host name comparison.

use crate::text::{casefold, strip};
use crate::{punycode, skeleton};

/// A host as code points. Decoded punycode may hold surrogate code points,
/// which a `String` cannot, so hosts are kept as numbers.
type Wide = Vec<u32>;

fn is_surrogate(cp: u32) -> bool {
    (0xD800..=0xDFFF).contains(&cp)
}

/// Applies a string function to each stretch between surrogates. Surrogates
/// are inert for normalization, case folding and the confusables table, so
/// this equals applying it to the whole string.
fn map_wide(host: &[u32], f: impl Fn(&str) -> String) -> Wide {
    let mut out = Vec::with_capacity(host.len());
    let mut start = 0;
    for end in 0..=host.len() {
        let surrogate = host.get(end).copied().filter(|&cp| is_surrogate(cp));
        if end == host.len() || surrogate.is_some() {
            let text: String = host[start..end]
                .iter()
                .filter_map(|&cp| char::from_u32(cp))
                .collect();
            out.extend(f(&text).chars().map(u32::from));
            out.extend(surrogate);
            start = end + 1;
        }
    }
    out
}

/// The host as it is compared: trimmed, dots unified, punycode decoded.
fn host(domain: &str, fold: bool) -> Wide {
    // Label separators that host parsing (UTS #46) reads as ".".
    let name: String = strip(domain)
        .chars()
        .map(|ch| {
            if matches!(ch, '\u{3002}' | '\u{ff0e}' | '\u{ff61}') {
                '.'
            } else {
                ch
            }
        })
        .collect();
    let name = name.trim_end_matches('.');
    let name = if fold {
        casefold(name)
    } else {
        name.to_owned()
    };
    let mut out = Wide::with_capacity(name.len());
    for (i, label) in name.split('.').enumerate() {
        if i > 0 {
            out.push(u32::from('.'));
        }
        let bytes = label.as_bytes();
        let decoded = if bytes.len() >= 4 && bytes[..4].eq_ignore_ascii_case(b"xn--") {
            punycode::decode(&bytes[4..])
        } else {
            None
        };
        match decoded {
            Some(code_points) => out.extend(code_points),
            None => out.extend(label.chars().map(u32::from)),
        }
    }
    out
}

/// "I" and "l" are confusable only before lower-casing ("i" is not "l").
/// The as-written key takes the skeleton again after lower-casing, so an
/// upper-case letter whose lower-case form has a mapping ("M" -> "m" -> "rn")
/// still gets it: "TEIEGRAM.ORG" matches "telegram.org".
fn keys(domain: &str) -> [Wide; 2] {
    let folded = map_wide(&host(domain, true), skeleton);
    let written = map_wide(&host(domain, false), skeleton);
    let written = map_wide(&map_wide(&written, casefold), skeleton);
    [folded, written]
}

pub(crate) fn is_lookalike_domain(a: &str, b: &str) -> bool {
    if host(a, true) == host(b, true) {
        return false;
    }
    let keys_b = keys(b);
    keys(a).iter().any(|key| keys_b.contains(key))
}
