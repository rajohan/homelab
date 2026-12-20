use super::{DAYS, Reading};
use schemars::JsonSchema;
use serde::Serialize;

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) enum Direction {
    Unavailable,
    Collecting,
    Variable,
    Stable,
    Shrinking,
    Growing,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Trend {
    direction: Direction,
    observations: usize,
    bytes_per_day: Option<f64>,
    days_to_limit: Option<u32>,
}

// Daily observations are sparse. Keep their offsets when taking the median
// pairwise slope so that gaps do not look like faster growth.
fn slope(points: &[(usize, f64)]) -> f64 {
    let mut slopes = Vec::new();
    for (i, &(a, x)) in points.iter().enumerate() {
        for &(b, y) in &points[i + 1..] {
            slopes.push((y - x) / (b - a) as f64);
        }
    }
    slopes.sort_unstable_by(f64::total_cmp);
    (slopes[(slopes.len() - 1) / 2] + slopes[slopes.len() / 2]) / 2.0
}

pub(super) fn estimate(readings: &[Option<Reading>; DAYS]) -> Trend {
    let mut trend = Trend {
        direction: Direction::Unavailable,
        observations: 0,
        bytes_per_day: None,
        days_to_limit: None,
    };
    let Some(current) = readings[DAYS - 1] else {
        return trend;
    };
    let mut points = Vec::new();
    for (age, reading) in readings.iter().rev().enumerate() {
        if let Some(reading) = reading {
            if reading.limit != current.limit
                || points.last().is_some_and(|(day, _)| age - day > 2)
            {
                break;
            }
            points.push((age, reading.used));
        }
    }
    trend.observations = points.len();
    let recent = points.partition_point(|(age, _)| *age < 7);
    if points.len() < 7 || recent < 5 {
        trend.direction = Direction::Collecting;
        return trend;
    }
    // Age increases into the past. Require the most recent week to agree
    // with the full window before extrapolating an increase or decrease.
    let rate = -slope(&points);
    let week = -slope(&points[..recent]);
    if rate == 0.0 && week == 0.0 {
        trend.direction = Direction::Stable;
        trend.bytes_per_day = Some(0.0);
    } else if rate == 0.0 || !(0.5..=2.0).contains(&(week / rate)) {
        trend.direction = Direction::Variable;
    } else {
        trend.direction = if rate > 0.0 {
            Direction::Growing
        } else {
            Direction::Shrinking
        };
        trend.bytes_per_day = Some(rate);
        if let Some(free) = current.available.filter(|_| rate > 0.0) {
            let days = (free / rate).ceil();
            if days <= 365.0 {
                trend.days_to_limit = Some(days as u32);
            }
        }
    }
    trend
}
