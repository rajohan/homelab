//! A foreground window never uses a desktop DC, even for the pre-click check.
use super::{Observation, Rect, Result, Tiles, input, protocol, tiles};
use crate::{
    capture::{Frame, WindowCapture, image},
    worker::identity::{self, Identity},
};
use serde_json::Value;
use std::time::Instant;

pub(super) struct Window {
    id: Identity,
    capture: WindowCapture,
}
impl Window {
    pub fn open(grant: &Value) -> Result<Self> {
        protocol::keys(
            grant,
            &[
                "mode",
                "scope",
                "delivery",
                "visualWindow",
                "pid",
                "windowId",
                "startedAt",
                "executable",
            ],
        )?;
        let hwnd: usize = grant["windowId"]
            .as_str()
            .ok_or("Missing window")?
            .parse()?;
        let id = identity::get(hwnd as _)?;
        if grant["scope"] != "window"
            || grant["mode"] != "control"
            || grant["delivery"] != "foreground"
            || grant["visualWindow"] != true
            || grant["pid"] != id.pid
            || grant["startedAt"].as_str().and_then(|s| s.parse().ok())
                != Some(id.started)
            || grant["executable"]
                .as_str()
                .is_none_or(|exe| id.exe != std::path::Path::new(exe))
        {
            return Err("Invalid window grant".into());
        }
        let capture = WindowCapture::open(id.pid, id.hwnd, id.started)?;
        Ok(Self { id, capture })
    }
    fn read(&self, stamp: &input::Stamp, region: Option<Rect>) -> Result<Option<Frame>> {
        let Some(bounds) = stamp.bounds() else {
            return Ok(None);
        };
        if !stamp.current() || !super::connected() {
            return Ok(None);
        }
        let captured = self.capture.read(region, super::connected);
        if !super::connected() || !stamp.current() {
            return Ok(None);
        }
        let Some(frame) = captured? else {
            return Ok(None);
        };
        let area = Rect {
            x: frame.left,
            y: frame.top,
            w: frame.width as i32,
            h: frame.height as i32,
        };
        let expected = region.map_or(bounds, |r| Rect {
            x: bounds.x + r.x,
            y: bounds.y + r.y,
            ..r
        });
        Ok((expected == area).then_some(frame))
    }
    pub fn observe(&self, compact: bool) -> Result<Option<(Observation, Vec<u8>)>> {
        let Some(stamp) = input::Stamp::for_window(&self.id) else {
            return Ok(None);
        };
        let Some(frame) = self.read(&stamp, None)? else {
            return Ok(None);
        };
        let ((jpg, w, h), tiles) =
            Tiles::with_encoding(&frame.pixels, frame.width as usize, || {
                image::encode_frame(
                    &frame.pixels,
                    frame.width,
                    frame.height,
                    true,
                    1_500_000,
                    if compact {
                        image::Size::Compact
                    } else {
                        image::Size::Window
                    },
                )?
                .ok_or_else(|| "Window frame too large".into())
            })?;
        if !stamp.current() {
            return Ok(None);
        }
        Ok(Some((
            Observation {
                when: Instant::now(),
                frame: (w as i32, h as i32),
                control: Some((stamp, tiles)),
            },
            jpg,
        )))
    }
    pub fn unchanged(
        &self,
        stamp: &input::Stamp,
        tiles: &Tiles,
        targets: &[(i32, i32)],
    ) -> bool {
        if targets.is_empty() {
            return stamp.current();
        }
        // A click needs only the tiles around one point. For a drag keep
        // both endpoints in the same fresh frame.
        if let [point] = targets {
            let Some(area) = stamp
                .bounds()
                .and_then(|r| tiles::region(*point, (r.w, r.h)))
            else {
                return false;
            };
            return matches!(self.read(stamp, Some(area)), Ok(Some(f)) if tiles.matches(&f.pixels, area));
        }
        let Ok(Some(frame)) = self.read(stamp, None) else {
            return false;
        };
        let dim = (frame.width as i32, frame.height as i32);
        targets.iter().all(|&p| {
            tiles::region(p, dim).is_some_and(|area| {
                tiles.matches_frame(&frame.pixels, frame.width as usize, area)
            })
        })
    }
}
