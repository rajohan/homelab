use super::Receipt;
use crate::Result;
use saphyr_parser::{Event, Parser, ScalarStyle, Span};

type Tokens<'a> = [(Event<'a>, Span)];

/// YAML parsing establishes which scalar owns the image. Splice just its original
/// literal so comments, quoting, newlines and the operator's indentation survive.
pub(super) fn update(source: &str, receipt: &Receipt) -> Result<Option<String>> {
    let tokens =
        Parser::new_from_str(source).collect::<std::result::Result<Vec<_>, _>>()?;
    if tokens
        .iter()
        .filter(|(e, _)| matches!(e, Event::DocumentStart(_)))
        .count()
        != 1
        || tokens.iter().any(|(e, _)| match e {
            Event::Alias(_) => true,
            Event::Scalar(_, _, anchor, _)
            | Event::SequenceStart(anchor, _)
            | Event::MappingStart(anchor, _) => *anchor != 0,
            _ => false,
        })
    {
        return Err("unsupported_public_compose".into());
    }
    let root = tokens
        .iter()
        .position(|(e, _)| matches!(e, Event::DocumentStart(_)))
        .ok_or("missing_compose")?
        + 1;
    let services = field(&tokens, root, "services", false)?;
    let service = field(&tokens, services, &receipt.service, true)?;
    let image = field(&tokens, service, "image", false)?;
    let (Event::Scalar(value, style, _, None), span) = &tokens[image] else {
        return Err("unsupported_public_image".into());
    };
    let current = receipt.pin(value)?;
    if current != receipt.previous && current != receipt.image {
        return Err("public_pin_changed".into());
    }
    let quote = match style {
        ScalarStyle::Plain => "",
        ScalarStyle::SingleQuoted => "'",
        ScalarStyle::DoubleQuoted => "\"",
        _ => return Err("unsupported_public_image".into()),
    };
    let literal = format!("{quote}{value}{quote}");
    let start = source
        .char_indices()
        .nth(span.start.index())
        .ok_or("invalid_image_span")?
        .0;
    if !source[start..].starts_with(&literal)
        || span.end.index() < span.start.index() + literal.chars().count()
    {
        return Err("unsupported_public_image".into());
    }
    if current == receipt.image {
        return Ok(None);
    }
    let mut updated = source.to_owned();
    let value_start = start + quote.len();
    updated.replace_range(value_start..value_start + value.len(), &receipt.image);
    Ok(Some(updated))
}

fn field(tokens: &Tokens<'_>, mapping: usize, name: &str, only: bool) -> Result<usize> {
    if !matches!(tokens.get(mapping), Some((Event::MappingStart(_, None), _))) {
        return Err("expected_compose_mapping".into());
    }
    let mut value = None;
    let mut index = mapping + 1;
    while !matches!(tokens.get(index), Some((Event::MappingEnd, _))) {
        let key = index;
        index = after(tokens, index)?;
        if matches!(&tokens[key].0,Event::Scalar(s,_,_,None) if s==name) {
            if value.replace(index).is_some() {
                return Err("ambiguous_compose_field".into());
            }
        } else if only {
            return Err("unexpected_public_service".into());
        }
        index = after(tokens, index)?;
    }
    value.ok_or_else(|| "missing_compose_field".into())
}

fn after(tokens: &Tokens<'_>, start: usize) -> Result<usize> {
    let mut depth = 0usize;
    for (i, (event, _)) in tokens.iter().enumerate().skip(start) {
        match event {
            Event::MappingStart(..) | Event::SequenceStart(..) => depth += 1,
            Event::MappingEnd | Event::SequenceEnd => {
                depth = depth.checked_sub(1).ok_or("invalid_compose")?
            }
            Event::Scalar(..) => (),
            _ => return Err("invalid_compose".into()),
        }
        if depth == 0 {
            return Ok(i + 1);
        }
    }
    Err("incomplete_compose".into())
}
