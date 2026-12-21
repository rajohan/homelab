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
    let mut budget = Expansion {
        remaining: MAX_UNITS,
        truncated: false,
    };
    match format {
        Format::Odt => {
            out.section("");
            blocks(body, &mut out, &mut budget)?;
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
                blocks(page, &mut out, &mut budget)?;
                if budget.truncated {
                    break;
                }
            }
        }
        _ => unreachable!(),
    }
    out.document.truncated |= budget.truncated;
    Ok(out)
}

// Count expanded characters even when Output later trims a blank paragraph.
// A cell shares the same allowance across its paragraphs and the whole file.
struct Expansion {
    remaining: usize,
    truncated: bool,
}

impl Expansion {
    fn append(&mut self, value: &mut String, text: &str) {
        let (prefix, cut) = TextPage::prefix(text, self.remaining);
        self.remaining -= prefix.encode_utf16().count();
        self.truncated |= cut;
        value.push_str(prefix);
    }

    fn paragraph(&mut self, node: Node<'_, '_>, value: &mut String) -> Result<()> {
        for n in node.descendants().skip(1) {
            if self.truncated {
                break;
            }
            if n.ancestors()
                .any(|a| matches!(tag(a), "annotation" | "tracked-changes" | "notes"))
            {
                continue;
            }
            match tag(n) {
                "s" => {
                    let requested = repeated(n, "c")?;
                    let count = requested.min(self.remaining);
                    self.remaining -= count;
                    self.truncated = requested > count;
                    value.extend(std::iter::repeat_n(' ', count));
                }
                "tab" => self.append(value, "\t"),
                "line-break" => self.append(value, "\n"),
                _ if n.is_text() => self.append(value, n.text().unwrap_or_default()),
                _ => (),
            }
        }
        Ok(())
    }
}

fn repeated(n: Node<'_, '_>, name: &str) -> Result<usize> {
    Ok(attr(n, name)
        .unwrap_or("1")
        .parse::<std::num::NonZeroUsize>()?
        .get())
}

fn blocks(root: Node<'_, '_>, out: &mut Output, budget: &mut Expansion) -> Result<()> {
    for node in root.descendants().filter(Node::is_element) {
        if out.full() || budget.truncated {
            break;
        }
        if !matches!(tag(node), "p" | "h" | "table" | "table-row")
            || node.ancestors().skip(1).any(|a| {
                matches!(
                    tag(a),
                    "p" | "h" | "table-row" | "annotation" | "notes" | "tracked-changes"
                )
            })
        {
            continue;
        }
        if tag(node) == "table" {
            out.separate_table = true;
            continue;
        }
        budget.remaining = budget.remaining.min(out.units);
        if tag(node) != "table-row" {
            let mut text = String::new();
            budget.paragraph(node, &mut text)?;
            out.line(&text, tag(node) == "h");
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
            let mut text = String::new();
            for p in cell.descendants().filter(|n| matches!(tag(*n), "p" | "h")) {
                // A nested paragraph already contributed its text to the outer one.
                if p.ancestors().skip(1).any(|n| matches!(tag(n), "p" | "h")) {
                    continue;
                }
                if !text.is_empty() {
                    budget.append(&mut text, " ");
                }
                budget.paragraph(p, &mut text)?;
                if budget.truncated {
                    break;
                }
            }
            if text.is_empty() && !budget.truncated {
                let saved = [
                    "string-value",
                    "date-value",
                    "time-value",
                    "boolean-value",
                    "value",
                ]
                .iter()
                .find_map(|key| attr(cell, key))
                .unwrap_or_default();
                budget.append(&mut text, saved);
            }
            if text.is_empty() {
                if budget.truncated {
                    break;
                }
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
            if budget.truncated || cells.len() > MAX_COLUMNS || bytes > 3 * MAX_UNITS {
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
