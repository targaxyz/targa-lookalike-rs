//! Optimal string alignment distance: insertions, deletions, substitutions
//! and swaps of two adjacent characters.

/// Distance from every prefix of `x` to the whole of `y`, capped.
///
/// `out[len]` is the distance between `x[..len]` and `y` when that is at most
/// `limit`, and `limit + 1` otherwise. Only a band of `2 * limit + 1` cells
/// per row is filled in, so the time is O(len(x) * min(len(y), limit)).
pub(crate) fn prefix_distances(x: &[char], y: &[char], limit: usize) -> Vec<usize> {
    let m = y.len();
    // No distance exceeds the longer length; this also keeps `limit + 1` from overflowing.
    let limit = limit.min(x.len().max(m));
    let over = limit + 1;
    let mut prev2 = vec![over; m + 1];
    let mut prev = vec![over; m + 1];
    let mut cur = vec![over; m + 1];
    for (j, cell) in prev.iter_mut().enumerate().take(limit + 1) {
        *cell = j;
    }
    let mut out = Vec::with_capacity(x.len() + 1);
    out.push(prev[m]);
    for i in 1..=x.len() {
        let lo = i.saturating_sub(limit);
        let hi = m.min(i + limit);
        if lo > hi {
            // The band has left the table: every longer prefix is too far.
            out.push(over);
            continue;
        }
        if lo == 0 {
            cur[0] = i;
        } else {
            cur[lo - 1] = over;
        }
        for j in lo.max(1)..=hi {
            let cost = usize::from(x[i - 1] != y[j - 1]);
            let mut best = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && x[i - 1] == y[j - 2] && x[i - 2] == y[j - 1] {
                best = best.min(prev2[j - 2] + 1);
            }
            cur[j] = best.min(over);
        }
        out.push(if hi == m { cur[m] } else { over });
        std::mem::swap(&mut prev2, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    out
}

/// The distance between `x` and `y`.
pub(crate) fn osa(x: &[char], y: &[char]) -> usize {
    prefix_distances(x, y, usize::MAX).pop().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::{osa, prefix_distances};

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    /// The textbook version, without a band.
    fn reference(x: &[char], y: &[char]) -> usize {
        let mut d = vec![vec![0usize; y.len() + 1]; x.len() + 1];
        for (i, row) in d.iter_mut().enumerate() {
            row[0] = i;
        }
        d[0] = (0..=y.len()).collect();
        for i in 1..=x.len() {
            for j in 1..=y.len() {
                let cost = usize::from(x[i - 1] != y[j - 1]);
                d[i][j] = (d[i - 1][j] + 1)
                    .min(d[i][j - 1] + 1)
                    .min(d[i - 1][j - 1] + cost);
                if i > 1 && j > 1 && x[i - 1] == y[j - 2] && x[i - 2] == y[j - 1] {
                    d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
                }
            }
        }
        d[x.len()][y.len()]
    }

    #[test]
    fn known_distances() {
        assert_eq!(osa(&chars("telgram"), &chars("telegram")), 1);
        assert_eq!(osa(&chars("ab"), &chars("ba")), 1);
        assert_eq!(osa(&chars("ca"), &chars("abc")), 3);
        assert_eq!(osa(&chars(""), &chars("abc")), 3);
        assert_eq!(osa(&chars("abc"), &chars("")), 3);
        assert_eq!(osa(&chars(""), &chars("")), 0);
    }

    #[test]
    fn band_agrees_with_the_full_table() {
        // A small deterministic generator; three letters make collisions common.
        let mut state = 39u32;
        let mut next = |n: u32| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 16) % n
        };
        for _ in 0..3000 {
            let x: Vec<char> = (0..next(9))
                .map(|_| char::from(b'a' + next(3) as u8))
                .collect();
            let y: Vec<char> = (0..next(9))
                .map(|_| char::from(b'a' + next(3) as u8))
                .collect();
            for limit in 0..5 {
                let got = prefix_distances(&x, &y, limit);
                assert_eq!(got.len(), x.len() + 1);
                for (len, &d) in got.iter().enumerate() {
                    let want = reference(&x[..len], &y).min(limit + 1);
                    assert_eq!(d, want, "{x:?} {y:?} len {len} limit {limit}");
                }
            }
            assert_eq!(osa(&x, &y), reference(&x, &y));
        }
    }
}
