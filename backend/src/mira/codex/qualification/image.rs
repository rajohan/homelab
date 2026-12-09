use crate::Error;
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::{Compression, Crc, write::ZlibEncoder};
use serde_json::{Value, json};
use std::io::Write;

// Five pixels per row. These are the same six-digit challenges used by the desktop pilot.
const DIGITS: [[u8; 7]; 10] = [
    [31, 17, 19, 21, 25, 17, 31],
    [4, 12, 4, 4, 4, 4, 14],
    [31, 1, 1, 31, 16, 16, 31],
    [31, 1, 1, 31, 1, 1, 31],
    [17, 17, 17, 31, 1, 1, 1],
    [31, 16, 16, 31, 1, 1, 31],
    [31, 16, 16, 31, 17, 17, 31],
    [31, 1, 2, 4, 8, 8, 8],
    [31, 17, 17, 31, 17, 17, 31],
    [31, 17, 17, 31, 1, 1, 31],
];
const WIDTH: usize = 390;
const HEIGHT: usize = 110;

fn chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
    let mut crc = Crc::new();
    crc.update(name);
    crc.update(data);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(name);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc.sum().to_be_bytes());
}

pub(super) fn challenge() -> Result<(String, Vec<Value>), Error> {
    let n = getrandom::u32().map_err(|_| super::failed())? % 900_000 + 100_000;
    let answer = n.to_string();
    let mut pixels = vec![255; (WIDTH + 1) * HEIGHT];
    for row in pixels.as_chunks_mut::<{ WIDTH + 1 }>().0 {
        row[0] = 0;
    }
    for (index, digit) in answer.bytes().enumerate() {
        for (row, mask) in DIGITS[(digit - b'0') as usize].iter().enumerate() {
            for column in 0..5 {
                if mask & (16 >> column) != 0 {
                    for y in 20 + row * 10..30 + row * 10 {
                        let start = y * (WIDTH + 1) + 1 + 20 + index * 60 + column * 10;
                        pixels[start..start + 10].fill(0);
                    }
                }
            }
        }
    }
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(&pixels).map_err(|_| super::failed())?;
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = [0u8; 13];
    header[..4].copy_from_slice(&(WIDTH as u32).to_be_bytes());
    header[4..8].copy_from_slice(&(HEIGHT as u32).to_be_bytes());
    header[8] = 8;
    chunk(&mut png, b"IHDR", &header);
    chunk(
        &mut png,
        b"IDAT",
        &encoder.finish().map_err(|_| super::failed())?,
    );
    chunk(&mut png, b"IEND", &[]);
    let content = crate::mira::runtime::visual::content(
        json!({
            "width": WIDTH, "height": HEIGHT, "content": [{"type":"image","mediaType":"image/png","data":STANDARD.encode(png)}]
        }),
        "mira_computer_observe",
    )?
    .into_iter()
    .map(super::super::item)
    .collect();
    Ok((answer, content))
}
