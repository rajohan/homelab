//! Read the declared parts in workbook or presentation order. A numeric slide
//! filename can have no relation to the order the author chose.
use super::*;
use std::collections::HashMap;

fn check_root(node: Node<'_, '_>, name: &str, format: Format) -> Result<()> {
    let family = match format {
        Format::Docx => "wordprocessingml",
        Format::Pptx => "presentationml",
        Format::Xlsx => "spreadsheetml",
        _ => unreachable!(),
    };
    let standard = format!("http://schemas.openxmlformats.org/{family}/2006/main");
    let strict = format!("http://purl.oclc.org/ooxml/{family}/main");
    let ns = node.tag_name().namespace().unwrap_or_default();
    if tag(node) != name || (ns != standard && ns != strict) {
        return Err("Invalid Office part".into());
    }
    Ok(())
}

pub(super) fn read(package: &mut Package<'_>) -> Result<Output> {
    let types = package.part("[Content_Types].xml")?;
    let types = xml(&types)?;
    let declarations = types.root_element();
    if !declarations.has_tag_name((
        "http://schemas.openxmlformats.org/package/2006/content-types",
        "Types",
    )) {
        return Err("Invalid Office content types".into());
    }
    let mut formats = declarations
        .children()
        .filter(|n| tag(*n) == "Override")
        .filter_map(|n| {
            let format = match n.attribute("PartName")? {
                "/word/document.xml" => Format::Docx,
                "/xl/workbook.xml" => Format::Xlsx,
                "/ppt/presentation.xml" => Format::Pptx,
                _ => return None,
            };
            let part = n.attribute("ContentType")?.strip_suffix(".main+xml")?;
            (part == format.media()).then_some(format)
        });
    let format = formats.next().ok_or("Missing Office document")?;
    if formats.next().is_some() {
        return Err("Ambiguous document".into());
    }
    let mut out = Output::new(format);
    match format {
        Format::Docx => {
            let source = package.part("word/document.xml")?;
            let document = xml(&source)?;
            check_root(document.root_element(), "document", format)?;
            let body =
                child(document.root_element(), "body").ok_or("Missing document body")?;
            out.section("");
            prose(body, &mut out);
        }
        Format::Pptx => parts(package, &mut out, false)?,
        Format::Xlsx => parts(package, &mut out, true)?,
        _ => unreachable!(),
    }
    Ok(out)
}

fn parts(package: &mut Package<'_>, out: &mut Output, sheets: bool) -> Result<()> {
    let (dir, root, index, item, folder, part) = if sheets {
        (
            "xl",
            "workbook",
            "sheets",
            "sheet",
            "worksheets",
            "worksheet",
        )
    } else {
        (
            "ppt",
            "presentation",
            "sldIdLst",
            "sldId",
            "slides",
            "slide",
        )
    };
    let main = package.part(&format!("{dir}/{root}.xml"))?;
    let main = xml(&main)?;
    check_root(main.root_element(), root, out.document.format)?;
    let order = child(main.root_element(), index).ok_or("Missing document index")?;
    let links = package.part(&format!("{dir}/_rels/{root}.xml.rels"))?;
    let links = xml(&links)?;
    let mut targets = HashMap::new();
    for link in links
        .root_element()
        .children()
        .filter(|l| tag(*l) == "Relationship")
    {
        if link
            .attribute("TargetMode")
            .is_some_and(|m| m != "Internal")
            || link.attribute("Type").and_then(|v| v.rsplit('/').next()) != Some(part)
        {
            continue;
        }
        let id = link.attribute("Id").ok_or("Missing relationship id")?;
        let target = link.attribute("Target").ok_or("Missing part reference")?;
        let path = target
            .strip_prefix('/')
            .map_or_else(|| format!("{dir}/{target}"), str::to_owned);
        if !path.starts_with(&format!("{dir}/{folder}/"))
            || !path.ends_with(".xml")
            || path.contains(['\\', ':', '?', '#'])
            || path.split('/').any(|p| matches!(p, "" | "." | ".."))
            || targets.insert(id, path).is_some()
        {
            return Err("Invalid document relationship".into());
        }
    }
    let strings = if sheets && package.has("xl/sharedStrings.xml") {
        let source = package.part("xl/sharedStrings.xml")?;
        xml(&source)?
            .root_element()
            .children()
            .filter(|s| tag(*s) == "si")
            .map(runs)
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    for (i, entry) in order.children().filter(|e| tag(*e) == item).enumerate() {
        if matches!(entry.attribute("state"), Some("hidden" | "veryHidden")) {
            continue;
        }
        let id = entry
            .attributes()
            .find(|a| a.namespace().is_some() && a.name() == "id")
            .ok_or("Missing part relationship")?
            .value();
        let path = targets.get(id).ok_or("Unavailable document part")?;
        let title = if sheets {
            entry
                .attribute("name")
                .ok_or("Missing sheet name")?
                .to_owned()
        } else {
            format!("Slide {}", i + 1)
        };
        if !out.section(&title) {
            break;
        }
        let source = package.part(path)?;
        let page = xml(&source)?;
        check_root(
            page.root_element(),
            if sheets { "worksheet" } else { "sld" },
            out.document.format,
        )?;
        if sheets {
            let rows = child(page.root_element(), "sheetData")
                .ok_or("Missing worksheet data")?;
            sheet(rows, &strings, out)?;
        } else {
            let body =
                child(page.root_element(), "cSld").ok_or("Missing slide contents")?;
            prose(body, out);
        }
    }
    Ok(())
}

fn runs(node: Node<'_, '_>) -> String {
    let mut line = String::new();
    for part in node.descendants().skip(1).filter(Node::is_element) {
        match tag(part) {
            "t" if !part
                .ancestors()
                .any(|p| matches!(tag(p), "del" | "rPh" | "moveFrom")) =>
            {
                line.push_str(part.text().unwrap_or_default())
            }
            "tab" => line.push('\t'),
            "br" | "cr" => line.push('\n'),
            _ => (),
        }
    }
    line
}

fn grid_size(node: Node<'_, '_>, properties: &str, field: &str) -> Option<usize> {
    let element = child(child(node, properties)?, field)?;
    attr(element, "val")?
        .parse::<usize>()
        .ok()
        .map(|size| size.min(MAX_COLUMNS + 1))
}

fn prose(body: Node<'_, '_>, out: &mut Output) {
    for node in body.descendants().filter(Node::is_element) {
        if out.full() {
            break;
        }
        match tag(node) {
            "p" if !node
                .ancestors()
                .skip(1)
                .any(|n| matches!(tag(n), "tr" | "p" | "del" | "moveFrom")) =>
            {
                let heading = node.descendants().any(|n| {
                    tag(n) == "pStyle"
                        && attr(n, "val")
                            .is_some_and(|s| s.starts_with("Heading") || s == "Title")
                });
                let title = node
                    .ancestors()
                    .find(|n| tag(*n) == "sp")
                    .and_then(|n| child(n, "nvSpPr"))
                    .and_then(|n| child(n, "nvPr"))
                    .and_then(|n| child(n, "ph"))
                    .and_then(|n| n.attribute("type"));
                out.line(
                    &runs(node),
                    heading || matches!(title, Some("title" | "ctrTitle")),
                );
            }
            "tbl" if !node.ancestors().skip(1).any(|n| tag(n) == "tr") => {
                out.separate_table = true
            }
            "tr" if !node.ancestors().skip(1).any(|n| tag(n) == "tr") => {
                // Word omits leading grid positions and merged continuation cells.
                // DrawingML already includes a physical cell for each position.
                let mut cells = vec![
                    String::new();
                    grid_size(node, "trPr", "gridBefore").unwrap_or(0)
                ];
                for tc in node.children().filter(|n| tag(*n) == "tc") {
                    if cells.len() > MAX_COLUMNS {
                        break;
                    }
                    let span = grid_size(tc, "tcPr", "gridSpan").unwrap_or(1).max(1);
                    let end = (cells.len() + span).min(MAX_COLUMNS + 1);
                    let value = tc
                        .descendants()
                        // Runs already include text inside nested paragraphs.
                        .filter(|n| {
                            tag(*n) == "p"
                                && !n.ancestors().skip(1).any(|parent| tag(parent) == "p")
                        })
                        .map(runs)
                        .collect::<Vec<_>>()
                        .join(" ");
                    cells.push(value);
                    cells.resize(end, String::new());
                }
                out.row(&cells);
            }
            _ => (),
        }
    }
}

/// Cell references are sparse. Keep empty columns so the data stays under its header.
fn sheet(rows: Node<'_, '_>, strings: &[String], out: &mut Output) -> Result<()> {
    for row in rows.children().filter(|n| tag(*n) == "row") {
        if out.full() {
            break;
        }
        let mut cells = Vec::new();
        let mut bytes = 0;
        let mut next = 0;
        for cell in row.children().filter(|n| tag(*n) == "c") {
            let col = if let Some(reference) = cell.attribute("r") {
                let one = reference.bytes().take_while(u8::is_ascii_uppercase).fold(
                    0usize,
                    |n, c| {
                        n.saturating_mul(26)
                            .saturating_add(usize::from(c - b'A') + 1)
                    },
                );
                one.checked_sub(1).ok_or("Missing column")?
            } else {
                next
            };
            if col < next {
                return Err("Out-of-order cell".into());
            }
            next = col.saturating_add(1);
            if !cell.children().any(|n| matches!(tag(n), "v" | "f" | "is")) {
                continue;
            }
            if col >= MAX_COLUMNS {
                cells.resize(MAX_COLUMNS + 1, String::new());
                break;
            }
            cells.resize(col, String::new());
            let cached = child(cell, "v").and_then(|v| v.text());
            let value = match (cell.attribute("t"), cached) {
                (Some("inlineStr"), _) => runs(cell),
                (Some("s"), Some(idx)) => strings
                    .get(idx.parse::<usize>()?)
                    .ok_or("Unknown cell string")?
                    .clone(),
                (Some("b"), Some("1")) => "TRUE".into(),
                (Some("b"), Some("0")) => "FALSE".into(),
                (_, Some(value)) => value.to_owned(),
                (_, None) if child(cell, "f").is_some() => "[No saved result]".into(),
                _ => String::new(),
            };
            bytes += value.len();
            cells.push(value);
            if bytes > 3 * MAX_UNITS {
                break;
            }
        }
        out.row(&cells);
    }
    Ok(())
}
