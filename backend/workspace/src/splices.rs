use super::Splice;
use std::collections::HashMap;

// Lexical text offsets in persisted edit plans are UTF-16 units. Search for
// anchors in UTF-8 and convert each original segment once, in increasing order.
pub(super) fn changes(before: &str, after: &str) -> Vec<Splice> {
    let mut unique = HashMap::new();
    let mut offset = 0;
    for line in before.split_inclusive('\n').filter(|l| l.ends_with('\n')) {
        unique
            .entry(line)
            .and_modify(|v| *v = None)
            .or_insert(Some(offset));
        offset += line.len();
    }
    let mut changes = Vec::new();
    let (mut old, mut new, mut units) = (0usize, 0usize, 0u32);
    let mut aligned = 0usize;
    let mut pos = 0;
    for line in after.split_inclusive('\n').filter(|l| l.ends_with('\n')) {
        let old_end = before[aligned..].find('\n').map(|n| aligned + n + 1);
        let matching = old_end
            .filter(|&end| &before[aligned..end] == line)
            .map(|_| aligned);
        let at = matching
            .or_else(|| unique.get(line).copied().flatten())
            .filter(|at| *at >= old);
        if let Some(at) = at {
            replace(&before[old..at], &after[new..pos], units, &mut changes);
            units += before[old..at + line.len()].encode_utf16().count() as u32;
            old = at + line.len();
            new = pos + line.len();
            aligned = old;
        } else {
            aligned = old_end.unwrap_or(before.len());
        }
        pos += line.len();
    }
    replace(&before[old..], &after[new..], units, &mut changes);
    changes
}
fn replace(old: &str, new: &str, offset: u32, out: &mut Vec<Splice>) {
    let prefix: usize = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum();
    let (a, b) = (&old[prefix..], &new[prefix..]);
    let suffix: usize = a
        .chars()
        .rev()
        .zip(b.chars().rev())
        .take_while(|(x, y)| x == y)
        .map(|(c, _)| c.len_utf8())
        .sum();
    let (remove, insert) = (&a[..a.len() - suffix], &b[..b.len() - suffix]);
    if !remove.is_empty() || !insert.is_empty() {
        out.push(Splice {
            start: offset + old[..prefix].encode_utf16().count() as u32,
            delete_count: remove.encode_utf16().count() as u32,
            insert: insert.to_owned(),
        });
    }
}
