use std::collections::HashMap;

use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone};
use chrono_tz::Tz;

use crate::Span;

const MAX_SPAN_SPLIT_DAYS: i64 = 366;

pub fn human_time(seconds: u32) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let seconds = seconds % 60;
    if hours > 0 {
        if minutes == 0 {
            format!("{}h", hours)
        } else {
            format!("{}h {}m", hours, minutes)
        }
    } else if minutes > 0 {
        if seconds == 0 {
            format!("{}m", minutes)
        } else {
            format!("{}m {}s", minutes, seconds)
        }
    } else {
        "<1m".to_string()
    }
}

#[inline(always)]
pub fn create_timezone_date(
    tz: &Tz,
    date: &chrono::NaiveDate,
    hour: u32,
    minute: u32,
    second: u32,
) -> Result<DateTime<Tz>, String> {
    if let Some(dt) = tz
        .with_ymd_and_hms(date.year(), date.month(), date.day(), hour, minute, second)
        .earliest()
    {
        return Ok(dt);
    }

    // Handle DST gaps (e.g., skipped midnight on spring-forward days).
    let naive = date
        .and_hms_opt(hour, minute, second)
        .ok_or_else(|| "Invalid date/time".to_string())?;
    let step = if hour < 12 { 1 } else { -1 };
    for minutes in 1..=240 {
        let candidate = naive + Duration::minutes(minutes * step);
        if candidate.date() != *date {
            break;
        }
        if let Some(dt) = tz.from_local_datetime(&candidate).earliest() {
            return Ok(dt);
        }
    }

    Err("Invalid date/time".to_string())
}

#[inline(always)]
pub fn generate_date_range(start: NaiveDate, end: NaiveDate) -> Vec<NaiveDate> {
    let mut dates = Vec::new();
    let mut current = start;
    while current <= end {
        dates.push(current);
        current += Duration::days(1);
    }
    dates
}

fn add_seconds(day_buckets: &mut HashMap<NaiveDate, u32>, date: NaiveDate, seconds: u32) {
    let entry = day_buckets.entry(date).or_insert(0);
    *entry = entry.saturating_add(seconds);
}

pub fn process_span_into_buckets(
    span: &Span,
    tz: &Tz,
    day_buckets: &mut HashMap<chrono::NaiveDate, u32>,
) {
    if !span.start_time.is_finite()
        || !span.end_time.is_finite()
        || !span.duration.is_finite()
        || span.duration <= 0.0
    {
        tracing::warn!(
            start_time = span.start_time,
            end_time = span.end_time,
            duration = span.duration,
            "Ignoring span with invalid values"
        );
        return;
    }

    let start_dt_utc =
        match chrono::DateTime::<chrono::Utc>::from_timestamp(span.start_time as i64, 0) {
            Some(dt) => dt,
            None => {
                tracing::warn!("Invalid start timestamp: {}", span.start_time);
                return;
            }
        };
    let end_dt_utc = match chrono::DateTime::<chrono::Utc>::from_timestamp(span.end_time as i64, 0)
    {
        Some(dt) => dt,
        None => {
            tracing::warn!("Invalid end timestamp: {}", span.end_time);
            return;
        }
    };

    if end_dt_utc < start_dt_utc {
        tracing::warn!(
            start_time = span.start_time,
            end_time = span.end_time,
            "Ignoring span whose end precedes its start"
        );
        return;
    }

    let start_local = start_dt_utc.with_timezone(tz);
    let end_local = end_dt_utc.with_timezone(tz);
    let start_date = start_local.date_naive();
    let end_date = end_local.date_naive();
    let max_duration = end_dt_utc
        .signed_duration_since(start_dt_utc)
        .num_seconds()
        .saturating_add(1)
        .max(0) as f64;
    let duration = span.duration.min(max_duration);
    if duration <= 0.0 {
        return;
    }

    if start_date == end_date {
        let seconds = duration.round().clamp(0.0, f64::from(u32::MAX)) as u32;
        add_seconds(day_buckets, start_date, seconds);
    } else {
        split_span_across_days(duration, &start_local, &end_local, tz, day_buckets);
    }
}

fn split_span_across_days(
    duration: f64,
    start_local: &chrono::DateTime<Tz>,
    end_local: &chrono::DateTime<Tz>,
    tz: &Tz,
    day_buckets: &mut HashMap<chrono::NaiveDate, u32>,
) {
    let end_date = end_local.date_naive();
    if (end_date - start_local.date_naive()).num_days() > MAX_SPAN_SPLIT_DAYS {
        tracing::warn!("Ignoring span that crosses too many days");
        return;
    }

    let mut current = *start_local;
    let mut remaining = duration;
    let mut days_processed = 0i64;

    while current.date_naive() < end_date
        && remaining > 0.0
        && days_processed < MAX_SPAN_SPLIT_DAYS
    {
        days_processed += 1;
        let next_midnight = match create_timezone_date(tz, &current.date_naive(), 23, 59, 59) {
            Ok(dt) => dt,
            Err(_) => {
                tracing::warn!("Unable to resolve local day end");
                break;
            }
        };

        let seconds = (next_midnight.timestamp() - current.timestamp() + 1).max(0) as f64;
        let consumed = seconds.min(remaining);
        let to_add = consumed.round().clamp(0.0, f64::from(u32::MAX)) as u32;
        add_seconds(day_buckets, current.date_naive(), to_add);
        remaining -= consumed;
        current = next_midnight + Duration::seconds(1);
    }

    if remaining > 0.0 {
        let to_add = remaining.round().clamp(0.0, f64::from(u32::MAX)) as u32;
        add_seconds(day_buckets, end_date, to_add);
    }
}
