//! OpenDocument text, spreadsheets and presentations store their visible
//! paragraphs and tables in content.xml. Never read scripts or linked objects.
use super::*;

pub(super) fn read(package: &mut Package<'_>) -> Result<Output> {
    let (format, kind) = match package.part("mimetype")?.trim() {
        "application/vnd.oasis.opendocument.text" => (Format::Odt, "text"),
        "application/vnd.oasis.opendocument.spreadsheet" => (Format::Ods, "spreadsheet"),
        "application/vnd.oasis.opendocument.presentation" => {
            (Format::Odp, "presentation")
        }
        _ => return Err("Unsupported OpenDocument format".into()),
    };
    let content = package.part("content.xml")?;
    let content = xml(&content)?;
    if !content.root_element().has_tag_name((
        "urn:oasis:names:tc:opendocument:xmlns:office:1.0",
        "document-content",
    )) {
        return Err("Invalid OpenDocument content".into());
    }
    let body = child(content.root_element(), "body")
        .and_then(|body| child(body, kind))
        .ok_or("Invalid document body")?;
    let mut out = Output::new(format);
    match format {
        Format::Odt => {
            out.section("");
            blocks(body, &mut out)?;
        }
        Format::Ods | Format::Odp => {
            let (element, label) = if kind == "spreadsheet" {
                ("table", "Sheet")
            } else {
                ("page", "Slide")
            };
            for (i, page) in body.children().filter(|n| tag(*n) == element).enumerate() {
                let fallback = format!("{label} {}", i + 1);
                if !out.section(
                    attr(page, "name")
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&fallback),
                ) {
                    break;
                }
                blocks(page, &mut out)?;
            }
        }
        _ => unreachable!(),
    }
    Ok(out)
}

fn paragraph(node: Node<'_, '_>) -> String {
    let mut value = String::new();
    for n in node.descendants().skip(1) {
        if n.ancestors()
            .any(|a| matches!(tag(a), "annotation" | "tracked-changes" | "notes"))
        {
            continue;
        }
        match tag(n) {
            "s" => value.extend(std::iter::repeat_n(
                ' ',
                attr(n, "c")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(1)
                    .min(256),
            )),
            "tab" => value.push('\t'),
            "line-break" => value.push('\n'),
            _ if n.is_text() => value.push_str(n.text().unwrap_or_default()),
            _ => (),
        }
    }
    value
}

fn repeated(n: Node<'_, '_>, name: &str) -> Result<usize> {
    Ok(attr(n, name)
        .unwrap_or("1")
        .parse::<std::num::NonZeroUsize>()?
        .get())
}

fn blocks(root: Node<'_, '_>, out: &mut Output) -> Result<()> {
    for node in root.descendants().filter(Node::is_element) {
        if out.full() {
            break;
        }
        if !matches!(tag(node), "p" | "h" | "table" | "table-row")
            || node.ancestors().skip(1).any(|a| {
                matches!(
                    tag(a),
                    "table-row" | "annotation" | "notes" | "tracked-changes"
                )
            })
        {
            continue;
        }
        if tag(node) == "table" {
            out.separate_table = true;
            continue;
        }
        if tag(node) != "table-row" {
            out.line(&paragraph(node), tag(node) == "h");
            continue;
        }
        // Exporters pad a sparse sheet with repeated empty cells and rows.
        // Delay expanding blanks until a later non-empty cell needs them.
        let mut cells = Vec::new();
        let mut blanks = 0usize;
        let mut bytes = 0;
        for cell in node
            .children()
            .filter(|n| matches!(tag(*n), "table-cell" | "covered-table-cell"))
        {
            let count = repeated(cell, "number-columns-repeated")?;
            let mut text = cell
                .descendants()
                .filter(|n| matches!(tag(*n), "p" | "h"))
                .map(paragraph)
                .collect::<Vec<_>>()
                .join(" ");
            if text.is_empty() {
                text = [
                    "string-value",
                    "date-value",
                    "time-value",
                    "boolean-value",
                    "value",
                ]
                .iter()
                .find_map(|key| attr(cell, key))
                .unwrap_or_default()
                .to_owned();
            }
            if text.is_empty() {
                blanks = blanks.saturating_add(count);
                continue;
            }
            let skip = cells.len().saturating_add(blanks).min(MAX_COLUMNS + 1);
            cells.resize(skip, String::new());
            blanks = 0;
            for _ in 0..count {
                if cells.len() > MAX_COLUMNS || bytes > 3 * MAX_UNITS {
                    break;
                }
                bytes += text.len();
                cells.push(text.clone());
            }
            if cells.len() > MAX_COLUMNS || bytes > 3 * MAX_UNITS {
                break;
            }
        }
        if !cells.is_empty() {
            for _ in 0..repeated(node, "number-rows-repeated")? {
                out.row(&cells);
                if out.full() {
                    break;
                }
            }
        }
    }
    Ok(())
}
