//! Three-way merge of a note, line by line: the same rules as `merge3` in
//! src/merge.ts, which the editor uses when an agent changes an open note.
//!
//! Sync uses it when a note was changed on two devices before they could sync.
//! `base` is the note as both last had it. Changes to different lines are
//! combined; if both sides changed the same lines differently the merge gives up
//! (None) and both versions are kept.

pub fn merge3(base: &str, mine: &str, theirs: &str) -> Option<String> {
    if mine == theirs || theirs == base {
        return Some(mine.to_string());
    }
    if mine == base {
        return Some(theirs.to_string());
    }
    let b = lines(base);
    let a = lines(mine);
    let t = lines(theirs);
    let mut hunks: Vec<(Hunk, bool)> = Vec::new(); // (hunk, from mine)
    for h in diff(&b, &a) {
        hunks.push((h, true));
    }
    for h in diff(&b, &t) {
        hunks.push((h, false));
    }
    if hunks.iter().any(|(h, _)| h.too_big) {
        return None;
    }
    hunks.sort_by(|(x, _), (y, _)| x.start.cmp(&y.start).then(x.end.cmp(&y.end)));

    let mut out: Vec<&str> = Vec::new();
    let mut at = 0;
    let mut i = 0;
    while i < hunks.len() {
        let mut end = hunks[i].0.end;
        let mut j = i + 1;
        while j < hunks.len() && overlaps(&hunks[j].0, end, &hunks[i..j]) {
            end = end.max(hunks[j].0.end);
            j += 1;
        }
        let region = &hunks[i..j];
        let start = region[0].0.start;
        out.extend_from_slice(&b[at..start]);
        let has_mine = region.iter().any(|(_, m)| *m);
        let has_theirs = region.iter().any(|(_, m)| !*m);
        if !(has_mine && has_theirs) {
            let side = if has_mine { &a } else { &t };
            out.extend(apply(&b, start, end, region.iter().map(|(h, _)| h), side));
        } else {
            let from_mine = apply(&b, start, end, region.iter().filter(|(_, m)| *m).map(|(h, _)| h), &a);
            let from_theirs = apply(&b, start, end, region.iter().filter(|(_, m)| !*m).map(|(h, _)| h), &t);
            if from_mine.concat() != from_theirs.concat() {
                return None;
            }
            out.extend(from_mine);
        }
        at = end;
        i = j;
    }
    out.extend_from_slice(&b[at..]);
    Some(out.concat())
}

#[derive(Debug, Clone)]
struct Hunk {
    /// Lines start..end of the base are replaced by lines from..to of the side.
    start: usize,
    end: usize,
    from: usize,
    to: usize,
    too_big: bool,
}

fn overlaps(h: &Hunk, end: usize, region: &[(Hunk, bool)]) -> bool {
    if h.start < end {
        return true;
    }
    // Two changes that touch only overlap if one of them inserts lines at that
    // point, because then the order of the inserted lines would be a guess.
    if h.start == end {
        return h.start == h.end || region.iter().any(|(r, _)| r.end == end && r.start == r.end);
    }
    false
}

/// The base lines start..end with the hunks (all from one side) applied.
fn apply<'a, 'h>(base: &[&'a str], start: usize, end: usize, hunks: impl Iterator<Item = &'h Hunk>, side: &[&'a str]) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut at = start;
    for h in hunks {
        out.extend_from_slice(&base[at..h.start]);
        out.extend_from_slice(&side[h.from..h.to]);
        at = h.end;
    }
    out.extend_from_slice(&base[at..end]);
    out
}

/// Splits text into lines, each keeping its line ending, so joining gives it back.
fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// Longest common subsequence diff of two line lists, as replaced ranges.
fn diff(x: &[&str], y: &[&str]) -> Vec<Hunk> {
    let mut pre = 0;
    while pre < x.len() && pre < y.len() && x[pre] == y[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < x.len() - pre && suf < y.len() - pre && x[x.len() - 1 - suf] == y[y.len() - 1 - suf] {
        suf += 1;
    }
    let xs = &x[pre..x.len() - suf];
    let ys = &y[pre..y.len() - suf];
    if xs.is_empty() && ys.is_empty() {
        return Vec::new();
    }
    let (n, m) = (xs.len(), ys.len());
    // Notes are small; a table this big means something odd, so keep both versions.
    if n * m > 4_000_000 {
        return vec![Hunk { start: pre, end: pre + n, from: pre, to: pre + m, too_big: true }];
    }
    // lcs[i][j] = length of the LCS of xs[i..] and ys[j..]
    let w = m + 1;
    let mut lcs = vec![0u32; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i * w + j] = if xs[i] == ys[j] { lcs[(i + 1) * w + j + 1] + 1 } else { lcs[(i + 1) * w + j].max(lcs[i * w + j + 1]) };
        }
    }
    let mut hunks = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut open: Option<Hunk> = None;
    while i < n || j < m {
        if i < n && j < m && xs[i] == ys[j] {
            if let Some(h) = open.take() {
                hunks.push(h);
            }
            i += 1;
            j += 1;
            continue;
        }
        let h = open.get_or_insert(Hunk { start: pre + i, end: pre + i, from: pre + j, to: pre + j, too_big: false });
        if j < m && (i == n || lcs[i * w + j + 1] >= lcs[(i + 1) * w + j]) {
            j += 1;
            h.to = pre + j;
        } else {
            i += 1;
            h.end = pre + i;
        }
    }
    if let Some(h) = open {
        hunks.push(h);
    }
    hunks
}

#[cfg(test)]
mod tests {
    use super::merge3;

    #[test]
    fn different_paragraphs_merge() {
        let base = "# Plan\n\nOne\n\nTwo\n\nThree\n";
        let phone = "# Plan\n\nOne, from the phone\n\nTwo\n\nThree\n";
        let pc = "# Plan\n\nOne\n\nTwo\n\nThree, from the PC\n";
        assert_eq!(merge3(base, phone, pc).unwrap(), "# Plan\n\nOne, from the phone\n\nTwo\n\nThree, from the PC\n");
    }

    #[test]
    fn same_line_changed_both_ways_gives_up() {
        assert_eq!(merge3("a\nb\n", "a\nB1\n", "a\nB2\n"), None);
    }

    #[test]
    fn same_change_on_both_sides_is_fine() {
        assert_eq!(merge3("a\nb\n", "a\nc\n", "a\nc\n").unwrap(), "a\nc\n");
    }

    #[test]
    fn additions_at_the_end_by_both_sides_give_up() {
        // Which comes first would be a guess.
        assert_eq!(merge3("a\n", "a\nx\n", "a\ny\n"), None);
    }

    #[test]
    fn one_side_unchanged_takes_the_other() {
        assert_eq!(merge3("a\n", "a\n", "b\n").unwrap(), "b\n");
        assert_eq!(merge3("a\n", "b\n", "a\n").unwrap(), "b\n");
    }

    #[test]
    fn new_on_both_sides_with_different_text_gives_up() {
        assert_eq!(merge3("", "mine\n", "theirs\n"), None);
    }
}
