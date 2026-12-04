use serde::Deserialize;
use serde_json::Value;
use std::io::{self, BufRead, Read, Write};
use std::os::windows::io::AsRawHandle;
use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType};

pub(crate) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub(crate) fn piped() -> bool {
    unsafe {
        GetFileType(io::stdin().as_raw_handle()) == FILE_TYPE_PIPE
            && GetFileType(io::stdout().as_raw_handle()) == FILE_TYPE_PIPE
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Message {
    pub id: i32,
    pub method: String,
    pub params: Value,
}
pub(crate) fn read(
    reader: &mut impl BufRead,
    previous: &mut i32,
    limit: usize,
) -> Result<Option<Message>> {
    let mut buf = Vec::new();
    if reader
        .by_ref()
        .take((limit + 2) as u64)
        .read_until(b'\n', &mut buf)?
        == 0
    {
        return Ok(None);
    }
    if buf.pop() != Some(b'\n') || buf.len() > limit {
        return Err("Invalid frame".into());
    }
    let message: Message = serde_json::from_slice(&buf)?;
    if message.id <= *previous || !message.params.is_object() {
        return Err("Invalid message sequence or parameters".into());
    }
    *previous = message.id;
    Ok(Some(message))
}
pub(crate) fn keys(v: &Value, expected: &[&str]) -> Result<()> {
    if !v.as_object().is_some_and(|m| {
        m.len() == expected.len() && expected.iter().all(|k| m.contains_key(*k))
    }) {
        return Err("Unexpected message fields".into());
    }
    Ok(())
}
pub(crate) fn write(value: &Value) -> Result<()> {
    let mut stdout = io::stdout().lock();
    serde_json::to_writer(&mut stdout, value)?;
    stdout.write_all(b"\n")?;
    stdout.flush()?;
    Ok(())
}
