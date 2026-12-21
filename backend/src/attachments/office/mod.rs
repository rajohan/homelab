//! Read document parts in memory in the confined helper. Never extract a path,
//! fetch a relationship, interpret a formula or run an embedded object.
mod odf;
mod ooxml;

use super::preview;
use crate::mira::TextPage;
use roxmltree::{Document as Xml, Node, ParsingOptions};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Read};
use zip::ZipArchive;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MAX_COLUMNS: usize = 256;
const MAX_SECTIONS: usize = 256;
const MAX_UNITS: usize = 256_000;

pub(crate) fn candidate(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
}

pub(crate) async fn read(bytes: &[u8]) -> std::result::Result<Document, crate::Error> {
    preview::parse("office-text", bytes).await
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Format {
    Docx,
    Xlsx,
    Pptx,
    Odt,
    Ods,
    Odp,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
enum Block {
    Heading(String),
    Paragraph(String),
    Table(Vec<Vec<String>>),
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Section {
    title: String,
    blocks: Vec<Block>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Document {
    format: Format,
    sections: Vec<Section>,
    truncated: bool,
}

impl Format {
    fn media(self) -> &'static str {
        match self {
            Format::Docx => {
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
            }
            Format::Xlsx => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
            }
            Format::Pptx => {
                "application/vnd.openxmlformats-officedocument.presentationml.presentation"
            }
            Format::Odt => "application/vnd.oasis.opendocument.text",
            Format::Ods => "application/vnd.oasis.opendocument.spreadsheet",
            Format::Odp => "application/vnd.oasis.opendocument.presentation",
        }
    }
}

impl Document {
    pub(crate) fn media(&self) -> &'static str {
        self.format.media()
    }
    /// The model gets readable text and tab-separated rows, never markup or archive bytes.
    pub(crate) fn into_text(self) -> preview::Text {
        let mut text = String::new();
        for section in self.sections {
            if !section.title.is_empty() {
                text.push_str(&format!("[{}]\n", section.title));
            }
            let mut previous_table = false;
            for block in section.blocks {
                match block {
                    Block::Heading(line) | Block::Paragraph(line) => {
                        previous_table = false;
                        text.push_str(&line);
                        text.push('\n');
                    }
                    Block::Table(rows) => {
                        if previous_table {
                            text.push('\n');
                        }
                        previous_table = true;
                        for row in rows {
                            text.push_str(&row.join("\t"));
                            text.push('\n');
                        }
                    }
                }
            }
        }
        preview::Text {
            text,
            truncated: self.truncated,
        }
    }
}

/// Bound both the text and the number of cells, including repeated empty cells.
/// Count the separators that will be added by the plain text representation.
struct Output {
    document: Document,
    units: usize,
    items: usize,
    separate_table: bool,
}
impl Output {
    fn new(format: Format) -> Self {
        Self {
            document: Document {
                format,
                sections: Vec::new(),
                truncated: false,
            },
            units: MAX_UNITS,
            items: 16_384,
            separate_table: false,
        }
    }
    fn full(&self) -> bool {
        self.document.truncated
    }
    fn take(&mut self, value: &str, extra: usize) -> Option<String> {
        if self.items == 0 || self.units < extra {
            self.document.truncated = true;
            return None;
        }
        let (s, cut) = TextPage::prefix(value, self.units - extra);
        self.document.truncated |= cut;
        self.items -= 1;
        self.units -= s.encode_utf16().count() + extra;
        Some(s.to_owned())
    }
    fn section(&mut self, title: &str) -> bool {
        if self.document.sections.len() >= MAX_SECTIONS || self.full() {
            self.document.truncated = true;
            return false;
        }
        let Some(title) = self.take(title, if title.is_empty() { 0 } else { 3 }) else {
            return false;
        };
        self.document.sections.push(Section {
            title,
            blocks: Vec::new(),
        });
        true
    }
    fn blocks(&mut self) -> &mut Vec<Block> {
        &mut self
            .document
            .sections
            .last_mut()
            .expect("started a document section")
            .blocks
    }
    fn line(&mut self, value: &str, heading: bool) {
        if value.trim().is_empty() || self.full() {
            return;
        }
        let Some(line) = self.take(value.trim(), 1) else {
            return;
        };
        self.blocks().push(if heading {
            Block::Heading(line)
        } else {
            Block::Paragraph(line)
        });
    }
    fn row(&mut self, cells: &[String]) {
        if self.full() || cells.is_empty() {
            return;
        }
        let separate = std::mem::take(&mut self.separate_table);
        if separate && matches!(self.blocks().last(), Some(Block::Table(_))) {
            // Budget the blank line between neighbouring tables in the text view.
            self.units = self.units.saturating_sub(1);
        }
        let mut row = Vec::new();
        for cell in cells.iter().take(MAX_COLUMNS) {
            let Some(text) = self.take(cell, 1) else {
                break;
            };
            row.push(text.replace(['\r', '\n', '\t'], " "));
            if self.full() {
                break;
            }
        }
        self.document.truncated |= cells.len() > MAX_COLUMNS;
        if row.is_empty() {
            return;
        }
        if !separate && let Some(Block::Table(rows)) = self.blocks().last_mut() {
            rows.push(row)
        } else {
            self.blocks().push(Block::Table(vec![row]));
        }
    }
}

// Cap the actual inflated XML bytes across all reads, even when ZIP metadata
// understates the size. Irrelevant parts such as videos and fonts are never read.
struct Package<'a> {
    zip: ZipArchive<Cursor<&'a [u8]>>,
    remaining: u64,
}
impl Package<'_> {
    fn has(&self, name: &str) -> bool {
        self.zip.index_for_name(name).is_some()
    }
    fn part(&mut self, name: &str) -> Result<String> {
        let file = self.zip.by_name(name)?;
        let size = file.size();
        if size > self.remaining || file.encrypted() || !file.is_file() {
            return Err("Invalid document part".into());
        }
        let mut content = String::new();
        file.take(size + 1).read_to_string(&mut content)?;
        if content.len() as u64 != size {
            return Err("Invalid part size".into());
        }
        self.remaining -= size;
        Ok(content)
    }
}

fn xml(source: &str) -> Result<Xml<'_>> {
    Ok(Xml::parse_with_options(
        source,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 500_000,
            ..Default::default()
        },
    )?)
}
fn tag<'a>(node: Node<'a, '_>) -> &'a str {
    node.tag_name().name()
}
fn attr<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == name)
        .map(|a| a.value())
}
fn child<'a, 'b>(node: Node<'a, 'b>, name: &str) -> Option<Node<'a, 'b>> {
    node.children().find(|x| tag(*x) == name)
}

pub(super) fn extract(bytes: &[u8]) -> Result<Document> {
    let mut zip = ZipArchive::new(Cursor::new(bytes))?;
    if zip.len() > 4096 || zip.has_overlapping_entries()? {
        return Err("Invalid document package".into());
    }
    let mut package = Package {
        zip,
        remaining: 32 * 1024 * 1024,
    };
    let out = if package.has("mimetype") {
        odf::read(&mut package)?
    } else {
        ooxml::read(&mut package)?
    };
    if out.document.sections.is_empty() {
        return Err("No readable sections".into());
    }
    Ok(out.document)
}
