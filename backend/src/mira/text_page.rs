/// Product text offsets are UTF-16 code units. A page boundary never splits a character.
pub(crate) struct Page<'a> {
    pub text: &'a str,
    pub next: Option<usize>,
}
impl<'a> Page<'a> {
    /// Return the first page and whether more text follows it.
    pub(crate) fn prefix(text: &'a str, limit: usize) -> (&'a str, bool) {
        if text.len() <= limit {
            return (text, false);
        }
        let page =
            Self::read(text, 0, limit).expect("offset zero is a character boundary");
        (page.text, page.next.is_some())
    }

    pub fn read(text: &'a str, offset: usize, limit: usize) -> Option<Self> {
        let mut units = 0;
        let mut start = None;
        for (i, ch) in text.char_indices() {
            if units == offset {
                start = Some(i);
            }
            let after = units + ch.len_utf16();
            if after > offset.saturating_add(limit) {
                return Some(Self {
                    text: &text[start?..i],
                    next: Some(units),
                });
            }
            units = after;
        }
        let start = start.or_else(|| (units == offset).then_some(text.len()))?;
        Some(Self {
            text: &text[start..],
            next: None,
        })
    }
}

/// Character boundaries for repeated reads of the same immutable UTF-8 text.
pub(super) struct Index {
    pub length: usize,
    checkpoints: Vec<(usize, usize)>,
}

impl Index {
    pub fn new(text: &str) -> Self {
        let mut checkpoints = Vec::new();
        let mut length = text.len();
        if !text.is_ascii() {
            length = 0;
            for (byte, ch) in text.char_indices() {
                if length >= checkpoints.len() * 8192 {
                    checkpoints.push((length, byte));
                }
                length += ch.len_utf16();
            }
        }
        Self {
            length,
            checkpoints,
        }
    }

    pub fn read<'a>(
        &self,
        text: &'a str,
        offset: usize,
        limit: usize,
    ) -> Option<Page<'a>> {
        if offset > self.length {
            return None;
        }
        if self.checkpoints.is_empty() {
            let end = offset.saturating_add(limit).min(self.length);
            return Some(Page {
                text: text.get(offset..end)?,
                next: (end < self.length).then_some(end),
            });
        }
        let end = self
            .checkpoints
            .partition_point(|&(start, _)| start <= offset);
        let (units, byte) = self.checkpoints[end - 1];
        let mut page = Page::read(text.get(byte..)?, offset - units, limit)?;
        page.next = page.next.map(|next| units + next);
        Some(page)
    }
}
