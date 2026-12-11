//! Turns the Unicode data files and the Public Suffix List in `data/` into
//! compact lookup tables.
//!
//! The output is `$OUT_DIR/tables.rs`, included by `src/tables.rs`. Refresh
//! the files for a new Unicode version with `scripts/update_unicode.py` and
//! the suffix list with `scripts/update_psl.py`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;
use std::{env, fs};

const MAX: usize = 0x11_0000;
const NONE: u16 = u16::MAX;

/// Scripts shared by many writing systems; they never decide a string's script.
const NEUTRAL: [&str; 2] = ["Common", "Inherited"];

/// UTS #39 section 5.1: scripts written together in Chinese, Japanese and Korean.
const AUGMENT: [(&str, &[&str]); 5] = [
    ("Han", &["Han_with_Bopomofo", "Japanese", "Korean"]),
    ("Hiragana", &["Japanese"]),
    ("Katakana", &["Japanese"]),
    ("Hangul", &["Korean"]),
    ("Bopomofo", &["Han_with_Bopomofo"]),
];

fn read(name: &str) -> String {
    let path = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("data")
        .join(name);
    println!("cargo:rerun-if-changed={}", path.display());
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Data lines of a UCD-style file, split on ';', comments stripped.
fn rows(text: &str) -> Vec<Vec<String>> {
    text.lines()
        .filter_map(|line| {
            let body = line.split('#').next().unwrap_or("").trim();
            let body = body.trim_start_matches('\u{feff}');
            (!body.is_empty()).then(|| body.split(';').map(|f| f.trim().to_string()).collect())
        })
        .collect()
}

fn hex(field: &str) -> u32 {
    u32::from_str_radix(field, 16).unwrap_or_else(|_| panic!("bad code point {field:?}"))
}

fn range(field: &str) -> (usize, usize) {
    match field.split_once("..") {
        Some((lo, hi)) => (hex(lo) as usize, hex(hi) as usize),
        None => (hex(field) as usize, hex(field) as usize),
    }
}

fn string(field: &str) -> String {
    field
        .split_whitespace()
        .map(|cp| char::from_u32(hex(cp)).expect("scalar value"))
        .collect()
}

/// Runs of equal values in a per-code-point array, skipping `skip`.
fn runs<T: Copy + PartialEq>(values: &[T], skip: T) -> Vec<(usize, usize, T)> {
    let mut out: Vec<(usize, usize, T)> = Vec::new();
    for (cp, &v) in values.iter().enumerate() {
        if v == skip {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.1 + 1 == cp && last.2 == v => last.1 = cp,
            _ => out.push((cp, cp, v)),
        }
    }
    out
}

/// Interns sets of script ids as fixed-width bit sets.
#[derive(Default)]
struct Sets {
    ids: BTreeMap<BTreeSet<usize>, u16>,
    list: Vec<BTreeSet<usize>>,
}

impl Sets {
    fn id(&mut self, set: &BTreeSet<usize>) -> u16 {
        if let Some(&id) = self.ids.get(set) {
            return id;
        }
        let id = u16::try_from(self.list.len()).expect("too many script sets");
        assert!(id != NONE);
        self.ids.insert(set.clone(), id);
        self.list.push(set.clone());
        id
    }
}

fn emit_map(out: &mut String, name: &str, map: &BTreeMap<u32, String>) {
    let mut pool = String::new();
    let mut ends = Vec::new();
    for value in map.values() {
        pool.push_str(value);
        ends.push(pool.len());
    }
    writeln!(
        out,
        "pub(crate) static {name}_KEYS: &[u32] = &{:?};",
        map.keys().collect::<Vec<_>>()
    )
    .unwrap();
    writeln!(out, "pub(crate) static {name}_ENDS: &[u32] = &{ends:?};").unwrap();
    writeln!(
        out,
        "pub(crate) static {name}_POOL: &str = \"{}\";",
        pool.escape_unicode()
    )
    .unwrap();
}

/// Normalization Form D of a suffix rule, so rules compare equal to host
/// names normalized the same way at run time.
fn nfd(s: &str, full: &BTreeMap<u32, String>, ccc: &[u8]) -> String {
    let mut chars: Vec<char> = Vec::new();
    for ch in s.chars() {
        let cp = ch as u32;
        if (0xAC00..0xAC00 + 11172).contains(&cp) {
            let index = cp - 0xAC00;
            chars.push(char::from_u32(0x1100 + index / 588).unwrap());
            chars.push(char::from_u32(0x1161 + (index % 588) / 28).unwrap());
            if index % 28 != 0 {
                chars.push(char::from_u32(0x11A7 + index % 28).unwrap());
            }
        } else if let Some(parts) = full.get(&cp) {
            chars.extend(parts.chars());
        } else {
            chars.push(ch);
        }
    }
    // Canonical ordering: a stable sort of each run of non-starters.
    let mut start = 0;
    while start < chars.len() {
        if ccc[chars[start] as usize] == 0 {
            start += 1;
            continue;
        }
        let mut end = start;
        while end < chars.len() && ccc[chars[end] as usize] != 0 {
            end += 1;
        }
        chars[start..end].sort_by_key(|&ch| ccc[ch as usize]);
        start = end;
    }
    chars.into_iter().collect()
}

/// The Public Suffix List as one sorted table of names with a flag byte each:
/// 1 = the name is a suffix, 2 = every name one label below it is a suffix
/// (a `*.` rule), 4 = the name is an exception to a `*.` rule (a `!` rule),
/// 8 = the rule comes from the private section of the list.
fn emit_suffixes(out: &mut String, text: &str, full: &BTreeMap<u32, String>, ccc: &[u8]) {
    let version = text
        .lines()
        .find_map(|l| l.strip_prefix("// VERSION:"))
        .map(str::trim)
        .unwrap_or("unknown");
    let mut rules: BTreeMap<String, u8> = BTreeMap::new();
    let mut private = false;
    let mut deepest = 1;
    for line in text.lines() {
        if line.contains("===BEGIN PRIVATE DOMAINS===") {
            private = true;
        }
        // A rule ends at the first white space; "//" starts a comment line.
        let rule = line.split_whitespace().next().unwrap_or("");
        if rule.is_empty() || rule.starts_with("//") {
            continue;
        }
        let (name, flag) = if let Some(name) = rule.strip_prefix('!') {
            (name, 4)
        } else if let Some(name) = rule.strip_prefix("*.") {
            (name, 2)
        } else {
            (rule, 1)
        };
        assert!(
            !name.contains('*') && !name.is_empty(),
            "unsupported suffix rule {rule:?}"
        );
        let name = nfd(&name.to_lowercase(), full, ccc);
        let labels = name.split('.').count() + usize::from(flag == 2);
        deepest = deepest.max(labels);
        *rules.entry(name).or_insert(0) |= flag | if private { 8 } else { 0 };
    }
    assert!(rules.len() > 5000, "the suffix list looks truncated");
    let mut pool = String::new();
    let mut ends = Vec::new();
    for name in rules.keys() {
        pool.push_str(name);
        ends.push(pool.len());
    }
    writeln!(out, "pub(crate) const PSL_VERSION: &str = {version:?};").unwrap();
    writeln!(out, "pub(crate) const PSL_MAX_LABELS: usize = {deepest};").unwrap();
    writeln!(out, "pub(crate) static PSL_ENDS: &[u32] = &{ends:?};").unwrap();
    writeln!(out, "pub(crate) static PSL_POOL: &str = {pool:?};").unwrap();
    writeln!(
        out,
        "pub(crate) static PSL_FLAGS: &[u8] = &{:?};",
        rules.values().collect::<Vec<_>>()
    )
    .unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let mut out = String::from("// Generated by build.rs from the files in data/. Do not edit.\n");

    // --- version ---------------------------------------------------------
    let confusables_txt = read("confusables.txt");
    let version = confusables_txt
        .lines()
        .find_map(|l| l.strip_prefix("# Version: "))
        .and_then(|v| v.split_whitespace().next())
        .unwrap_or("unknown");
    writeln!(out, "pub(crate) const UNICODE_VERSION: &str = {version:?};").unwrap();

    // --- Script property ---------------------------------------------------
    let script_rows = rows(&read("Scripts.txt"));
    let aliases: BTreeMap<String, String> = rows(&read("script_aliases.txt"))
        .into_iter()
        .map(|r| (r[0].clone(), r[1].clone()))
        .collect();
    let ext_rows: Vec<(usize, usize, Vec<String>)> = rows(&read("ScriptExtensions.txt"))
        .into_iter()
        .map(|r| {
            let (lo, hi) = range(&r[0]);
            let names = r[1]
                .split_whitespace()
                .map(|s| aliases.get(s).cloned().unwrap_or_else(|| s.to_string()))
                .collect();
            (lo, hi, names)
        })
        .collect();

    // Scripts that decide: everything but Common, Inherited and Unknown.
    let decides = |name: &str| !NEUTRAL.contains(&name) && name != "Unknown";
    let mut names: BTreeSet<&str> = BTreeSet::new();
    for r in &script_rows {
        names.insert(&r[1]);
    }
    for (_, _, ext) in &ext_rows {
        names.extend(ext.iter().map(String::as_str));
    }
    let mut names: Vec<&str> = names.into_iter().filter(|n| decides(n)).collect();
    let real = names.len();
    assert!(real < 255, "script ids no longer fit in a byte");
    for (_, extra) in AUGMENT {
        for name in extra {
            if !names.contains(name) {
                names.push(name);
            }
        }
    }
    let id_of = |name: &str| names.iter().position(|n| *n == name).expect("known script");
    let words = (names.len() + 63) / 64;
    writeln!(
        out,
        "pub(crate) static SCRIPT_NAMES: &[&str] = &{:?};",
        &names[..real]
    )
    .unwrap();
    writeln!(out, "pub(crate) const SET_WORDS: usize = {words};").unwrap();

    // script[cp]: id of a deciding script, or 255.
    let mut script = vec![255u8; MAX];
    for r in &script_rows {
        let (lo, hi) = range(&r[0]);
        let id = if decides(&r[1]) {
            id_of(&r[1]) as u8
        } else {
            255
        };
        script[lo..=hi].fill(id);
    }
    writeln!(
        out,
        "pub(crate) static SCRIPTS: &[(u32, u32, u8)] = &{:?};",
        runs(&script, 255)
    )
    .unwrap();

    // augmented[cp]: id of the UTS #39 augmented script set, or NONE when the
    // character fits any script.
    let mut sets = Sets::default();
    let augment = |ext: &BTreeSet<usize>| -> BTreeSet<usize> {
        let mut set = ext.clone();
        for (name, extra) in AUGMENT {
            if names.contains(&name) && ext.contains(&id_of(name)) {
                set.extend(extra.iter().map(|n| id_of(n)));
            }
        }
        set
    };
    let mut augmented = vec![NONE; MAX];
    for (cp, &sc) in script.iter().enumerate() {
        if sc != 255 {
            augmented[cp] = sets.id(&augment(&BTreeSet::from([sc as usize])));
        }
    }
    for (lo, hi, ext) in &ext_rows {
        let neutral = ext.iter().any(|n| NEUTRAL.contains(&n.as_str()));
        let unknown = ext.len() == 1 && ext[0] == "Unknown";
        let id = if neutral || unknown {
            NONE
        } else {
            let ids = ext
                .iter()
                .filter(|n| decides(n))
                .map(|n| id_of(n))
                .collect();
            sets.id(&augment(&ids))
        };
        augmented[*lo..=*hi].fill(id);
    }
    writeln!(
        out,
        "pub(crate) static AUGMENTED: &[(u32, u32, u16)] = &{:?};",
        runs(&augmented, NONE)
    )
    .unwrap();

    // --- flags ---------------------------------------------------------------
    for (file, name) in [
        ("default_ignorable.txt", "IGNORABLE"),
        ("alnum.txt", "ALNUM"),
        ("marks.txt", "MARKS"),
    ] {
        let mut flags = vec![false; MAX];
        for r in rows(&read(file)) {
            let (lo, hi) = range(&r[0]);
            flags[lo..=hi].fill(true);
        }
        let spans: Vec<(usize, usize)> = runs(&flags, false)
            .into_iter()
            .map(|(lo, hi, _)| (lo, hi))
            .collect();
        writeln!(out, "pub(crate) static {name}: &[(u32, u32)] = &{spans:?};").unwrap();
    }

    // --- confusables and whole-script groups ----------------------------------
    let mut confusables: BTreeMap<u32, String> = BTreeMap::new();
    for r in rows(&confusables_txt) {
        confusables.insert(hex(&r[0]), string(&r[1]));
    }
    let scripts_of = |text: &str| -> BTreeSet<usize> {
        text.chars()
            .map(|ch| script[ch as usize])
            .filter(|&sc| sc != 255)
            .map(usize::from)
            .collect()
    };
    // Prototype -> scripts that have a character (or the prototype itself) drawn that way.
    let mut groups: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
    for (&src, proto) in &confusables {
        let src = char::from_u32(src).expect("scalar value").to_string();
        for text in [src.as_str(), proto.as_str()] {
            let sc = scripts_of(text);
            if sc.len() == 1 {
                groups.entry(proto).or_default().extend(sc);
            }
        }
    }
    emit_map(&mut out, "CONFUSABLES", &confusables);
    let by_source: Vec<u16> = confusables
        .values()
        .map(|proto| groups.get(proto.as_str()).map_or(NONE, |g| sets.id(g)))
        .collect();
    writeln!(
        out,
        "pub(crate) static CONFUSABLE_GROUPS: &[u16] = &{by_source:?};"
    )
    .unwrap();
    let by_self: Vec<(u32, u16)> = groups
        .iter()
        .filter(|(proto, _)| proto.chars().count() == 1)
        .map(|(proto, g)| (proto.chars().next().unwrap() as u32, sets.id(g)))
        .collect();
    writeln!(
        out,
        "pub(crate) static SELF_GROUPS: &[(u32, u16)] = &{by_self:?};"
    )
    .unwrap();

    // --- case folding ----------------------------------------------------------
    let folds: BTreeMap<u32, String> = rows(&read("case_folding.txt"))
        .into_iter()
        .map(|r| (hex(&r[0]), string(&r[1])))
        .collect();
    emit_map(&mut out, "CASE_FOLDING", &folds);

    // --- canonical decomposition -------------------------------------------------
    let mut ccc = vec![0u8; MAX];
    let mut direct: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for r in rows(&read("decomposition.txt")) {
        let cp = hex(&r[0]);
        ccc[cp as usize] = r[1].parse().expect("combining class");
        if let Some(d) = r.get(2).filter(|d| !d.is_empty()) {
            direct.insert(cp, d.split_whitespace().map(hex).collect());
        }
    }
    fn expand(cp: u32, direct: &BTreeMap<u32, Vec<u32>>, out: &mut String) {
        match direct.get(&cp) {
            Some(parts) => parts.iter().for_each(|&p| expand(p, direct, out)),
            None => out.push(char::from_u32(cp).expect("scalar value")),
        }
    }
    let full: BTreeMap<u32, String> = direct
        .keys()
        .map(|&cp| {
            let mut s = String::new();
            expand(cp, &direct, &mut s);
            (cp, s)
        })
        .collect();
    emit_map(&mut out, "DECOMPOSITION", &full);
    writeln!(
        out,
        "pub(crate) static COMBINING_CLASS: &[(u32, u32, u8)] = &{:?};",
        runs(&ccc, 0)
    )
    .unwrap();

    // --- Public Suffix List ------------------------------------------------------
    emit_suffixes(&mut out, &read("public_suffix_list.dat"), &full, &ccc);

    // --- script sets -------------------------------------------------------------
    let bits: Vec<Vec<u64>> = sets
        .list
        .iter()
        .map(|set| {
            let mut w = vec![0u64; words];
            for &id in set {
                w[id / 64] |= 1 << (id % 64);
            }
            w
        })
        .collect();
    writeln!(
        out,
        "pub(crate) static SCRIPT_SETS: &[[u64; SET_WORDS]] = &{bits:?};"
    )
    .unwrap();

    let target = Path::new(&env::var("OUT_DIR").unwrap()).join("tables.rs");
    fs::write(target, out).unwrap();
}
