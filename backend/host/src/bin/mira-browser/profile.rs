//! Private profile snapshots use the existing base64-gzipped JSON array stored in PostgreSQL.
mod files;
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::{Compression, read::MultiGzDecoder, write::GzEncoder};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{self, SeqAccess, Visitor},
};
use std::{
    collections::HashSet,
    fmt,
    io::{self, Read, Write},
    path::Path,
};

const DIRECTORY: &str = "/var/lib/mira-browser-profile";
const ENCODED: usize = 25 << 20;
const RAW: usize = 96 << 20;
const CONTENT: usize = 64 << 20;
const ENTRIES: usize = 5000;
const RUNTIME: [&str; 4] = [
    "SingletonLock",
    "SingletonCookie",
    "SingletonSocket",
    "DevToolsActivePort",
];

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid saved browser profile.")
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    name: String,
    data: String,
}

fn relative(name: &str) -> bool {
    !name.is_empty()
        && name.encode_utf16().count() <= 512
        && !name.chars().any(|c| c == '\\' || c.is_control())
        && name.split('/').count() <= 32
        && !name.split('/').any(|s| matches!(s, "" | "." | ".."))
        && !RUNTIME.contains(&name.split('/').next().unwrap_or(""))
}
fn limited(mut input: impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    (&mut input)
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(invalid());
    }
    Ok(bytes)
}
struct Records(Vec<Record>);
impl<'de> Deserialize<'de> for Records {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Bounded;
        impl<'de> Visitor<'de> for Bounded {
            type Value = Records;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a bounded array of private browser files")
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Records, A::Error> {
                let mut rows = Vec::new();
                while let Some(record) = seq.next_element::<Record>()? {
                    if rows.len() >= ENTRIES {
                        return Err(de::Error::custom("profile capacity exceeded"));
                    }
                    rows.push(record);
                }
                Ok(Records(rows))
            }
        }
        deserializer.deserialize_seq(Bounded)
    }
}
impl Records {
    fn decode(input: &[u8]) -> io::Result<Self> {
        if input.len() > ENCODED {
            return Err(invalid());
        }
        let gzip = STANDARD.decode(input).map_err(|_| invalid())?;
        let raw = limited(MultiGzDecoder::new(&gzip[..]), RAW)?;
        let rows: Self = serde_json::from_slice(&raw).map_err(|_| invalid())?;
        drop(raw);
        let mut total = 0;
        let mut names = HashSet::new();
        for row in &rows.0 {
            if !relative(&row.name) || !names.insert(row.name.as_str()) {
                return Err(invalid());
            }
            let remaining = CONTENT - total;
            if row.data.len() > remaining.div_ceil(3) * 4 {
                return Err(invalid());
            }
            let data = STANDARD.decode(&row.data).map_err(|_| invalid())?;
            if data.len() > remaining {
                return Err(invalid());
            }
            total += data.len();
        }
        if names.iter().any(|name| {
            name.match_indices('/')
                .any(|(i, _)| names.contains(&name[..i]))
        }) {
            return Err(invalid());
        }
        Ok(rows)
    }
    fn encode(&self) -> io::Result<String> {
        let serialized = serde_json::to_vec(&self.0).map_err(|_| invalid())?;
        if serialized.len() > RAW {
            return Err(invalid());
        }
        let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
        gzip.write_all(&serialized)?;
        let bytes = gzip.finish()?;
        if bytes.len().div_ceil(3) * 4 > ENCODED {
            return Err(invalid());
        }
        Ok(STANDARD.encode(bytes))
    }
}
pub(super) fn prepare() -> io::Result<()> {
    files::prepare(Path::new(DIRECTORY))
}

pub(super) fn capture() -> io::Result<String> {
    files::capture(Path::new(DIRECTORY))?.encode()
}

pub(super) fn restore(data: &[u8]) -> io::Result<()> {
    if !data.is_empty() {
        files::restore(Path::new(DIRECTORY), Records::decode(data)?)?;
    }
    Ok(())
}

pub(super) fn run(op: &str) -> io::Result<()> {
    match op {
        "prepare" => prepare(),
        "capture" => io::stdout().lock().write_all(capture()?.as_bytes()),
        "validate" => Records::decode(&limited(io::stdin().lock(), ENCODED)?).map(|_| ()),
        "restore" => restore(&limited(io::stdin().lock(), ENCODED)?),
        _ => Err(invalid()),
    }
}
