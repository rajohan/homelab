//! Recognise passive browser media from bytes, never an extension or the sender's MIME.
//! These bounded container checks select a player. Only the browser decodes the tracks.

pub(crate) fn is_recording(media: &str) -> bool {
    media.starts_with("audio/") || media.starts_with("video/")
}

pub(super) fn detect(bytes: &[u8]) -> Option<&'static str> {
    let prefix = bytes.get(..4)?;
    match prefix {
        b"RIFF" if bytes.get(8..12)? == b"WAVE" => {
            let size = u32::from_le_bytes(bytes[4..8].try_into().ok()?) as usize;
            let mut chunks = bytes.get(12..size.checked_add(8)?)?;
            let mut format = false;
            for _ in 0..128 {
                let key = chunks.get(..4)?;
                let len = u32::from_le_bytes(chunks.get(4..8)?.try_into().ok()?) as usize;
                chunks = &chunks[8..];
                if key == b"fmt " && len >= 16 {
                    format = true;
                }
                if key == b"data" && format && len > 0 && len <= chunks.len() {
                    return Some("audio/wav");
                }
                chunks = chunks.get(len.checked_add(len % 2)?..)?;
            }
            None
        }
        b"fLaC"
            if bytes.len() > 42 && bytes[4] & 127 == 0 && bytes[5..8] == [0, 0, 34] =>
        {
            Some("audio/flac")
        }
        b"OggS" if bytes.get(4..6)? == [0, 2] => {
            // The page segment count precedes its lacing table and first packet.
            let packet = bytes.get(27 + usize::from(*bytes.get(26)?)..)?;
            if packet.starts_with(b"OpusHead")
                || packet.starts_with(b"\x01vorbis")
                || packet.starts_with(b"\x7fFLAC")
            {
                Some("audio/ogg")
            } else if packet.starts_with(b"\x80theora") {
                Some("video/ogg")
            } else {
                None
            }
        }
        b"\x1a\x45\xdf\xa3" => webm(bytes),
        _ if prefix.starts_with(b"ID3") || bytes[0] == 0xff => frames(bytes),
        _ if bytes.get(4..8)? == b"ftyp" => mp4(bytes),
        _ => None,
    }
}

// Require two consecutive frames, including for tagged files. An ID3 tag can
// also precede AAC audio or be followed by no playable frames at all.
fn frames(mut bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"ID3") {
        if !matches!(bytes.get(3), Some(2..=4)) {
            return None;
        }
        let mut length = 0;
        for &b in bytes.get(6..10)? {
            if b > 127 {
                return None;
            }
            length = (length << 7) | usize::from(b);
        }
        let footer = if bytes[3] == 4 && bytes[5] & 16 != 0 {
            10
        } else {
            0
        };
        bytes = bytes.get(10 + length + footer..)?;
    }
    let (kind, size) = frame(bytes)?;
    let (next, second) = frame(bytes.get(size..)?)?;
    (next == kind && size + second <= bytes.len()).then_some(kind)
}

fn frame(bytes: &[u8]) -> Option<(&'static str, usize)> {
    let [0xff, b, c, d, e, f, _, ..] = *bytes else {
        return None;
    };
    if b & 0xf6 == 0xf0 && (c >> 2) & 15 < 13 {
        let size =
            (usize::from(d & 3) << 11) | (usize::from(e) << 3) | usize::from(f >> 5);
        return (size > 7).then_some(("audio/aac", size));
    }
    if b & 0xe6 != 0xe2 {
        return None;
    }
    let shift = match (b >> 3) & 3 {
        3 => 0,
        2 => 1,
        0 => 2,
        _ => return None,
    };
    let rates = if shift == 0 {
        [
            32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
        ]
    } else {
        [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160]
    };
    let rate = rates.get(usize::from((c >> 4).checked_sub(1)?))?;
    let hz = [44_100usize, 48_000, 32_000].get(usize::from((c >> 2) & 3))? >> shift;
    let scale = if shift == 0 { 144_000 } else { 72_000 };
    Some(("audio/mpeg", rate * scale / hz + usize::from((c >> 1) & 1)))
}

// Walk box boundaries so cover art, metadata and compressed payloads cannot
// be mistaken for a video track in an audio-only MP4.
fn boxes(mut data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let size = u32::from_be_bytes(data.get(..4)?.try_into().ok()?);
        let name = data.get(4..8)?;
        let (header, length) = match size {
            0 => (8, data.len()),
            1 => (
                16,
                usize::try_from(u64::from_be_bytes(data.get(8..16)?.try_into().ok()?))
                    .ok()?,
            ),
            n => (8, n as usize),
        };
        let value = data.get(header..length)?;
        data = &data[length..];
        Some((name, value))
    })
    .take(1024)
}
fn part<'a>(parent: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    boxes(parent).find_map(|(key, data)| (key == name).then_some(data))
}
fn mp4(bytes: &[u8]) -> Option<&'static str> {
    let (_, ftyp) = boxes(bytes).next()?;
    if ftyp.len() < 8 || !ftyp.len().is_multiple_of(4) {
        return None;
    }
    let brand = &ftyp[..4];
    let movie = brand == b"qt  ";
    if !movie
        && !ftyp
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .take(64)
            .any(|(i, b)| {
                i != 1
                    && (matches!(b, b"M4A " | b"M4V " | b"avc1" | b"dash")
                        || b.starts_with(b"mp4")
                        || b.starts_with(b"iso"))
            })
    {
        return None;
    }
    let tracks = part(bytes, b"moov")?;
    if part(bytes, b"mdat")?.is_empty() {
        return None;
    }
    let mut audio = false;
    for (_, track) in boxes(tracks).filter(|(name, _)| *name == b"trak").take(64) {
        let handler = part(part(track, b"mdia")?, b"hdlr")?.get(8..12)?;
        match handler {
            b"vide" => {
                return Some(if movie {
                    "video/quicktime"
                } else {
                    "video/mp4"
                });
            }
            b"soun" => audio = true,
            _ => {}
        }
    }
    audio.then_some("audio/mp4")
}

// The first set bit determines the variable-length integer width. Preserve it
// for element IDs, strip it from lengths. A recording can leave the Segment
// and its final Cluster open-ended.
fn elements(mut data: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    std::iter::from_fn(move || {
        let width = data.first()?.leading_zeros() as usize + 1;
        if width > 4 {
            return None;
        }
        let id = data
            .get(..width)?
            .iter()
            .fold(0u32, |n, &b| n << 8 | u32::from(b));
        data = data.get(width..)?;
        let width = data.first()?.leading_zeros() as usize + 1;
        if width > 8 {
            return None;
        }
        let encoded = data
            .get(..width)?
            .iter()
            .fold(0u64, |n, &b| n << 8 | u64::from(b));
        let mask = (1u64 << (7 * width)) - 1;
        let size = encoded & mask;
        data = &data[width..];
        let length = if size == mask && matches!(id, 0x18538067 | 0x1f43b675) {
            data.len()
        } else {
            usize::try_from(size).ok()?
        };
        let (value, rest) = data.split_at_checked(length)?;
        data = rest;
        Some((id, value))
    })
    .take(512)
}

fn element(bytes: &[u8], key: u32) -> Option<&[u8]> {
    elements(bytes).find_map(|(id, value)| (id == key).then_some(value))
}

fn webm(bytes: &[u8]) -> Option<&'static str> {
    let header = element(bytes, 0x1a45dfa3)?;
    let (audio, video) = match element(header, 0x4282)? {
        b"webm" => ("audio/webm", "video/webm"),
        b"matroska" => ("audio/x-matroska", "video/x-matroska"),
        _ => return None,
    };
    let segment = element(bytes, 0x18538067)?;
    let tracks = element(segment, 0x1654ae6b)?;
    if element(segment, 0x1f43b675)?.is_empty() {
        return None;
    }
    let mut sound = None;
    for (_, track) in elements(tracks).filter(|(id, _)| *id == 0xae).take(64) {
        let key = element(track, 0x83)?;
        if key.is_empty() || key.len() > 8 {
            return None;
        }
        match key.iter().fold(0u64, |acc, &v| acc << 8 | u64::from(v)) {
            1 => return Some(video),
            2 => sound = Some(audio),
            _ => {}
        }
    }
    sound
}
