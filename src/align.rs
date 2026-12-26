//! Lines up two sequences of lines (or bytes) so equal and similar parts sit side by side.
//! The scoring rules and their sources are listed in MECHANICS.md.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Method {
    Unaligned,
    Standard,
    Myers,
    Patience,
}

impl Method {
    pub const ALL: [Method; 4] = [Method::Standard, Method::Myers, Method::Patience, Method::Unaligned];
    pub fn label(self) -> &'static str {
        match self {
            Method::Unaligned => "Line by line (no alignment)",
            Method::Standard => "Standard",
            Method::Myers => "Myers",
            Method::Patience => "Patience",
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AlignOpts {
    pub method: Method,
    pub skew: usize,
    pub closeness: bool,
    pub never_align_diffs: bool,
}

pub const SKEW_DEFAULT: usize = 2000;
pub const SKEW_MAX: usize = 30000;

impl Default for AlignOpts {
    fn default() -> Self {
        Self { method: Method::Standard, skew: SKEW_DEFAULT, closeness: true, never_align_diffs: false }
    }
}

const GAP: i32 = -20;
const BOTH_BLANK: i32 = -10;
const NEVER: i32 = -5000;
const DIFFERENT: i32 = -18;
const ONE_BLANK: i32 = -11;
const CLOSE_SCALE: i32 = 25;
const CLOSE_FLOOR: i32 = -40;
const WEIGHT_MAX: i32 = 20;
/// Largest scoring grid worked out in full; bigger blocks are paired in order.
const MAX_CELLS: usize = 4_000_000;

pub type Pair = (Option<usize>, Option<usize>);

struct Side<'a> {
    keys: &'a [String],
    ids: Vec<u32>,
    hist: Vec<Vec<(u8, u16)>>,
    weight: Vec<i32>,
}

struct Aligner<'a> {
    l: Side<'a>,
    r: Side<'a>,
    raw_len: Option<(&'a [usize], &'a [usize])>,
    o: &'a AlignOpts,
    out: Vec<Pair>,
}

fn histogram(s: &str) -> Vec<(u8, u16)> {
    let mut counts = [0u16; 256];
    for b in s.bytes() {
        counts[b as usize] = counts[b as usize].saturating_add(1);
    }
    (0..=255u8).filter(|b| counts[*b as usize] > 0).map(|b| (b, counts[b as usize])).collect()
}

/// `raw_len` holds the lengths of the lines as shown, before unimportant text was removed.
pub fn align<'a>(
    l: &'a [String],
    r: &'a [String],
    raw_len: Option<(&'a [usize], &'a [usize])>,
    o: &'a AlignOpts,
) -> Vec<Pair> {
    if o.method == Method::Unaligned {
        return (0..l.len().max(r.len()))
            .map(|i| ((i < l.len()).then_some(i), (i < r.len()).then_some(i)))
            .collect();
    }
    let mut table: HashMap<&'a str, u32> = HashMap::new();
    let mut intern = |keys: &'a [String]| -> Vec<u32> {
        keys.iter()
            .map(|k| {
                let next = table.len() as u32;
                *table.entry(k.as_str()).or_insert(next)
            })
            .collect()
    };
    let side = |keys: &'a [String], ids| Side {
        ids,
        hist: keys.iter().map(|k| histogram(k)).collect(),
        weight: keys
            .iter()
            .map(|k| (k.chars().filter(|c| !c.is_whitespace()).count() as i32).clamp(1, WEIGHT_MAX))
            .collect(),
        keys,
    };
    let li = intern(l);
    let ri = intern(r);
    let mut a = Aligner { l: side(l, li), r: side(r, ri), raw_len, o, out: Vec::with_capacity(l.len().max(r.len())) };
    a.block(0..l.len(), 0..r.len(), 0);
    a.out
}

impl Aligner<'_> {
    fn same(&self, i: usize, j: usize) -> bool {
        self.l.ids[i] == self.r.ids[j]
    }

    fn block(&mut self, mut a: Range<usize>, mut b: Range<usize>, depth: usize) {
        while a.start < a.end && b.start < b.end && self.same(a.start, b.start) {
            self.out.push((Some(a.start), Some(b.start)));
            a.start += 1;
            b.start += 1;
        }
        let mut tail = 0;
        while a.start < a.end && b.start < b.end && self.same(a.end - 1, b.end - 1) {
            a.end -= 1;
            b.end -= 1;
            tail += 1;
        }
        if a.is_empty() || b.is_empty() {
            self.out.extend(a.clone().map(|i| (Some(i), None)));
            self.out.extend(b.clone().map(|j| (None, Some(j))));
        } else {
            let anchors = match self.o.method {
                Method::Myers => {
                    let limit = self.o.skew.min(SKEW_MAX);
                    myers(&self.l.ids[a.clone()], &self.r.ids[b.clone()], limit)
                        .into_iter()
                        .map(|(i, j)| (i + a.start, j + b.start))
                        .collect()
                }
                _ if depth < 64 => self.unique_anchors(&a, &b),
                _ => Vec::new(),
            };
            if anchors.is_empty() {
                self.gap(a.clone(), b.clone());
            } else {
                let (mut i0, mut j0) = (a.start, b.start);
                for (i, j) in anchors {
                    if self.o.method == Method::Myers {
                        self.gap(i0..i, j0..j);
                    } else {
                        self.block(i0..i, j0..j, depth + 1);
                    }
                    self.out.push((Some(i), Some(j)));
                    (i0, j0) = (i + 1, j + 1);
                }
                if self.o.method == Method::Myers {
                    self.gap(i0..a.end, j0..b.end);
                } else {
                    self.block(i0..a.end, j0..b.end, depth + 1);
                }
            }
        }
        self.out.extend((0..tail).map(|k| (Some(a.end + k), Some(b.end + k))));
    }

    /// Lines that occur exactly once on each side, kept in increasing order on both.
    fn unique_anchors(&self, a: &Range<usize>, b: &Range<usize>) -> Vec<(usize, usize)> {
        // Small blocks get the full scoring grid straight away with the standard method.
        if self.o.method == Method::Standard && a.len() * b.len() <= 250_000 {
            return Vec::new();
        }
        let mut seen: HashMap<u32, (u32, usize, u32, usize)> = HashMap::new();
        for i in a.clone() {
            let e = seen.entry(self.l.ids[i]).or_insert((0, 0, 0, 0));
            e.0 += 1;
            e.1 = i;
        }
        for j in b.clone() {
            if let Some(e) = seen.get_mut(&self.r.ids[j]) {
                e.2 += 1;
                e.3 = j;
            }
        }
        let mut pairs: Vec<(usize, usize)> = seen
            .iter()
            .filter(|(_, e)| e.0 == 1 && e.2 == 1)
            .map(|(_, e)| (e.1, e.3))
            .filter(|&(i, j)| !self.l.keys[i].trim().is_empty() && i.abs_diff(j) <= self.o.skew + a.start.abs_diff(b.start))
            .collect();
        pairs.sort_unstable();
        longest_increasing(&pairs)
    }

    fn score(&self, i: usize, j: usize, dense: &[u16; 256]) -> i32 {
        let (la, lb) = (self.l.keys[i].len() as i32, self.r.keys[j].len() as i32);
        if self.same(i, j) {
            if la == 0 {
                return BOTH_BLANK;
            }
            let uneven = self.raw_len.is_some_and(|(a, b)| a[i] != b[j]);
            return 2 * (self.l.weight[i] + self.r.weight[j]) - uneven as i32;
        }
        if self.o.never_align_diffs {
            return NEVER;
        }
        if !self.o.closeness {
            return DIFFERENT;
        }
        if la == 0 || lb == 0 {
            return ONE_BLANK;
        }
        let shared: i32 = self.r.hist[j].iter().map(|&(b, n)| n.min(dense[b as usize]) as i32).sum();
        let n = 3 * shared - la - lb;
        if n > 0 { CLOSE_SCALE * n / la.min(lb) } else { (4 * n - 1).max(CLOSE_FLOOR) }
    }

    /// Finds the best scoring arrangement of a block, working from its end to its start.
    fn gap(&mut self, a: Range<usize>, b: Range<usize>) {
        let (n, m) = (a.len(), b.len());
        if n == 0 || m == 0 || n * m > MAX_CELLS {
            if self.o.never_align_diffs {
                self.out.extend(a.map(|i| (Some(i), None)));
                self.out.extend(b.map(|j| (None, Some(j))));
            } else {
                self.out.extend((0..n.max(m)).map(|k| {
                    ((k < n).then_some(a.start + k), (k < m).then_some(b.start + k))
                }));
            }
            return;
        }
        const PAIR: u8 = 3;
        const LEFT: u8 = 1;
        const RIGHT: u8 = 2;
        let w = m + 1;
        let mut dir = vec![0u8; (n + 1) * w];
        let mut row: Vec<i32> = (0..=m).map(|j| (m - j) as i32 * GAP).collect();
        dir[n * w..n * w + m].fill(RIGHT);
        for i in (0..n).rev() {
            let mut dense = [0u16; 256];
            for &(c, k) in &self.l.hist[a.start + i] {
                dense[c as usize] = k;
            }
            let mut diag = row[m];
            row[m] += GAP;
            dir[i * w + m] = LEFT;
            for j in (0..m).rev() {
                let mut best = diag + self.score(a.start + i, b.start + j, &dense);
                let mut d = PAIR;
                if row[j] + GAP > best {
                    best = row[j] + GAP;
                    d = LEFT;
                }
                if row[j + 1] + GAP > best {
                    best = row[j + 1] + GAP;
                    d = RIGHT;
                }
                diag = row[j];
                row[j] = best;
                dir[i * w + j] = d;
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n || j < m {
            match dir[i * w + j] {
                PAIR => {
                    self.out.push((Some(a.start + i), Some(b.start + j)));
                    i += 1;
                    j += 1;
                }
                LEFT => {
                    self.out.push((Some(a.start + i), None));
                    i += 1;
                }
                _ => {
                    self.out.push((None, Some(b.start + j)));
                    j += 1;
                }
            }
        }
    }
}

fn longest_increasing(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut tails: Vec<usize> = Vec::new();
    let mut prev = vec![usize::MAX; pairs.len()];
    for (k, p) in pairs.iter().enumerate() {
        let at = tails.partition_point(|&t| pairs[t].1 < p.1);
        if at > 0 {
            prev[k] = tails[at - 1];
        }
        if at == tails.len() { tails.push(k) } else { tails[at] = k }
    }
    let mut out = Vec::with_capacity(tails.len());
    let mut k = tails.last().copied().unwrap_or(usize::MAX);
    while k != usize::MAX {
        out.push(pairs[k]);
        k = prev[k];
    }
    out.reverse();
    out
}

/// Greedy shortest-edit search. Gives up after `limit` edits and returns no matches.
pub fn myers<T: PartialEq>(a: &[T], b: &[T], limit: usize) -> Vec<(usize, usize)> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = ((n + m) as usize).min(limit) as isize;
    let off = max + 1;
    let mut v = vec![0isize; (2 * max + 3) as usize];
    let mut trace: Vec<Vec<i32>> = Vec::new();
    let mut found = None;
    'search: for d in 0..=max {
        trace.push(v[(off - d) as usize..=(off + d) as usize].iter().map(|x| *x as i32).collect());
        let mut k = -d;
        while k <= d {
            let mut x = if k == -d || (k != d && v[(off + k - 1) as usize] < v[(off + k + 1) as usize]) {
                v[(off + k + 1) as usize]
            } else {
                v[(off + k - 1) as usize] + 1
            };
            let mut y = x - k;
            while x < n && y < m && y >= 0 && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[(off + k) as usize] = x;
            if x >= n && y >= m {
                found = Some(d);
                break 'search;
            }
            k += 2;
        }
    }
    let Some(last) = found else { return Vec::new() };
    let mut out = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (1..=last).rev() {
        // trace[d] is the state left behind by step d - 1, for diagonals -d..=d.
        let t = &trace[d as usize];
        let at = |k: isize| t[(k + d) as usize] as isize;
        let k = x - y;
        let pk = if k == -d || (k != d && at(k - 1) < at(k + 1)) { k + 1 } else { k - 1 };
        let px = at(pk);
        let py = px - pk;
        while x > px && y > py && x > 0 && y > 0 && a[x as usize - 1] == b[y as usize - 1] {
            x -= 1;
            y -= 1;
            out.push((x as usize, y as usize));
        }
        (x, y) = (px, py);
    }
    while x > 0 && y > 0 {
        x -= 1;
        y -= 1;
        out.push((x as usize, y as usize));
    }
    out.reverse();
    out
}

/// For a pair of lines: which characters on each side are not shared with the other.
pub fn char_diff(a: &str, b: &str, ignore_case: bool) -> (Vec<bool>, Vec<bool>) {
    let (ta, tb): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut da = vec![true; ta.len()];
    let mut db = vec![true; tb.len()];
    for (i, j) in char_pairs(a, b, ignore_case) {
        da[i] = false;
        db[j] = false;
    }
    whole_words(&ta, &mut da);
    whole_words(&tb, &mut db);
    (da, db)
}

/// Which characters of two lines belong together, in order.
pub fn char_pairs(a: &str, b: &str, ignore_case: bool) -> Vec<(usize, usize)> {
    let fold = |s: &str| -> Vec<char> {
        s.chars().map(|c| if ignore_case { c.to_lowercase().next().unwrap_or(c) } else { c }).collect()
    };
    let (ca, cb) = (fold(a), fold(b));
    let pre = ca.iter().zip(&cb).take_while(|(x, y)| x == y).count();
    let max_suf = ca.len().min(cb.len()) - pre;
    let suf = ca.iter().rev().zip(cb.iter().rev()).take(max_suf).take_while(|(x, y)| x == y).count();
    let (ea, eb) = (ca.len() - suf, cb.len() - suf);
    let mut out: Vec<_> = (0..pre).map(|i| (i, i)).collect();
    let pairs = myers(&ca[pre..ea], &cb[pre..eb], 600);
    // Matches of a character or two between changes are noise, so they're left out.
    let mut k = 0;
    while k < pairs.len() {
        let mut e = k + 1;
        while e < pairs.len() && pairs[e].0 == pairs[e - 1].0 + 1 && pairs[e].1 == pairs[e - 1].1 + 1 {
            e += 1;
        }
        if e - k >= 3 {
            out.extend(pairs[k..e].iter().map(|&(i, j)| (pre + i, pre + j)));
        }
        k = e;
    }
    out.extend((0..suf).map(|i| (ea + i, eb + i)));
    out
}

/// The spot in the second line that matches character `at` of the first. It goes by the text both share, so
/// something longer or shorter earlier in the line doesn't throw it off. With nothing shared nearby it's the same
/// distance along, or the end when the second line is too short.
pub fn same_place(pairs: &[(usize, usize)], at: usize, len: usize) -> usize {
    let k = pairs.partition_point(|p| p.0 < at);
    if let Some(p) = pairs.get(k).filter(|p| p.0 == at) {
        return p.1;
    }
    let (a, b) = if k == 0 { (0, 0) } else { (pairs[k - 1].0 + 1, pairs[k - 1].1 + 1) };
    let next = pairs.get(k).map_or(len, |p| p.1);
    (b + at - a).min(next)
}

/// Marks the odd letter or two a changed word still shares, which would only break it up on screen.
fn whole_words(text: &[char], marks: &mut [bool]) {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    let mut a = 0;
    while a < text.len() {
        let b = a + text[a..].iter().take_while(|&&c| part(c)).count();
        if marks[a..b].contains(&true) {
            let mut i = a;
            while i < b {
                let n = marks[i..b].iter().take_while(|&&m| m == marks[i]).count();
                if !marks[i] && n < 3 {
                    marks[i..i + n].fill(true);
                }
                i += n;
            }
        }
        a = b.max(a + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spot_in_a_line_finds_its_place_in_the_other() {
        let place = |a: &str, b: &str, part: &str| same_place(&char_pairs(a, b, false), a.find(part).unwrap(), b.len());
        assert_eq!(place("the red fox", "the blue fox", "red"), 4);
        assert_eq!(place("the red fox", "the blue fox", "fox"), 9);
        assert_eq!(place("load(path, skip):", "reload(path):", ", skip"), 11, "after the text they share");
        assert_eq!(place("0123456789", "abcdefghijklmn", "4"), 4, "nothing shared, so the same distance along");
        assert_eq!(place("0123456789", "abc", "7"), 3, "too short, so the end");
        assert_eq!(place("abc", "", "b"), 0);
    }

    fn lines(s: &str) -> Vec<String> {
        s.split('|').map(String::from).collect()
    }

    fn check_complete(p: &[Pair], n: usize, m: usize) {
        assert_eq!(p.iter().filter_map(|x| x.0).collect::<Vec<_>>(), (0..n).collect::<Vec<_>>());
        assert_eq!(p.iter().filter_map(|x| x.1).collect::<Vec<_>>(), (0..m).collect::<Vec<_>>());
    }

    #[test]
    fn every_method_keeps_every_line_in_order() {
        let a = lines("one|two|three|four|five|six|seven");
        let b = lines("zero|one|three|fourth|five|new line here|seven|eight");
        for method in Method::ALL {
            let o = AlignOpts { method, ..Default::default() };
            check_complete(&align(&a, &b, None, &o), a.len(), b.len());
        }
    }

    #[test]
    fn inserted_line_becomes_a_one_sided_row() {
        let a = lines("alpha line|beta line|gamma line");
        let b = lines("alpha line|something entirely new 12345|beta line|gamma line");
        let p = align(&a, &b, None, &AlignOpts::default());
        assert_eq!(p[1], (None, Some(1)));
        assert_eq!(p[2], (Some(1), Some(2)));
    }

    #[test]
    fn similar_lines_are_paired_by_closeness() {
        let a = lines("let total = price * count;|return total;");
        let b = lines("// 0123456789 QQQ|let total = price * amount;|return total;");
        let p = align(&a, &b, None, &AlignOpts::default());
        assert!(p.contains(&(Some(0), Some(1))), "{p:?}");
    }

    #[test]
    fn never_align_keeps_changes_apart() {
        let a = lines("same|old text|same2");
        let b = lines("same|new text|same2");
        let o = AlignOpts { never_align_diffs: true, ..Default::default() };
        assert_eq!(align(&a, &b, None, &o).len(), 4);
    }

    #[test]
    fn myers_matches_a_known_case() {
        let a: Vec<char> = "ABCABBA".chars().collect();
        let b: Vec<char> = "CBABAC".chars().collect();
        let p = myers(&a, &b, 100);
        assert_eq!(p.len(), 4);
        assert!(p.iter().all(|&(i, j)| a[i] == b[j]));
        assert!(p.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1));
    }

    #[test]
    fn big_inputs_finish() {
        let a: Vec<String> = (0..30_000).map(|i| format!("row {i}")).collect();
        let b: Vec<String> = (0..30_000).filter(|i| i % 97 != 0).map(|i| if i % 53 == 0 { format!("changed {i}") } else { format!("row {i}") }).collect();
        for method in Method::ALL {
            let o = AlignOpts { method, ..Default::default() };
            check_complete(&align(&a, &b, None, &o), a.len(), b.len());
        }
    }
}
