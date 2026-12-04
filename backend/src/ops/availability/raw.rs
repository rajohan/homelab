use super::{Counts, DAY, source::Source};
use crate::{
    Error,
    ops::{
        http::{Endpoint, failed},
        metrics,
    },
};
use std::collections::BTreeMap;

pub(super) struct Retained {
    pub first: f64,
    pub expression: String,
}
pub(super) async fn retained(
    endpoint: &Endpoint,
    source: &Source,
    after: i64,
    end: i64,
) -> Result<Option<Retained>, Error> {
    if after >= end {
        return Ok(None);
    }
    let first = format!("tfirst_over_time({}[{}s])", source.identity(), end - after);
    let q = if source.exporter.is_some() {
        first
    } else {
        format!("min({first})")
    };
    let results = metrics::instant(endpoint, &q, false, Some(end)).await?;
    let mut found = None;
    for result in results {
        let instance = result
            .metric
            .get("instance")
            .map(String::as_str)
            .unwrap_or("");
        if let Some(hash) = &source.exporter
            && *hash != crate::ops::sha256(instance.as_bytes())[..16]
        {
            continue;
        }
        let t = result
            .value
            .1
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && *n > 0.0 && *n <= end as f64)
            .ok_or_else(failed)?;
        if found.as_ref().is_none_or(|r: &Retained| r.first > t) {
            let expression = if source.exporter.is_some() {
                source.resolve(instance).expression()
            } else {
                source.expression()
            };
            found = Some(Retained {
                first: t,
                expression,
            });
        }
    }
    Ok(found)
}
pub(super) async fn points(
    endpoint: &Endpoint,
    expression: &str,
    after: i64,
    end: i64,
) -> Result<BTreeMap<i64, u8>, Error> {
    if after >= end || end - after > DAY * 60 {
        return Err(failed());
    }
    let q = format!("({expression})[{}s:60s]", end - after);
    let mut states = BTreeMap::new();
    for (ts, raw) in metrics::matrix(endpoint, &q, Some(end), 1441).await? {
        if ts <= after as f64 || ts > end as f64 {
            continue;
        }
        if ts % 60.0 != 0.0 {
            return Err(failed());
        }
        let val = match raw.parse::<f64>() {
            Ok(0.0) => b'0',
            Ok(1.0) => b'1',
            _ => continue,
        };
        if states.insert(ts as i64 / 60, val).is_some() {
            return Err(failed());
        }
    }
    Ok(states)
}
async fn count(
    endpoint: &Endpoint,
    expression: &str,
    after: i64,
    end: i64,
) -> Result<Counts, Error> {
    let q = format!(
        "count_values_over_time(\"availability_state\", ({expression})[{}s:60s])",
        (end - after) * 60
    );
    let rows = metrics::instant(endpoint, &q, false, Some(end * 60)).await?;
    let mut counts = [None; 2];
    for row in rows {
        let slot = match row.metric.get("availability_state").map(String::as_str) {
            Some("0") => 0,
            Some("1") => 1,
            _ => continue,
        };
        let n = row
            .value
            .1
            .parse::<f64>()
            .ok()
            .filter(|n| {
                n.is_finite()
                    && *n >= 0.0
                    && n.fract() == 0.0
                    && *n <= (end - after) as f64
            })
            .ok_or_else(failed)? as i64;
        if counts[slot].replace(n).is_some() {
            return Err(failed());
        }
    }
    let healthy = counts[1].unwrap_or(0);
    let observed = healthy + counts[0].unwrap_or(0);
    if observed > end - after {
        return Err(failed());
    }
    Ok(Counts {
        available: healthy,
        observed,
    })
}

/// Merge raw ranges only where the archive has no observation. Older wholly unarchived
/// ranges use aggregate queries. Recent or partially archived days keep minute precision.
pub(super) async fn merge(
    endpoint: &Endpoint,
    source: &Source,
    state: &mut super::History,
) -> Result<(), Error> {
    let start = state.start();
    let end = state.end;
    let floor = state.next_day.map(|d| d * DAY - 1).unwrap_or(0).max(start);
    let Some(raw) = retained(endpoint, source, floor * 60, end * 60).await? else {
        return Ok(());
    };
    state.set_first(raw.first);
    let first = ((raw.first / 60.0).ceil() as i64).max(floor + 1);
    for n in 0..state.intervals.len() {
        let (from, to) = state.interval(n);
        let mut at = (from + 1).max(first);
        while at <= to {
            let day_end = (at.div_euclid(DAY) * DAY + DAY - 1).min(to);
            let data = state.slice(at, day_end);
            if !data.contains(&b'?') {
                at = day_end + 1;
                continue;
            }
            if at <= end - 7 * DAY && data.iter().all(|&v| v == b'?') {
                let mut last = day_end;
                while last < to && last < end - 7 * DAY {
                    let next = (last + DAY).min(to).min(end - 7 * DAY);
                    if !state.slice(last + 1, next).iter().all(|&v| v == b'?') {
                        break;
                    }
                    last = next;
                }
                state.intervals[n] +=
                    count(endpoint, &raw.expression, at - 1, last).await?;
                at = last + 1;
            } else {
                let first_gap =
                    at + data.iter().position(|&v| v == b'?').ok_or_else(failed)? as i64;
                let last_gap =
                    at + data.iter().rposition(|&v| v == b'?').ok_or_else(failed)? as i64;
                for (minute, val) in points(
                    endpoint,
                    &raw.expression,
                    (first_gap - 1) * 60,
                    last_gap * 60,
                )
                .await?
                {
                    state.observe(n, minute, val);
                }
                at = day_end + 1;
            }
        }
    }
    Ok(())
}
