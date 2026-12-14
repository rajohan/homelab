//! Docker multiplexes stdout on a byte stream. A frame can span several reads.
use super::invalid;
use std::io;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Return the next stdout payload length. EOF is valid only between frames.
pub async fn frame_len(
    source: &mut (impl AsyncRead + Unpin),
) -> io::Result<Option<usize>> {
    let mut header = [0; 8];
    if source.read(&mut header[..1]).await? == 0 {
        return Ok(None);
    }
    source.read_exact(&mut header[1..]).await?;
    if header[..4] != [1, 0, 0, 0] {
        return Err(invalid());
    }
    Ok(Some(
        u32::from_be_bytes(header[4..].try_into().expect("frame length")) as usize,
    ))
}

pub enum Limit {
    /// Live display streams can continue until the viewer disconnects.
    Frame(usize),
    /// A completed tool reply or archive must fit its full byte budget.
    Total(usize),
}

/// Forward payloads with backpressure and check each header before copying its data.
pub async fn copy(
    source: &mut (impl AsyncRead + Unpin),
    target: &mut (impl AsyncWrite + Unpin),
    mut limit: Limit,
) -> io::Result<()> {
    let mut bytes = [0; 16384];
    while let Some(mut remaining) = frame_len(source).await? {
        match &mut limit {
            Limit::Frame(max) if remaining > *max => return Err(invalid()),
            Limit::Frame(_) => (),
            Limit::Total(left) => {
                *left = left.checked_sub(remaining).ok_or_else(invalid)?
            }
        }
        while remaining > 0 {
            let size = remaining.min(bytes.len());
            source.read_exact(&mut bytes[..size]).await?;
            target.write_all(&bytes[..size]).await?;
            remaining -= size;
        }
    }
    target.flush().await
}
