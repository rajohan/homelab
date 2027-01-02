//! A gesture has no persistent key state outside this call.
use super::super::super::sequence::key_code;
use super::*;

const POLL: Duration = Duration::from_millis(5);
const MOUSE_INTERVAL_MS: u32 = 16;

fn key(name: &str) -> Option<Key> {
    let vk = key_code(name)?;
    Some(Key::Virtual {
        vk,
        extended: (VK_LEFT..=VK_DOWN).contains(&vk),
    })
}

fn down(k: &Key) -> bool {
    matches!(k, Key::Virtual {vk,..} if unsafe{ GetAsyncKeyState(i32::from(*vk)) } < 0)
}

/// Record the accepted prefix, including a short write in the middle of a
/// chord. Only release keys this gesture put down, in reverse order.
#[derive(Default)]
struct Held {
    keys: Vec<Key>,
    started: bool,
}
impl Held {
    fn transition(&self, keys: &[String]) -> Option<Vec<Event>> {
        let next = keys
            .iter()
            .map(|name| key(name))
            .collect::<Option<Vec<_>>>()?;
        let mut events = Vec::with_capacity(8);
        for &k in self.keys.iter().rev() {
            if !next.contains(&k) {
                events.push(Event::Up(k));
            }
        }
        for k in next {
            if !self.keys.contains(&k) {
                if down(&k) {
                    return None;
                };
                events.push(Event::Down(k));
            }
        }
        Some(events)
    }

    fn send(&mut self, stamp: &mut Stamp, events: &[Event]) -> bool {
        if events.is_empty() {
            return true;
        }
        let mut batch: Vec<_> = events.iter().map(|e| e.native()).collect();
        let tick = timestamp(&mut batch);
        let sent = inject(&batch);
        self.started |= sent > 0;
        for event in &events[..sent] {
            match *event {
                Event::Down(k) => self.keys.push(k),
                Event::Up(k) => self.keys.retain(|other| *other != k),
                _ => {}
            }
        }
        if sent != batch.len() {
            return false;
        }
        // An asynchronous Windows input queue may still show the previous
        // stamp. Never accept an intervening timestamp as our own.
        let sent_at = Instant::now();
        while last_input() == Some(stamp.tick)
            && tick != stamp.tick
            && sent_at.elapsed() < POLL
        {
            thread::yield_now();
        }
        stamp.tick = tick;
        stamp.quiet()
    }

    fn clear(&mut self) -> bool {
        if self.keys.is_empty() {
            return true;
        }
        let pending: Vec<_> = self.keys.drain(..).map(Event::Down).collect();
        release(&pending)
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Relative motion is only safe when the application already confines the
/// pointer. Otherwise map the delta to an independently checked destination.
fn movement(stamp: &Stamp, layout: &Layout, dx: i32, dy: i32) -> Option<Event> {
    let area = stamp.scoped?;
    let here = cursor()?;
    let mut clip = RECT::default();
    if unsafe { GetClipCursor(&mut clip) } == 0 || root_at(here) != stamp.foreground {
        return None;
    }
    // DWM reports one more pixel along each edge than the captured
    // area. A full-screen game may confine the pointer to that frame.
    let confined = clip.left >= area.x.saturating_sub(1)
        && clip.top >= area.y.saturating_sub(1)
        && clip.right <= area.x.checked_add(area.w)?.saturating_add(1)
        && clip.bottom <= area.y.checked_add(area.h)?.saturating_add(1);
    if confined {
        return Some(Event::Relative(dx, dy));
    }
    let p = POINT {
        x: here.x.checked_add(dx)?,
        y: here.y.checked_add(dy)?,
    };
    let aim = Aim::Window {
        hwnd: stamp.foreground,
        points: vec![p],
    };
    (layout.contains(p) && aim.holds(stamp)).then(|| motion(layout, p))
}

/// Reject a known bad later phase before starting the first one. Actual
/// locations are still checked as the pointer moves and the app responds.
fn ready(steps: &[Step], stamp: &Stamp, layout: &Layout) -> bool {
    let (mut x, mut y) = (0, 0);
    for step in steps {
        let Step::Hold { keys, dx, dy, .. } = step else {
            return false;
        };
        if !keys.iter().all(|name| key(name).is_some_and(|k| !down(&k))) {
            return false;
        }
        if *dx != 0 || *dy != 0 {
            x += i32::from(*dx);
            y += i32::from(*dy);
            if movement(stamp, layout, x, y).is_none() {
                return false;
            }
        }
    }
    true
}

pub(super) fn run(
    steps: &[Step],
    stamp: &mut Stamp,
    layout: &Layout,
    active: impl Fn() -> bool,
    authorize: impl Fn(&Stamp) -> bool,
) -> (Effect, usize) {
    let mut held = Held::default();
    let mut sent = 0;
    let mut deadline = None;
    if !ready(steps, stamp, layout) {
        return (Effect::Refused, 0);
    }

    'sequence: for step in steps {
        let Step::Hold {
            keys,
            duration_ms,
            dx,
            dy,
        } = step
        else {
            break;
        };
        if !active() || !authorize(stamp) {
            break;
        }
        let Some(mut events) = held.transition(keys) else {
            break;
        };
        let ms = u32::from(*duration_ms);
        let duration = Duration::from_millis(u64::from(ms));
        // Space the samples evenly. An interval of e.g. 65 ms must not
        // depend on waking inside a final 1 ms slot to finish the motion.
        let samples = if (*dx, *dy) == (0, 0) {
            1
        } else {
            ms.div_ceil(MOUSE_INTERVAL_MS)
        };
        let start = deadline.unwrap_or_else(Instant::now);
        let end = start + duration;
        deadline = Some(end);
        let mut next = start;
        let mut prior = (0, 0);
        loop {
            let now = Instant::now();
            if !active() || !stamp.focused() || !stamp.quiet() {
                break 'sequence;
            }
            if now >= end {
                // A late wake after the last scheduled event is harmless.
                // Never start a key press or catch up on a missed movement.
                if next == start || prior != (i32::from(*dx), i32::from(*dy)) {
                    break 'sequence;
                }
                break;
            }
            if now >= next {
                // Use absolute deadlines. After a delayed wake send only
                // the current cumulative displacement, never a backlog.
                let elapsed = (now - start).as_millis() as u32;
                let sample = 1 + elapsed * samples / ms;
                let due = start
                    + Duration::from_millis(u64::from((sample * ms).div_ceil(samples)));
                let offset = |d: i16| i32::from(d) * sample as i32 / samples as i32;
                let target = (offset(*dx), offset(*dy));
                if target != prior {
                    let Some(event) =
                        movement(stamp, layout, target.0 - prior.0, target.1 - prior.1)
                    else {
                        break 'sequence;
                    };
                    events.push(event);
                    prior = target;
                }
                if !events.is_empty() {
                    if Instant::now() >= end
                        || !active()
                        || !stamp.current()
                        || !stamp.focused()
                        || !stamp.quiet()
                        || !held.send(stamp, &events)
                    {
                        break 'sequence;
                    }
                    events.clear();
                }
                next = due;
            }
            let now = Instant::now();
            thread::sleep(next.saturating_duration_since(now).min(POLL));
        }
        sent += 1;
    }
    if !held.clear() {
        return (Effect::Partial { released: false }, sent);
    }
    if sent == steps.len() {
        (Effect::Unverified, sent)
    } else if held.started {
        (Effect::Partial { released: true }, sent)
    } else {
        (Effect::Refused, 0)
    }
}
