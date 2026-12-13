//! JSON that keeps the order of object keys, written the way Python's `json.dumps` writes
//! it. Files and lines that other programs already read keep their bytes this way.
use serde::de::{self, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use std::fmt::{self, Write};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Node {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    Text(String),
    List(Vec<Node>),
    Map(Vec<(String, Node)>),
}

impl Node {
    pub(crate) fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Node::Map(entries) => {
                entries.iter().find(|(name, _)| name == key).map(|(_, v)| v)
            }
            _ => None,
        }
    }
    pub(crate) fn text(&self) -> Option<&str> {
        match self {
            Node::Text(value) => Some(value),
            _ => None,
        }
    }
    pub(crate) fn entries(&self) -> Option<&[(String, Node)]> {
        match self {
            Node::Map(entries) => Some(entries),
            _ => None,
        }
    }
}

impl<'de> serde::Deserialize<'de> for Node {
    fn deserialize<D: Deserializer<'de>>(source: D) -> Result<Self, D::Error> {
        struct Any;
        impl<'de> Visitor<'de> for Any {
            type Value = Node;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a JSON value")
            }
            fn visit_bool<E>(self, value: bool) -> Result<Node, E> {
                Ok(Node::Bool(value))
            }
            fn visit_i64<E>(self, value: i64) -> Result<Node, E> {
                Ok(Node::Number(value.into()))
            }
            fn visit_u64<E>(self, value: u64) -> Result<Node, E> {
                Ok(Node::Number(value.into()))
            }
            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Node, E> {
                serde_json::Number::from_f64(value)
                    .map(Node::Number)
                    .ok_or_else(|| E::custom("number"))
            }
            fn visit_str<E>(self, value: &str) -> Result<Node, E> {
                Ok(Node::Text(value.to_owned()))
            }
            fn visit_string<E>(self, value: String) -> Result<Node, E> {
                Ok(Node::Text(value))
            }
            fn visit_unit<E>(self) -> Result<Node, E> {
                Ok(Node::Null)
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut items: A,
            ) -> Result<Node, A::Error> {
                let mut list = Vec::new();
                while let Some(item) = items.next_element()? {
                    list.push(item);
                }
                Ok(Node::List(list))
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut items: A,
            ) -> Result<Node, A::Error> {
                // A repeated key keeps its first place and its last value, as in Python.
                let mut map: Vec<(String, Node)> = Vec::new();
                while let Some((key, value)) = items.next_entry::<String, Node>()? {
                    match map.iter_mut().find(|(name, _)| *name == key) {
                        Some(entry) => entry.1 = value,
                        None => map.push((key, value)),
                    }
                }
                Ok(Node::Map(map))
            }
        }
        source.deserialize_any(Any)
    }
}

/// A string as `json.dumps` writes it: every character outside printable ASCII escaped.
pub(crate) fn quoted(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    write!(out, "\\u{unit:04x}").expect("writing to a String");
                }
            }
        }
    }
    out.push('"');
    out
}

/// `json.dumps(value, indent=2)`. A number with a fraction or exponent has no single
/// spelling shared with Python, so it is refused instead of guessed.
pub(crate) fn indented(node: &Node) -> Option<String> {
    let mut out = String::new();
    write(node, 0, &mut out)?;
    Some(out)
}

fn write(node: &Node, depth: usize, out: &mut String) -> Option<()> {
    let pad = |out: &mut String, depth: usize| out.push_str(&"  ".repeat(depth));
    match node {
        Node::Null => out.push_str("null"),
        Node::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        Node::Number(value) if value.is_f64() => return None,
        Node::Number(value) => out.push_str(&value.to_string()),
        Node::Text(value) => out.push_str(&quoted(value)),
        Node::List(items) if items.is_empty() => out.push_str("[]"),
        Node::Map(items) if items.is_empty() => out.push_str("{}"),
        Node::List(items) => {
            out.push_str("[\n");
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push_str(",\n");
                }
                pad(out, depth + 1);
                write(item, depth + 1, out)?;
            }
            out.push('\n');
            pad(out, depth);
            out.push(']');
        }
        Node::Map(items) => {
            out.push_str("{\n");
            for (index, (key, item)) in items.iter().enumerate() {
                if index > 0 {
                    out.push_str(",\n");
                }
                pad(out, depth + 1);
                out.push_str(&quoted(key));
                out.push_str(": ");
                write(item, depth + 1, out)?;
            }
            out.push('\n');
            pad(out, depth);
            out.push('}');
        }
    }
    Some(())
}

/// Append sorted JSON with the separators used in DDNS and Sentinel state files.
pub(crate) fn sorted_json(value: &Value, out: &mut String) {
    match value {
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                sorted_json(item, out);
            }
            out.push(']');
        }
        Value::Object(fields) => {
            let mut fields = fields.iter().collect::<Vec<_>>();
            fields.sort_unstable_by_key(|field| field.0);
            out.push('{');
            for (index, (key, item)) in fields.into_iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                out.push_str(&Value::from(key.as_str()).to_string());
                out.push_str(": ");
                sorted_json(item, out);
            }
            out.push('}');
        }
        other => out.push_str(&other.to_string()),
    }
}
