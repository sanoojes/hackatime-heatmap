use axum::http::{HeaderMap, HeaderName, HeaderValue, header};
use chrono::Datelike;

use crate::CACHE_HEADER;

const SVG_CSP: HeaderValue =
    HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'");
const CROSS_ORIGIN_RESOURCE_POLICY: HeaderName =
    HeaderName::from_static("cross-origin-resource-policy");

pub fn build_headers(content_type: &str, vary_user_agent: bool) -> HeaderMap {
    let mut headers = HeaderMap::new();
    let content_type_value = HeaderValue::from_str(content_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    headers.insert(header::CONTENT_TYPE, content_type_value);
    headers.insert(header::CACHE_CONTROL, CACHE_HEADER);
    if vary_user_agent {
        headers.insert(header::VARY, HeaderValue::from_static("User-Agent"));
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        CROSS_ORIGIN_RESOURCE_POLICY,
        HeaderValue::from_static("cross-origin"),
    );

    if content_type == "image/svg+xml" {
        headers.insert(header::CONTENT_SECURITY_POLICY, SVG_CSP);
    }

    headers
}

fn format_day_suffix(day: u32) -> &'static str {
    match day % 10 {
        1 if day != 11 => "st",
        2 if day != 12 => "nd",
        3 if day != 13 => "rd",
        _ => "th",
    }
}

const FULL_MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

#[inline]
pub fn push_u32(out: &mut String, mut n: u32) {
    let mut buf = [0u8; 10];
    let mut i = buf.len();
    if n == 0 {
        out.push('0');
        return;
    }
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    // SAFETY: buf[i..] contains only ASCII digits '0'..='9'.
    let s = unsafe { std::str::from_utf8_unchecked(&buf[i..]) };
    out.push_str(s);
}

#[inline]
pub fn push_usize(out: &mut String, mut n: usize) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    if n == 0 {
        out.push('0');
        return;
    }
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    // SAFETY: buf[i..] contains only ASCII digits '0'..='9'.
    let s = unsafe { std::str::from_utf8_unchecked(&buf[i..]) };
    out.push_str(s);
}

#[inline]
fn write_human_time_xml(out: &mut String, seconds: u32) {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;
    if hours > 0 {
        push_u32(out, hours);
        out.push('h');
        if minutes != 0 {
            out.push(' ');
            push_u32(out, minutes);
            out.push('m');
        }
    } else if minutes > 0 {
        push_u32(out, minutes);
        out.push('m');
        if secs != 0 {
            out.push(' ');
            push_u32(out, secs);
            out.push('s');
        }
    } else {
        out.push_str("&lt;1m");
    }
}

#[inline]
pub fn write_cell_label_xml(out: &mut String, date: &chrono::NaiveDate, seconds: u32) {
    if seconds > 0 {
        write_human_time_xml(out, seconds);
        out.push_str(" on ");
    } else {
        out.push_str("No activity on ");
    }
    let month_idx = (date.month().saturating_sub(1) as usize).min(11);
    let day = date.day();
    out.push_str(FULL_MONTH_NAMES[month_idx]);
    out.push(' ');
    push_u32(out, day);
    out.push_str(format_day_suffix(day));
}

pub fn validate_ranges(ranges_str: &str) -> Result<[u32; 3], String> {
    let mut parts = ranges_str.split(',');
    let (Some(p0), Some(p1), Some(p2), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err("Invalid ranges parameter, must be three comma-separated integers".to_string());
    };

    let mut ranges = [0u32; 3];
    for (slot, part) in ranges.iter_mut().zip([p0, p1, p2]) {
        let value = part.trim().parse::<u32>().map_err(|_| {
            "Invalid ranges parameter, must be three comma-separated integers".to_string()
        })?;
        if value == 0 || value > 100 {
            return Err("Invalid ranges parameter, values must be within 1 and 100".to_string());
        }
        *slot = value;
    }

    if !(ranges[0] > ranges[1] && ranges[1] > ranges[2]) {
        return Err(
            "Invalid ranges parameter, must be three descending positive integers".to_string(),
        );
    }

    Ok(ranges)
}

#[inline(always)]
pub fn format_color(r: u8, g: u8, b: u8) -> String {
    if r.is_multiple_of(17) && g.is_multiple_of(17) && b.is_multiple_of(17) {
        format!("#{:x}{:x}{:x}", r / 17, g / 17, b / 17)
    } else {
        format!("#{:02x}{:02x}{:02x}", r, g, b)
    }
}
