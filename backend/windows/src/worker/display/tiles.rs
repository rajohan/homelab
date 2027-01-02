//! Fingerprints of small areas in one authorized control observation.
//! Only these fingerprints survive encoding. Recheck the press and release
//! areas without transferring pixels or retaining the desktop image.
use super::{Rect, Result};
use std::hash::{DefaultHasher, Hasher};

const SIDE: usize = 24;
const MARGIN: usize = 5;

pub(super) struct Tiles {
    cols: usize,
    hashes: Vec<u64>,
}

fn fingerprint(pixels: &[u8], width: usize, col: usize, row: usize) -> u64 {
    let first = col * SIDE * 4;
    let last = (first + SIDE * 4).min(width * 4);
    let mut hash = DefaultHasher::new();
    for line in pixels[row * SIDE * width * 4..]
        .chunks_exact(width * 4)
        .take(SIDE)
    {
        hash.write(&line[first..last]);
    }
    hash.finish()
}

/// Cover an area of at least five pixels around the target, including
/// neighboring tiles near a boundary. Clip partial tiles to the frame.
pub(super) fn region((x, y): (i32, i32), frame: (i32, i32)) -> Option<Rect> {
    let axis = |v: i32, span: i32| {
        if !(0..span).contains(&v) {
            return None;
        }
        let offset = v as usize;
        let start = offset.saturating_sub(MARGIN) / SIDE * SIDE;
        let end = ((offset + MARGIN + 1).div_ceil(SIDE) * SIDE).min(span as usize);
        Some((start as i32, (end - start) as i32))
    };
    let (x, w) = axis(x, frame.0)?;
    let (y, h) = axis(y, frame.1)?;
    Some(Rect { x, y, w, h })
}

impl Tiles {
    /// Both jobs borrow the same fresh frame. Keep WIC on the calling COM
    /// thread and join before the backing buffer can be released or reused.
    pub(super) fn with_encoding<T>(
        pixels: &[u8],
        width: usize,
        encode: impl FnOnce() -> Result<T>,
    ) -> Result<(T, Self)> {
        let fingerprint = || Self::new(pixels, width);
        if pixels.len() < 1024 * 1024 {
            return Ok((encode()?, fingerprint()));
        }
        std::thread::scope(|scope| {
            let Ok(job) = std::thread::Builder::new().spawn_scoped(scope, fingerprint)
            else {
                return Ok((encode()?, fingerprint()));
            };
            let output = encode();
            let tiles = job.join().map_err(|_| "Frame comparison unavailable")?;
            Ok((output?, tiles))
        })
    }

    fn new(pixels: &[u8], width: usize) -> Self {
        let cols = width.div_ceil(SIDE);
        let rows = (pixels.len() / (width * 4)).div_ceil(SIDE);
        let mut hashes = Vec::with_capacity(cols * rows);
        for row in 0..rows {
            for col in 0..cols {
                hashes.push(fingerprint(pixels, width, col, row));
            }
        }
        Self { cols, hashes }
    }

    /// A window is re-captured in full. Hash only the tiles around the input.
    pub(super) fn matches_frame(&self, pixels: &[u8], width: usize, area: Rect) -> bool {
        let x = area.x as usize / SIDE;
        let y = area.y as usize / SIDE;
        (y..y + (area.h as usize).div_ceil(SIDE)).all(|row| {
            (x..x + (area.w as usize).div_ceil(SIDE)).all(|col| {
                self.hashes.get(row * self.cols + col)
                    == Some(&fingerprint(pixels, width, col, row))
            })
        })
    }
    pub(super) fn matches(&self, pixels: &[u8], area: Rect) -> bool {
        let origin = area.y as usize / SIDE * self.cols + area.x as usize / SIDE;
        let width = area.w as usize;
        (0..(area.h as usize).div_ceil(SIDE)).all(|row| {
            (0..width.div_ceil(SIDE)).all(|col| {
                self.hashes.get(origin + row * self.cols + col)
                    == Some(&fingerprint(pixels, width, col, row))
            })
        })
    }
}
