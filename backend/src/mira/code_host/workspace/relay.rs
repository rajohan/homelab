//! The offline guest can answer pending RPCs and emit notifications. Controller configuration is local.
use axum::extract::ws::{Message, WebSocket};
use homelab_workspace::engine::{Duplex, guest::stdout_to};
use serde_json::{Value, json};
use std::{collections::HashSet, io};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncWriteExt, BufReader},
    sync::watch,
};

pub(super) const MAX: usize = 8 << 20;
const WINDOW: usize = 256;

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid workspace RPC.")
}
#[derive(Eq, Hash, PartialEq)]
enum Id {
    Number(serde_json::Number),
    Text(String),
}
fn id(value: &Value) -> io::Result<Option<Id>> {
    match value.as_object().ok_or_else(invalid)?.get("id") {
        None => Ok(None),
        Some(Value::Number(n)) => Ok(Some(Id::Number(n.clone()))),
        Some(Value::String(s)) => Ok(Some(Id::Text(s.clone()))),
        _ => Err(invalid()),
    }
}

// Keep an incomplete line across select! cancellations and across Docker frame boundaries.
async fn line<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    pending: &mut Vec<u8>,
) -> io::Result<String> {
    loop {
        let bytes = reader.fill_buf().await?;
        if bytes.is_empty() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let newline = bytes.iter().position(|b| *b == b'\n');
        let count = newline.unwrap_or(bytes.len());
        if pending.len() + count > MAX {
            return Err(invalid());
        }
        pending.extend_from_slice(&bytes[..count]);
        reader.consume(count + usize::from(newline.is_some()));
        if newline.is_some() {
            return String::from_utf8(std::mem::take(pending)).map_err(|_| invalid());
        }
    }
}
pub(super) async fn serve(
    mut socket: WebSocket,
    stream: Duplex,
    mut stop: watch::Receiver<bool>,
) {
    let (mut src, mut dst) = tokio::io::split(stream);
    let (pipe, mut sink) = tokio::io::duplex(65536);
    let mut reader = BufReader::new(pipe);
    let bridge = async {
        let mut pending = HashSet::new();
        let mut partial = Vec::new();
        loop {
            tokio::select! {
                outgoing=line(&mut reader,&mut partial)=>{
                    let text=outgoing?;
                    let value:Value=serde_json::from_str(&text)?;
                    if let Some(id)=id(&value)? {
                        if value.get("method").is_some() || !pending.remove(&id) {return Err(invalid())}
                    } else if !value["method"].is_string() {return Err(invalid())}
                    socket.send(Message::Text(text.into())).await.map_err(|_|invalid())?;
                }
                incoming=socket.recv()=>{
                    let Some(Ok(message))=incoming else {return Ok(())};
                    let text=match message {
                        Message::Close(_)=>return Ok(()),
                        Message::Ping(_) | Message::Pong(_)=>continue,
                        Message::Text(text) if !text.contains(['\n','\r'])=>text,
                        _=>return Err(invalid()),
                    };
                    let value:Value=serde_json::from_str(&text)?;
                    let method=value["method"].as_str().ok_or_else(invalid)?;
                    let key=id(&value)?;
                    if let Some(key)=&key && (pending.len()>=WINDOW || pending.contains(key)) {return Err(invalid())}
                    if method=="environmentConfig/read" {
                        if key.is_none(){return Err(invalid())}
                        let empty=json!({"layers":[],"cloudInsertionIndex":0});
                        let result=json!({"id":value["id"],"result":{"userHomeDir":"file:///tmp","codexHomeDir":"file:///tmp/.codex","hostname":"main-workspace","config":empty,"requirements":empty}});
                        socket.send(Message::Text(result.to_string().into())).await.map_err(|_|invalid())?;
                    } else {
                        if let Some(key)=key {pending.insert(key);}
                        dst.write_all(text.as_bytes()).await?;
                        dst.write_all(b"\n").await?;
                        dst.flush().await?;
                    }
                }
            }
        }
    };
    // EOF closes the pipe after its last buffered line; cancellation also interrupts a slow peer.
    let frames = async {
        let _ = stdout_to(&mut src, &mut sink, u64::MAX).await;
        drop(sink);
    };
    tokio::select! {
        _=stop.wait_for(|v|*v)=>(),
        _=async {tokio::pin!(bridge); tokio::select! { _=&mut bridge=>(), _=frames=>{let _=bridge.await;} }}=>(),
    }
}
