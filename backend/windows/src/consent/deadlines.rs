//! The device supervisor and the visible window each verify the same invitation.
use chrono::{NaiveDateTime, Utc};
use std::time::{Duration, Instant, SystemTime};

pub(super) struct Deadlines {
    pub selection: Instant,
    pub session: Instant,
}

pub(super) fn verify(
    selection: &str,
    session: &str,
    keep_open: bool,
    automatic: bool,
) -> Result<Deadlines, &'static str> {
    let clock = Instant::now();
    let utc = chrono::DateTime::<Utc>::from(SystemTime::now());
    let remaining = |s: &str| {
        if s.len() != 24 || !s.as_bytes()[20..23].iter().all(u8::is_ascii_digit) {
            return Err("Invalid consent time.");
        }
        let time = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.3fZ")
            .map_err(|_| "Invalid consent time.")?;
        (time.and_utc() - utc)
            .to_std()
            .map_err(|_| "Expired consent.")
    };
    let selection = remaining(selection)?;
    let session = remaining(session)?;
    if selection.is_zero()
        || selection > Duration::from_secs(60)
        || selection > session
        || (automatic && (keep_open || session > Duration::from_secs(8 * 3600)))
        || (!automatic && !keep_open && session > Duration::from_secs(300))
    {
        return Err("Invalid consent lifetime.");
    }
    Ok(Deadlines {
        selection: clock + selection,
        session: clock.checked_add(session).ok_or("Invalid deadline.")?,
    })
}
