//! Punycode decoding (RFC 3492), matching Python's `punycode` codec in
//! strict mode, in time O(n log n) for a label of n bytes.

const BASE: u128 = 36;
const MAX_CODE_POINT: u128 = 0x10_FFFF;

/// Decodes the body of an `xn--` label into code points.
///
/// The result may hold surrogate code points (U+D800 to U+DFFF): Python
/// accepts them in a string, so they are kept here as plain numbers. `None`
/// on malformed input.
pub(crate) fn decode(label: &[u8]) -> Option<Vec<u32>> {
    if !label.is_ascii() {
        return None;
    }
    let (basic, extended) = match label.iter().rposition(|&b| b == b'-') {
        Some(cut) => (&label[..cut], &label[cut + 1..]),
        None => (&label[..0], label),
    };

    // Each step inserts one code point at a position in the string so far.
    let mut inserts: Vec<(usize, u32)> = Vec::new();
    let mut code: u128 = 0x80;
    let mut pos: u128 = 0; // Python's `pos + 1`
    let mut bias: u128 = 72;
    let mut at = 0;
    while at < extended.len() {
        let first = at == 0;
        // A generalized variable-length integer.
        let mut delta: u128 = 0;
        let mut weight: u128 = 1;
        let mut k = BASE;
        loop {
            let digit = match extended.get(at)?.to_ascii_uppercase() {
                c @ b'A'..=b'Z' => c - b'A',
                c @ b'0'..=b'9' => c - b'0' + 26,
                _ => return None,
            } as u128;
            at += 1;
            let t = k.saturating_sub(bias).clamp(1, 26);
            // An overflow means a code point far past U+10FFFF: malformed.
            delta = delta.checked_add(digit.checked_mul(weight)?)?;
            if digit < t {
                break;
            }
            weight = weight.checked_mul(BASE - t)?;
            k += BASE;
        }
        let size = (basic.len() + inserts.len() + 1) as u128;
        pos = pos.checked_add(delta)?;
        code = code.checked_add(pos / size)?;
        if code > MAX_CODE_POINT {
            return None;
        }
        pos %= size;
        inserts.push((pos as usize, code as u32));
        pos += 1;

        // Bias adaptation.
        let mut d = if first { delta / 700 } else { delta / 2 };
        d += d / size;
        let mut divisions = 0;
        while d > 455 {
            d /= 35;
            divisions += BASE;
        }
        bias = divisions + 36 * d / (d + 38);
    }
    Some(place(basic, &inserts))
}

/// Encodes a label as the body of an `xn--` label (RFC 3492). `None` when
/// the label is too long to encode without overflow, which no label of a
/// real host name is.
///
/// Time is O(n * d) for a label of n characters, d of them distinct
/// non-ASCII ones; callers pass labels of at most 255 characters.
pub(crate) fn encode(label: &str) -> Option<String> {
    let input: Vec<u32> = label.chars().map(u32::from).collect();
    let mut out: String = label.chars().filter(char::is_ascii).collect();
    let basic = out.len() as u32;
    let mut handled = basic;
    if basic > 0 {
        out.push('-');
    }
    let mut code: u32 = 0x80;
    let mut delta: u32 = 0;
    let mut bias: u32 = 72;
    while (handled as usize) < input.len() {
        let next = input.iter().copied().filter(|&c| c >= code).min()?;
        delta = delta.checked_add((next - code).checked_mul(handled + 1)?)?;
        code = next;
        for &c in &input {
            if c < code {
                delta = delta.checked_add(1)?;
            }
            if c == code {
                let mut q = delta;
                let mut k = 36;
                loop {
                    let t = if k <= bias { 1 } else { (k - bias).min(26) };
                    if q < t {
                        break;
                    }
                    out.push(digit(t + (q - t) % (36 - t)));
                    q = (q - t) / (36 - t);
                    k += 36;
                }
                out.push(digit(q));
                // Bias adaptation.
                let mut d = if handled == basic {
                    delta / 700
                } else {
                    delta / 2
                };
                d += d / (handled + 1);
                let mut divisions = 0;
                while d > 455 {
                    d /= 35;
                    divisions += 36;
                }
                bias = divisions + 36 * d / (d + 38);
                delta = 0;
                handled += 1;
            }
        }
        delta = delta.checked_add(1)?;
        code = code.checked_add(1)?;
    }
    Some(out)
}

fn digit(d: u32) -> char {
    // 0..=25 are "a".."z", 26..=35 are "0".."9"; `d` is always below 36.
    let d = d as u8;
    char::from(if d < 26 { b'a' + d } else { b'0' + (d - 26) })
}

/// Applies the insertions without moving the tail of a vector each time.
///
/// Walking the insertions backwards, each one lands in the n-th slot that
/// later insertions left free; the basic code points fill what remains.
fn place(basic: &[u8], inserts: &[(usize, u32)]) -> Vec<u32> {
    let len = basic.len() + inserts.len();
    let mut out = vec![u32::MAX; len];
    // Fenwick tree counting free slots.
    let mut tree: Vec<usize> = (0..=len).map(|i| i & i.wrapping_neg()).collect();
    let top = if len == 0 {
        0
    } else {
        1 << (usize::BITS - 1 - len.leading_zeros())
    };
    for &(pos, code) in inserts.iter().rev() {
        // Find the free slot with exactly `pos` free slots before it.
        let mut index = 0;
        let mut before = pos;
        let mut step = top;
        while step > 0 {
            let next = index + step;
            if next <= len && tree[next] <= before {
                index = next;
                before -= tree[next];
            }
            step >>= 1;
        }
        if let Some(slot) = out.get_mut(index) {
            *slot = code;
        }
        let mut i = index + 1;
        while i <= len {
            tree[i] -= 1;
            i += i & i.wrapping_neg();
        }
    }
    let mut rest = basic.iter();
    for slot in out.iter_mut().filter(|slot| **slot == u32::MAX) {
        *slot = rest.next().map_or(0, |&b| u32::from(b));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{decode, encode};

    #[test]
    fn encodes_known_labels() {
        assert_eq!(encode("münchen").as_deref(), Some("mnchen-3ya"));
        assert_eq!(encode("pаypal").as_deref(), Some("pypal-4ve"));
        assert_eq!(encode("аррӏе").as_deref(), Some("80ak6aa92e"));
        assert_eq!(
            encode("ليهمابتكلموشعربي؟").as_deref(),
            Some("egbpdaj6bu4bxfgehfvwxn")
        );
        assert_eq!(encode("食狮").as_deref(), Some("85x722f"));
        assert_eq!(encode("abc").as_deref(), Some("abc-"));
        // Round trip through the decoder.
        for label in ["bücher", "한국", "a\u{10ffff}b", "ñandú-ñ", "\u{80}"] {
            let back: String = decode(encode(label).unwrap().as_bytes())
                .unwrap()
                .into_iter()
                .filter_map(char::from_u32)
                .collect();
            assert_eq!(back, label);
        }
    }

    fn text(label: &str) -> Option<String> {
        decode(label.as_bytes()).map(|v| v.into_iter().filter_map(char::from_u32).collect())
    }

    #[test]
    fn decodes_known_labels() {
        assert_eq!(text("mnchen-3ya").as_deref(), Some("münchen"));
        assert_eq!(text("MNCHEN-3YA").as_deref(), Some("MüNCHEN"));
        assert_eq!(text("pypal-4ve").as_deref(), Some("pаypal"));
        assert_eq!(text("80ak6aa92e").as_deref(), Some("аррӏе"));
        assert_eq!(
            text("egbpdaj6bu4bxfgehfvwxn").as_deref(),
            Some("ليهمابتكلموشعربي؟")
        );
        assert_eq!(text("").as_deref(), Some(""));
        assert_eq!(text("-").as_deref(), Some(""));
        assert_eq!(text("abc-").as_deref(), Some("abc"));
    }

    #[test]
    fn rejects_malformed_labels() {
        assert_eq!(decode(b"!!!"), None);
        assert_eq!(decode(b"abc-9"), None); // truncated
        assert_eq!(decode(b"99999999999999"), None); // past U+10FFFF
        assert_eq!(decode("é".as_bytes()), None);
    }

    #[test]
    fn keeps_surrogates_as_numbers() {
        // What Python returns for b"099ba".decode("punycode"): "\udcb8\udcb8".
        assert_eq!(decode(b"099ba"), Some(vec![0xDCB8, 0xDCB8]));
        assert_eq!(decode(b"0b9b"), Some(vec![0xD812]));
    }

    #[test]
    fn long_labels_decode_in_order() {
        // 20,000 insertions at the front: quadratic if done by shifting.
        let label = format!("{}-{}", "a".repeat(20_000), "a".repeat(20_000));
        let out = decode(label.as_bytes());
        assert_eq!(out.map(|v| v.len()), Some(40_000));
    }
}
