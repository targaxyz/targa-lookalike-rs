//! Host names: taking one out of a URL, decoding it, and splitting it at the
//! public suffix with the bundled Public Suffix List.

use crate::text::{casefold, nfd, strip};
use crate::{punycode, tables};

/// Longest input looked at when searching for the host of a URL, in
/// characters. A host sits at the start of a URL; nothing past this is read.
const MAX_INPUT_CHARS: usize = 4096;

/// Longest host accepted, in characters. DNS allows 253.
pub(crate) const MAX_HOST_CHARS: usize = 255;

/// A host name split into labels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Host {
    /// Labels as a person reads them: lower-case, punycode decoded.
    pub(crate) labels: Vec<String>,
    /// The same labels with the capitals they were written with: a capital
    /// "I" passes for a small "l" until the name is lower-cased.
    pub(crate) written: Vec<String>,
    /// True when a label holds non-ASCII characters (written so or decoded).
    pub(crate) idn: bool,
    /// Index of the label that starts the registrable domain: the public
    /// suffix plus one label. `None` when the host is a public suffix itself.
    pub(crate) registrable: Option<usize>,
    /// True when the public suffix comes from the private section of the
    /// list (a hosting platform such as "github.io").
    pub(crate) private_suffix: bool,
}

impl Host {
    /// The labels from `start` on, joined with dots.
    pub(crate) fn join(&self, start: usize) -> String {
        self.labels.get(start..).unwrap_or(&[]).join(".")
    }

    /// The registrable domain, as a person reads it.
    pub(crate) fn registrable_domain(&self) -> Option<String> {
        self.registrable.map(|at| self.join(at))
    }

    /// The public suffix, as a person reads it.
    pub(crate) fn suffix(&self) -> String {
        match self.registrable {
            Some(at) => self.join(at + 1),
            None => self.join(0),
        }
    }

    /// The host in ASCII, non-ASCII labels encoded as punycode. `None` when
    /// a label cannot be encoded.
    pub(crate) fn ascii(&self) -> Option<String> {
        let mut out = String::new();
        for (i, label) in self.labels.iter().enumerate() {
            if i > 0 {
                out.push('.');
            }
            if label.is_ascii() {
                out.push_str(label);
            } else {
                out.push_str("xn--");
                out.push_str(&punycode::encode(label)?);
            }
        }
        Some(out)
    }
}

/// The key a domain is compared by: lower-case, Normalization Form D.
pub(crate) fn canonical(domain: &str) -> String {
    nfd(domain)
}

/// The user information of a URL ("user:password" before an "@"), when it
/// reads as a host name itself: "https://paypal.com@evil.example" shows the
/// reader one domain and goes to another.
pub(crate) fn userinfo_host(input: &str) -> Option<Host> {
    let text: String = strip(input).chars().take(MAX_INPUT_CHARS).collect();
    let authority = authority(&text);
    let user = &authority[..authority.rfind('@')?];
    // A scheme-less "name@host" is an e-mail address, not a disguised URL.
    if !text.contains("//") {
        return None;
    }
    parse(user.split([':', '@']).next()?)
}

/// The authority of a URL: what follows the scheme, up to the path.
fn authority(text: &str) -> &str {
    let mut rest = text;
    // A scheme: a letter, then letters, digits, "+", "-" or ".", then "://".
    if let Some(at) = rest.find("://") {
        let scheme = &rest[..at];
        let mut chars = scheme.chars();
        let valid = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
            && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        if valid {
            rest = &rest[at + 3..];
        }
    } else if let Some(after) = rest.strip_prefix("//") {
        rest = after;
    }
    // The authority ends at the path, the query or the fragment.
    let end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    &rest[..end]
}

/// The host part of a URL or of a bare host name, before any decoding.
fn host_part(input: &str) -> Option<String> {
    let text: String = strip(input).chars().take(MAX_INPUT_CHARS).collect();
    let mut rest = authority(&text);
    // Anything before the last "@" is user information, not the host.
    if let Some(at) = rest.rfind('@') {
        rest = &rest[at + 1..];
    }
    if rest.starts_with('[') {
        return None; // an IPv6 address
    }
    if let Some(at) = rest.rfind(':') {
        if rest[at + 1..].chars().all(|c| c.is_ascii_digit()) {
            rest = &rest[..at]; // a port
        }
    }
    // Label separators that host parsing (UTS #46) reads as ".".
    let host: String = rest
        .chars()
        .map(|ch| match ch {
            '\u{3002}' | '\u{ff0e}' | '\u{ff61}' => '.',
            _ => ch,
        })
        .collect();
    let host = host.trim_end_matches('.');
    if host.is_empty() || host.chars().count() > MAX_HOST_CHARS {
        return None;
    }
    Some(host.to_owned())
}

/// White space, control characters and the characters that delimit the
/// parts of a URL: none can be part of a host name.
fn not_in_a_host(ch: char) -> bool {
    ch.is_whitespace()
        || ch.is_control()
        || matches!(ch, ':' | '/' | '\\' | '?' | '#' | '@' | '[' | ']' | '%')
}

/// Parses a host name or a URL. `None` when there is no host name in it: an
/// empty or over-long host, an IP address, an empty label, a label that is
/// not valid punycode, or a character no host name can hold.
pub(crate) fn parse(input: &str) -> Option<Host> {
    let host = host_part(input)?;
    let mut labels = Vec::new();
    let mut written = Vec::new();
    let mut idn = false;
    for raw in host.split('.') {
        if raw.is_empty() || raw.chars().any(not_in_a_host) {
            return None;
        }
        let bytes = raw.as_bytes();
        let as_written = if bytes.len() >= 4 && bytes[..4].eq_ignore_ascii_case(b"xn--") {
            let decoded: Option<String> = punycode::decode(&bytes[4..])?
                .into_iter()
                .map(char::from_u32)
                .collect();
            decoded?
        } else {
            raw.to_owned()
        };
        let label = casefold(&as_written);
        if label.is_empty() || label.chars().any(|c| c == '.' || not_in_a_host(c)) {
            return None;
        }
        idn |= !label.is_ascii();
        labels.push(label);
        written.push(as_written);
    }
    // An IPv4 address: the last label is a number.
    let last = labels.last()?;
    if last.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (suffix_at, private_suffix) = suffix_start(&labels);
    Some(Host {
        registrable: suffix_at.checked_sub(1),
        labels,
        written,
        idn,
        private_suffix,
    })
}

/// Index of the first label of the public suffix, and whether the rule that
/// decided it is from the private section of the list.
///
/// The Public Suffix List algorithm: the longest matching rule wins, an
/// exception rule ("!www.ck") beats a wildcard rule ("*.ck"), and a name no
/// rule matches has its last label as the suffix.
fn suffix_start(labels: &[String]) -> (usize, bool) {
    let n = labels.len();
    // Byte offset of each label in the joined, normalized name.
    let name = nfd(&labels.join("."));
    let mut offsets = Vec::with_capacity(n);
    let mut at = 0;
    for (i, label) in name.split('.').enumerate() {
        offsets.push(at);
        at += label.len() + 1;
        if i + 1 == n {
            break;
        }
    }
    if offsets.len() != n {
        return (n - 1, false); // cannot happen: normalization keeps dots
    }
    let tail = |i: usize| name.get(offsets[i]..).unwrap_or("");
    // No rule is deeper than PSL_MAX_LABELS, so only the last labels matter.
    let first = n.saturating_sub(tables::PSL_MAX_LABELS);
    for i in first..n {
        let flags = tables::suffix_flags(tail(i));
        if flags & 4 != 0 {
            return ((i + 1).min(n - 1), flags & 8 != 0);
        }
        if i + 1 < n {
            let parent = tables::suffix_flags(tail(i + 1));
            if parent & 2 != 0 {
                return (i, parent & 8 != 0);
            }
        }
        if flags & 1 != 0 {
            return (i, flags & 8 != 0);
        }
    }
    (n - 1, false)
}

/// True when the suffix of `labels` is named by a rule of the list, not just
/// the fallback "the last label".
pub(crate) fn known_suffix(host: &Host) -> bool {
    let suffix = canonical(&host.suffix());
    if tables::suffix_flags(&suffix) & 1 != 0 {
        return true;
    }
    // A suffix matched by a wildcard rule: its parent carries the rule.
    match suffix.split_once('.') {
        Some((_, parent)) => tables::suffix_flags(parent) & 2 != 0,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::parse;

    fn registrable(input: &str) -> Option<String> {
        parse(input)?.registrable_domain()
    }

    #[test]
    fn takes_the_host_out_of_a_url() {
        let cases = [
            ("https://www.example.com/path?q=1#top", "example.com"),
            ("HTTP://Example.COM:8080/", "example.com"),
            ("//cdn.example.com/x", "example.com"),
            (
                "https://user:pass@example.com@evil.example/login",
                "evil.example",
            ),
            ("example.com.", "example.com"),
            ("example\u{3002}com", "example.com"),
            ("  example.com/a/b  ", "example.com"),
            ("example.com\\@evil.example", "example.com"),
            ("mailto://x@example.org", "example.org"),
        ];
        for (input, want) in cases {
            assert_eq!(registrable(input).as_deref(), Some(want), "{input}");
        }
        for input in [
            "",
            "http://",
            "http://[::1]/",
            "192.168.0.1",
            "http://10.0.0.1:80/x",
            "a..b",
            ".com.",
            "exa mple.com",
            "xn--abc-9.com",
            "\0\0:.:.",
            "a:b.com",
            "100%.com",
        ] {
            assert_eq!(parse(input), None, "{input:?}");
        }
    }

    /// Cases from the Public Suffix List's own test file.
    #[test]
    fn follows_the_public_suffix_list() {
        let cases = [
            ("COM", None),
            ("example.COM", Some("example.com")),
            ("WwW.example.COM", Some("example.com")),
            ("example", None),
            ("example.example", Some("example.example")),
            ("b.example.example", Some("example.example")),
            ("a.b.example.example", Some("example.example")),
            ("biz", None),
            ("domain.biz", Some("domain.biz")),
            ("b.domain.biz", Some("domain.biz")),
            ("uk.com", None),
            ("example.uk.com", Some("example.uk.com")),
            ("b.example.uk.com", Some("example.uk.com")),
            ("ac", None),
            ("test.ac", Some("test.ac")),
            ("mm", None),
            ("c.mm", None),
            ("b.c.mm", Some("b.c.mm")),
            ("a.b.c.mm", Some("b.c.mm")),
            ("jp", None),
            ("test.jp", Some("test.jp")),
            ("www.test.jp", Some("test.jp")),
            ("ac.jp", None),
            ("test.ac.jp", Some("test.ac.jp")),
            ("kyoto.jp", None),
            ("test.kyoto.jp", Some("test.kyoto.jp")),
            ("ide.kyoto.jp", None),
            ("b.ide.kyoto.jp", Some("b.ide.kyoto.jp")),
            ("a.b.ide.kyoto.jp", Some("b.ide.kyoto.jp")),
            ("c.kobe.jp", None),
            ("b.c.kobe.jp", Some("b.c.kobe.jp")),
            ("a.b.c.kobe.jp", Some("b.c.kobe.jp")),
            ("city.kobe.jp", Some("city.kobe.jp")),
            ("www.city.kobe.jp", Some("city.kobe.jp")),
            ("ck", None),
            ("test.ck", None),
            ("b.test.ck", Some("b.test.ck")),
            ("a.b.test.ck", Some("b.test.ck")),
            ("www.ck", Some("www.ck")),
            ("www.www.ck", Some("www.ck")),
            ("us", None),
            ("test.us", Some("test.us")),
            ("ak.us", None),
            ("test.ak.us", Some("test.ak.us")),
            ("k12.ak.us", None),
            ("test.k12.ak.us", Some("test.k12.ak.us")),
            ("食狮.com.cn", Some("食狮.com.cn")),
            ("食狮.公司.cn", Some("食狮.公司.cn")),
            ("www.食狮.公司.cn", Some("食狮.公司.cn")),
            ("shishi.公司.cn", Some("shishi.公司.cn")),
            ("公司.cn", None),
            ("食狮.中国", Some("食狮.中国")),
            ("www.食狮.中国", Some("食狮.中国")),
            ("shishi.中国", Some("shishi.中国")),
            ("中国", None),
            ("xn--85x722f.com.cn", Some("食狮.com.cn")),
            ("xn--85x722f.xn--55qx5d.cn", Some("食狮.公司.cn")),
            ("www.xn--85x722f.xn--55qx5d.cn", Some("食狮.公司.cn")),
            ("shishi.xn--55qx5d.cn", Some("shishi.公司.cn")),
            ("xn--55qx5d.cn", None),
            ("xn--85x722f.xn--fiqs8s", Some("食狮.中国")),
            ("www.xn--85x722f.xn--fiqs8s", Some("食狮.中国")),
            ("shishi.xn--fiqs8s", Some("shishi.中国")),
            ("xn--fiqs8s", None),
            // The private section: hosting platforms.
            ("github.io", None),
            ("acme.github.io", Some("acme.github.io")),
            ("www.acme.github.io", Some("acme.github.io")),
        ];
        for (input, want) in cases {
            assert_eq!(registrable(input).as_deref(), want, "{input}");
        }
    }

    #[test]
    fn encodes_and_marks_international_names() {
        let host = parse("www.xn--pypal-4ve.com").unwrap();
        assert!(host.idn);
        assert_eq!(host.registrable_domain().as_deref(), Some("pаypal.com"));
        assert_eq!(host.ascii().as_deref(), Some("www.xn--pypal-4ve.com"));
        let host = parse("한국.한국").unwrap();
        assert_eq!(host.suffix(), "한국");
        assert!(!parse("example.com").unwrap().idn);
        assert!(parse("acme.github.io").unwrap().private_suffix);
    }
}
