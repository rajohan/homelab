//! Derive both delivery alternatives from the same bounded Markdown document.
//! Only this renderer can introduce HTML or attributes into outbound mail.
use super::Error;
use markdown::mdast::Node;
use std::collections::HashMap;

const MAX_HTML: usize = 192_000;

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn address(raw: &str, image: bool) -> Result<String, Error> {
    let invalid = || {
        Error::bad(
            "Use an absolute web link, an email link or an HTTPS image. Attach local files separately.",
        )
    };
    let url = reqwest::Url::parse(raw).map_err(|_| invalid())?;
    if !url.username().is_empty()
        || url.password().is_some()
        || !(url.scheme() == "https"
            || !image && matches!(url.scheme(), "http" | "mailto"))
    {
        return Err(invalid());
    }
    Ok(url.into())
}

#[derive(Default)]
struct Body<'a> {
    text: String,
    html: String,
    references: HashMap<&'a str, &'a str>,
}

impl<'a> Body<'a> {
    fn collect(&mut self, node: &'a Node, depth: usize) -> Result<(), Error> {
        if depth > 64 {
            return Err(Error::bad(
                "The email has too many nested formatting levels.",
            ));
        }
        if let Node::Definition(d) = node {
            self.references.entry(&d.identifier).or_insert(&d.url);
        }
        if let Some(children) = node.children() {
            for child in children {
                self.collect(child, depth + 1)?;
            }
        }
        Ok(())
    }

    fn reference(&self, id: &str) -> Result<&'a str, Error> {
        self.references
            .get(id)
            .copied()
            .ok_or_else(|| Error::bad("A link is missing its destination."))
    }

    fn children(&mut self, node: &Node) -> Result<(), Error> {
        if let Some(children) = node.children() {
            for child in children {
                self.render(child)?;
            }
        }
        Ok(())
    }

    fn wrap(&mut self, tag: &str, node: &Node) -> Result<(), Error> {
        self.html.push_str(&format!("<{tag}>"));
        self.children(node)?;
        self.html.push_str(&format!("</{tag}>"));
        Ok(())
    }

    fn line(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
    }

    fn literal(&mut self, text: &str) {
        self.html.push_str(&escape(text).replace('\n', "<br>\n"));
        self.text.push_str(text);
    }

    fn link(&mut self, node: &Node, raw: &str) -> Result<(), Error> {
        let href = address(raw, false)?;
        self.html
            .push_str(&format!("<a href=\"{}\">", escape(&href)));
        let start = self.text.len();
        self.children(node)?;
        self.html.push_str("</a>");
        let caption = &self.text[start..];
        if caption != raw && Some(caption) != raw.strip_prefix("mailto:") {
            self.text.push_str(&format!(" ({href})"));
        }
        Ok(())
    }

    fn image(&mut self, alt: &str, raw: &str) -> Result<(), Error> {
        let href = address(raw, true)?;
        self.html.push_str(&format!(
            "<img src=\"{}\" alt=\"{}\">",
            escape(&href),
            escape(alt)
        ));
        self.text.push_str(&format!(
            "[{}] {href}",
            if alt.is_empty() { "Image" } else { alt }
        ));
        Ok(())
    }

    fn render(&mut self, node: &Node) -> Result<(), Error> {
        match node {
            Node::Root(_) => self.children(node)?,
            Node::Text(v) => self.literal(&v.value),
            Node::Html(v) => match v.value.as_str() {
                "<u>" | "</u>" | "<sub>" | "</sub>" | "<sup>" | "</sup>" | "<mark>"
                | "</mark>" => self.html.push_str(&v.value),
                _ => self.literal(&v.value),
            },
            Node::Emphasis(_) => self.wrap("em", node)?,
            Node::Strong(_) => self.wrap("strong", node)?,
            Node::Delete(_) => self.wrap("del", node)?,
            Node::InlineCode(v) => {
                self.html
                    .push_str(&format!("<code>{}</code>", escape(&v.value)));
                self.text.push_str(&v.value);
            }
            Node::Code(v) => {
                self.html
                    .push_str(&format!("<pre><code>{}</code></pre>", escape(&v.value)));
                self.text.push_str(&v.value);
                self.line();
            }
            Node::Link(v) => self.link(node, &v.url)?,
            Node::LinkReference(v) => self.link(node, self.reference(&v.identifier)?)?,
            Node::Image(v) => self.image(&v.alt, &v.url)?,
            Node::ImageReference(v) => {
                self.image(&v.alt, self.reference(&v.identifier)?)?
            }
            Node::Break(_) => self.literal("\n"),
            Node::ThematicBreak(_) => {
                self.html.push_str("<hr>");
                self.text.push_str("---\n");
            }
            Node::Paragraph(_) => {
                self.wrap("p", node)?;
                self.line();
            }
            Node::Heading(h) => {
                self.wrap(&format!("h{}", h.depth), node)?;
                self.line();
            }
            Node::Blockquote(_) => {
                self.text.push_str("> ");
                self.wrap("blockquote", node)?;
                self.line();
            }
            Node::List(list) => {
                let start = list.start.unwrap_or(1);
                if list.ordered {
                    self.html.push_str(&format!("<ol start=\"{start}\">"));
                } else {
                    self.html.push_str("<ul>");
                }
                for (index, item) in list.children.iter().enumerate() {
                    if list.ordered {
                        self.text.push_str(&format!("{}. ", start as usize + index));
                    } else {
                        self.text.push_str("- ");
                    }
                    self.render(item)?;
                }
                self.html
                    .push_str(if list.ordered { "</ol>" } else { "</ul>" });
            }
            Node::ListItem(item) => {
                self.html.push_str("<li>");
                if let Some(done) = item.checked {
                    self.literal(if done { "[x] " } else { "[ ] " });
                }
                for child in &item.children {
                    if !item.spread && matches!(child, Node::Paragraph(_)) {
                        self.children(child)?;
                        self.line();
                    } else {
                        self.render(child)?;
                    }
                }
                self.html.push_str("</li>");
                self.line();
            }
            Node::Table(table) => {
                self.html.push_str("<table>");
                for (row, entry) in table.children.iter().enumerate() {
                    self.html.push_str("<tr>");
                    if let Node::TableRow(cols) = entry {
                        for (i, col) in cols.children.iter().enumerate() {
                            if i > 0 {
                                self.text.push('\t');
                            }
                            self.wrap(if row == 0 { "th" } else { "td" }, col)?;
                        }
                    }
                    self.html.push_str("</tr>");
                    self.line();
                }
                self.html.push_str("</table>");
            }
            Node::Definition(_) => {}
            Node::FootnoteReference(v) => self.literal(&format!("[{}]", v.identifier)),
            Node::FootnoteDefinition(v) => {
                self.literal(&format!("[{}] ", v.identifier));
                self.children(node)?;
            }
            _ => return Err(Error::bad("Unsupported email formatting.")),
        }
        if self.html.len() > MAX_HTML || self.text.len() > MAX_HTML {
            return Err(Error::bad("Shorten the email or simplify its formatting."));
        }
        Ok(())
    }
}

pub(super) fn alternatives(source: &str) -> Result<(String, String), Error> {
    let options = markdown::ParseOptions {
        gfm_strikethrough_single_tilde: false,
        ..markdown::ParseOptions::gfm()
    };
    let tree = markdown::to_mdast(source, &options)
        .map_err(|_| Error::bad("Invalid email formatting."))?;
    let mut out = Body::default();
    out.collect(&tree, 0)?;
    out.render(&tree)?;
    Ok((out.text.trim().to_owned(), out.html))
}
