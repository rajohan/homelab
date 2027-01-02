//! One observation, one uninterrupted window binding and one final readback.
mod movement;

use super::super::sequence::Step;
use super::*;
use serde_json::json;
use std::{thread, time::Instant};
use windows_sys::Win32::System::SystemInformation::GetTickCount;

/// Only advance the operator-activity stamp to the time supplied to Windows
/// in *our* batch. Never adopt the current last-input time after a delay.
pub(super) fn timestamp(batch: &mut [INPUT]) -> u32 {
    let tick = unsafe { GetTickCount() };
    for event in batch {
        if event.r#type == INPUT_MOUSE {
            event.Anonymous.mi.time = tick;
        } else {
            event.Anonymous.ki.time = tick;
        }
    }
    tick
}

fn interrupted(sent: usize) -> (Effect, usize) {
    let effect = if sent == 0 {
        Effect::Refused
    } else {
        Effect::Partial { released: true }
    };
    (effect, sent)
}

fn cursor() -> Option<POINT> {
    let mut p = POINT::default();
    (unsafe { GetCursorPos(&mut p) } != 0).then_some(p)
}

/// A previously focused child alone is not enough. Only type into the same
/// editable control that was visible at the planned click before the sequence.
fn editor(p: POINT, stamp: &Stamp) -> Option<usize> {
    let hwnd = unsafe { WindowFromPoint(p) };
    let mut name = [0u16; 16];
    let len = unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) };
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) };
    (len == 4
        && name[..4].iter().copied().eq("Edit".encode_utf16())
        && root_at(p) == stamp.foreground
        && style != 0
        && style & (ES_PASSWORD | ES_READONLY | WS_DISABLED as i32) == 0)
        .then_some(hwnd as usize)
}

fn text_target(
    steps: &[Step],
    stamp: &Stamp,
    frame: (i32, i32),
) -> Option<(POINT, usize)> {
    let [.., Step::Click { x, y }, Step::Type { .. }] = steps else {
        return None;
    };
    let p = stamp
        .scoped?
        .map_pixel((i32::from(*x), i32::from(*y)), frame)?;
    Some((p, editor(p, stamp)?))
}

pub(in crate::worker::display) fn play(
    steps: &[Step],
    stamp: &mut Stamp,
    layout: &Layout,
    frame: (i32, i32),
    authorize: impl Fn(&Stamp, &[(i32, i32)]) -> Result<bool>,
    active: impl Fn() -> bool,
) -> (Effect, usize) {
    if stamp.scoped.is_none() || !active() || !stamp.current() {
        return (Effect::Refused, 0);
    }
    if matches!(steps.first(), Some(Step::Hold { .. })) {
        return movement::run(steps, stamp, layout, &active, |s| {
            authorize(s, &[]).unwrap_or(false)
        });
    }
    let field = text_target(steps, stamp, frame);
    if matches!(steps.last(), Some(Step::Type { .. })) && field.is_none() {
        return (Effect::Refused, 0);
    }

    for (index, step) in steps.iter().enumerate() {
        if !active() || !stamp.current() {
            return interrupted(index);
        }
        let (method, args) = match step {
            Step::Click { x, y } => ("click", json!({"x":x,"y":y})),
            Step::Type { text } => {
                stamp.control = field.map(|(_, id)| id);
                ("type", json!({"text":text}))
            }
            _ => return interrupted(index),
        };
        let Ok(Some(plan)) = plan(method, &args, stamp, layout, frame) else {
            return interrupted(index);
        };
        let ready = || {
            active()
                && (method != "type"
                    || field.is_some_and(|(p, id)| {
                        cursor().is_some_and(|now| now.x == p.x && now.y == p.y)
                            && editor(p, stamp) == Some(id)
                            && stamp.focused()
                    }))
        };
        let mut tick = stamp.tick;
        let result = dispatch(
            &plan.events,
            &plan.aim,
            stamp,
            || authorize(stamp, &plan.targets),
            ready,
            Some(&mut tick),
        );
        match result {
            Ok(Effect::Unverified) => {
                stamp.tick = tick;
                if index + 1 < steps.len() {
                    // Give the window time to handle focus and repaint. The
                    // next click still checks its tiles against the source.
                    thread::sleep(Duration::from_millis(32));
                }
            }
            Ok(effect @ Effect::Partial { .. }) => return (effect, index),
            _ => return interrupted(index),
        }
    }
    (Effect::Unverified, steps.len())
}
