use crate::Result;
use regex::{Captures, Regex};
use std::{collections::BTreeMap, sync::LazyLock};

pub(crate) fn replace_images(
    source: &[u8],
    mut pairs: BTreeMap<&str, (&str, usize, usize)>,
) -> Result<Vec<u8>> {
    static IMAGE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?m)^([ \t]+image:[ \t]*)("[^"\r\n]*"|'[^'\r\n]*'|[^\s#'"]+)([ \t]*(?:#[^\r\n]*)?\r?)$"#).expect("literal compose image")
    });
    let source = std::str::from_utf8(source)?;
    let result = IMAGE.replace_all(source, |matched: &Captures<'_>| {
        let literal = &matched[2];
        let quoted = literal.starts_with(['\'', '"']);
        let content = if quoted {
            &literal[1..literal.len() - 1]
        } else {
            literal
        };
        if let Some((after, _, count)) = pairs.get_mut(content) {
            *count += 1;
            let quote = if quoted { &literal[..1] } else { "" };
            format!("{}{quote}{after}{quote}{}", &matched[1], &matched[3])
        } else {
            matched[0].to_owned()
        }
    });
    if pairs.values().any(|(_, required, count)| required != count) {
        return Err("configuration_ambiguous".into());
    }
    Ok(result.as_bytes().to_vec())
}
