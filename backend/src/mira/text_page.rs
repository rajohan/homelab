/// Product text offsets are UTF-16 code units. A page boundary never splits a character.
pub(crate) struct Page<'a> {
    pub text: &'a str,
    pub next: Option<usize>,
}
impl<'a> Page<'a> {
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
