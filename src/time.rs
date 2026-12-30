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
    let days = (end - start).num_days();
    if days < 0 {
        return Vec::new();
    }
    let mut dates = Vec::with_capacity((days + 1) as usize);
    let mut current = start;
    while current <= end {
        dates.push(current);
        current += Duration::days(1);
    }
    dates
}

#[inline(always)]
fn round_seconds(seconds: f64) -> u32 {
    seconds.round().clamp(0.0, f64::from(u32::MAX)) as u32
}

pub struct DayBucketIndex {
    start_date: NaiveDate,
    end_date: NaiveDate,
    tz: Tz,
    /// Precomputed local day boundaries as Unix timestamps (length = days + 1).
    /// `boundaries[i]` is the start of day `start_date + i` (inclusive), and
    /// `boundaries[i + 1]` is the exclusive end of day `start_date + i`,
    /// matching `create_timezone_date(tz, &day, 23, 59, 59).timestamp() + 1`.
    boundaries: Vec<i64>,
    /// Flat per-day accumulated seconds (length = days).
    buckets: Vec<u32>,
    /// Cached index of the last matched day for O(1) lookup on sorted spans.
    last_idx: usize,
}

impl DayBucketIndex {
    pub fn new(start_date: NaiveDate, end_date: NaiveDate, tz: Tz) -> Result<Self, String> {
        let num_days = (end_date - start_date).num_days();
        if num_days < 0 {
            return Ok(Self {
                start_date,
                end_date,
                tz,
                boundaries: Vec::new(),
                buckets: Vec::new(),
                last_idx: 0,
            });
        }

        let days = (num_days + 1) as usize;
        let mut boundaries = Vec::with_capacity(days + 1);
        boundaries.push(create_timezone_date(&tz, &start_date, 0, 0, 0)?.timestamp());

        let mut current = start_date;
        for _ in 0..days {
            let day_end_excl = create_timezone_date(&tz, &current, 23, 59, 59)?.timestamp() + 1;
            boundaries.push(day_end_excl);
            current += Duration::days(1);
        }

        Ok(Self {
            start_date,
            end_date,
            tz,
            boundaries,
            buckets: vec![0u32; days],
            last_idx: 0,
        })
    }

    #[inline(always)]
    fn find_day_idx(&self, ts: i64) -> usize {
        let last = self.last_idx;
        if ts >= self.boundaries[last] && ts < self.boundaries[last + 1] {
            return last;
        }
        let next = last + 1;
        if next < self.buckets.len()
            && ts >= self.boundaries[next]
            && ts < self.boundaries[next + 1]
        {
            return next;
        }
        self.boundaries[..=self.buckets.len()]
            .partition_point(|&b| b <= ts)
            .saturating_sub(1)
            .min(self.buckets.len() - 1)
    }

    #[inline(always)]
    fn add_date_seconds(&mut self, date: NaiveDate, seconds: u32) {
        if date >= self.start_date && date <= self.end_date {
            let idx = (date - self.start_date).num_days() as usize;
            self.buckets[idx] = self.buckets[idx].saturating_add(seconds);
        }
    }

    #[inline]
    pub fn process_span(&mut self, span: &Span) {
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

        let start_ts = span.start_time as i64;
        let end_ts = span.end_time as i64;
        if end_ts < start_ts {
            tracing::warn!(
                start_time = span.start_time,
                end_time = span.end_time,
                "Ignoring span whose end precedes its start"
            );
            return;
        }

        let max_duration = end_ts.saturating_sub(start_ts).saturating_add(1).max(0) as f64;
        let duration = span.duration.min(max_duration);
        if duration <= 0.0 || self.buckets.is_empty() {
            return;
        }

        let first_bound = self.boundaries[0];
        let last_bound = self.boundaries[self.buckets.len()];
        if end_ts < first_bound || start_ts >= last_bound {
            return;
        }

        // Fast path: span lies completely within [start_date, end_date].
        if start_ts >= first_bound && end_ts < last_bound {
            let start_idx = self.find_day_idx(start_ts);
            self.last_idx = start_idx;

            if end_ts < self.boundaries[start_idx + 1] {
                let seconds = round_seconds(duration);
                self.buckets[start_idx] = self.buckets[start_idx].saturating_add(seconds);
                return;
            }

            let end_idx = self.find_day_idx(end_ts);
            if (end_idx - start_idx) as i64 > MAX_SPAN_SPLIT_DAYS {
                tracing::warn!("Ignoring span that crosses too many days");
                return;
            }

            let mut current_ts = start_ts;
            let mut remaining = duration;
            let mut idx = start_idx;
            let mut days_processed = 0i64;

            while idx < end_idx && remaining > 0.0 && days_processed < MAX_SPAN_SPLIT_DAYS {
                days_processed += 1;
                let day_end = self.boundaries[idx + 1];
                let seconds = (day_end - current_ts).max(0) as f64;
                let consumed = seconds.min(remaining);
                let to_add = round_seconds(consumed);
                self.buckets[idx] = self.buckets[idx].saturating_add(to_add);
                remaining -= consumed;
                current_ts = day_end;
                idx += 1;
            }

            if remaining > 0.0 {
                let to_add = round_seconds(remaining);
                self.buckets[end_idx] = self.buckets[end_idx].saturating_add(to_add);
            }
            self.last_idx = end_idx;
            return;
        }

        // Boundary-straddling span: fall back to timezone-aware splitting.
        self.process_span_straddling(span, duration);
    }

    fn process_span_straddling(&mut self, span: &Span, duration: f64) {
        let start_dt_utc =
            match chrono::DateTime::<chrono::Utc>::from_timestamp(span.start_time as i64, 0) {
                Some(dt) => dt,
                None => {
                    tracing::warn!("Invalid start timestamp: {}", span.start_time);
                    return;
                }
            };
        let end_dt_utc =
            match chrono::DateTime::<chrono::Utc>::from_timestamp(span.end_time as i64, 0) {
                Some(dt) => dt,
                None => {
                    tracing::warn!("Invalid end timestamp: {}", span.end_time);
                    return;
                }
            };

        let start_local = start_dt_utc.with_timezone(&self.tz);
        let end_local = end_dt_utc.with_timezone(&self.tz);
        let start_date = start_local.date_naive();
        let end_date = end_local.date_naive();

        if start_date == end_date {
            self.add_date_seconds(start_date, round_seconds(duration));
            return;
        }

        if (end_date - start_date).num_days() > MAX_SPAN_SPLIT_DAYS {
            tracing::warn!("Ignoring span that crosses too many days");
            return;
        }

        let mut current = start_local;
        let mut remaining = duration;
        let mut days_processed = 0i64;

        while current.date_naive() < end_date
            && remaining > 0.0
            && days_processed < MAX_SPAN_SPLIT_DAYS
        {
            days_processed += 1;
            let next_midnight =
                match create_timezone_date(&self.tz, &current.date_naive(), 23, 59, 59) {
                    Ok(dt) => dt,
                    Err(_) => {
                        tracing::warn!("Unable to resolve local day end");
                        break;
                    }
                };

            let seconds = (next_midnight.timestamp() - current.timestamp() + 1).max(0) as f64;
            let consumed = seconds.min(remaining);
            self.add_date_seconds(current.date_naive(), round_seconds(consumed));
            remaining -= consumed;
            current = next_midnight + Duration::seconds(1);
        }

        if remaining > 0.0 {
            self.add_date_seconds(end_date, round_seconds(remaining));
        }
    }

    pub fn into_day_buckets(self) -> HashMap<NaiveDate, u32> {
        let non_zero = self.buckets.iter().filter(|&&s| s > 0).count();
        let mut map = HashMap::with_capacity(non_zero);
        let mut current = self.start_date;
        for seconds in self.buckets {
            if seconds > 0 {
                map.insert(current, seconds);
            }
            current += Duration::days(1);
        }
        map
    }
}

#[cfg(test)]
fn add_seconds(day_buckets: &mut HashMap<NaiveDate, u32>, date: NaiveDate, seconds: u32) {
    let entry = day_buckets.entry(date).or_insert(0);
    *entry = entry.saturating_add(seconds);
}

#[cfg(test)]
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

#[cfg(test)]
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

    while current.date_naive() < end_date && remaining > 0.0 && days_processed < MAX_SPAN_SPLIT_DAYS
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

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_equiv(start: NaiveDate, end: NaiveDate, tz: Tz, spans: &[Span]) {
        let mut old_buckets = HashMap::new();
        for span in spans {
            process_span_into_buckets(span, &tz, &mut old_buckets);
        }

        let mut index = DayBucketIndex::new(start, end, tz).unwrap();
        for span in spans {
            index.process_span(span);
        }
        let new_buckets = index.into_day_buckets();

        let mut d = start;
        while d <= end {
            let old_val = old_buckets.get(&d).copied().unwrap_or(0);
            let new_val = new_buckets.get(&d).copied().unwrap_or(0);
            assert_eq!(old_val, new_val, "mismatch on {d} in {tz}");
            d += Duration::days(1);
        }
        for k in new_buckets.keys() {
            assert!(
                *k >= start && *k <= end,
                "unexpected key {k} outside window"
            );
        }
    }

    #[test]
    fn day_bucket_index_matches_legacy_in_utc() {
        let tz: Tz = "UTC".parse().unwrap();
        let start = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2025, 12, 31).unwrap();
        let t = |y, m, d, hh, mm, ss| {
            create_timezone_date(&tz, &NaiveDate::from_ymd_opt(y, m, d).unwrap(), hh, mm, ss)
                .unwrap()
                .timestamp() as f64
        };

        let spans = vec![
            // Same-day span
            Span {
                start_time: t(2025, 3, 15, 10, 0, 0),
                end_time: t(2025, 3, 15, 11, 30, 0),
                duration: 5400.0,
            },
            // Same-day clamped duration
            Span {
                start_time: t(2025, 3, 15, 12, 0, 0),
                end_time: t(2025, 3, 15, 12, 5, 0),
                duration: 9999.0,
            },
            // Multi-day span (3 days)
            Span {
                start_time: t(2025, 6, 1, 22, 0, 0),
                end_time: t(2025, 6, 3, 4, 0, 0),
                duration: 100_000.0,
            },
            // Unsorted jump backwards
            Span {
                start_time: t(2025, 1, 10, 0, 0, 0),
                end_time: t(2025, 1, 10, 1, 0, 0),
                duration: 3600.0,
            },
            // Straddling before start_date
            Span {
                start_time: t(2024, 12, 31, 23, 0, 0),
                end_time: t(2025, 1, 1, 2, 0, 0),
                duration: 10_800.0,
            },
            // Straddling after end_date
            Span {
                start_time: t(2025, 12, 31, 22, 0, 0),
                end_time: t(2026, 1, 1, 3, 0, 0),
                duration: 18_000.0,
            },
            // Completely before / after window
            Span {
                start_time: t(2024, 6, 1, 0, 0, 0),
                end_time: t(2024, 6, 1, 1, 0, 0),
                duration: 3600.0,
            },
            Span {
                start_time: t(2026, 6, 1, 0, 0, 0),
                end_time: t(2026, 6, 1, 1, 0, 0),
                duration: 3600.0,
            },
            // Exceeds MAX_SPAN_SPLIT_DAYS (ignored)
            Span {
                start_time: t(2025, 1, 1, 0, 0, 0),
                end_time: t(2026, 1, 5, 0, 0, 0),
                duration: 1_000_000.0,
            },
            // Invalid spans
            Span {
                start_time: f64::NAN,
                end_time: t(2025, 1, 1, 1, 0, 0),
                duration: 10.0,
            },
            Span {
                start_time: t(2025, 1, 2, 1, 0, 0),
                end_time: t(2025, 1, 2, 0, 0, 0),
                duration: 10.0,
            },
            Span {
                start_time: t(2025, 1, 2, 0, 0, 0),
                end_time: t(2025, 1, 2, 1, 0, 0),
                duration: 0.0,
            },
        ];

        assert_equiv(start, end, tz, &spans);
    }

    #[test]
    fn day_bucket_index_matches_legacy_across_la_dst() {
        let tz: Tz = "America/Los_Angeles".parse().unwrap();
        let start = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2025, 12, 31).unwrap();
        let t = |y, m, d, hh, mm, ss| {
            create_timezone_date(&tz, &NaiveDate::from_ymd_opt(y, m, d).unwrap(), hh, mm, ss)
                .unwrap()
                .timestamp() as f64
        };

        let spans = vec![
            // DST spring-forward (2025-03-09 is 23h in America/Los_Angeles)
            Span {
                start_time: t(2025, 3, 8, 22, 0, 0),
                end_time: t(2025, 3, 10, 4, 0, 0),
                duration: 104_400.0,
            },
            // Same-day spanning spring-forward gap
            Span {
                start_time: t(2025, 3, 9, 1, 30, 0),
                end_time: t(2025, 3, 9, 4, 30, 0),
                duration: 7200.0,
            },
            // DST fall-back (2025-11-02 is 25h in America/Los_Angeles)
            Span {
                start_time: t(2025, 11, 1, 22, 0, 0),
                end_time: t(2025, 11, 3, 4, 0, 0),
                duration: 111_600.0,
            },
            // Same-day spanning fall-back repeated hour
            Span {
                start_time: t(2025, 11, 2, 0, 30, 0),
                end_time: t(2025, 11, 2, 3, 30, 0),
                duration: 14_400.0,
            },
            // Straddling window boundaries in LA tz
            Span {
                start_time: t(2024, 12, 31, 20, 0, 0),
                end_time: t(2025, 1, 1, 2, 0, 0),
                duration: 21_600.0,
            },
            Span {
                start_time: t(2025, 12, 31, 22, 0, 0),
                end_time: t(2026, 1, 1, 2, 0, 0),
                duration: 14_400.0,
            },
        ];

        assert_equiv(start, end, tz, &spans);
    }

    #[test]
    fn generate_date_range_handles_normal_and_inverted_bounds() {
        let s = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let e = NaiveDate::from_ymd_opt(2025, 1, 5).unwrap();
        let range = generate_date_range(s, e);
        assert_eq!(range.len(), 5);
        assert_eq!(range.first(), Some(&s));
        assert_eq!(range.last(), Some(&e));
        assert!(generate_date_range(e, s).is_empty());
    }
}
