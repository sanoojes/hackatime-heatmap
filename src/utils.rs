use axum::http::{HeaderMap, HeaderName, HeaderValue, header};
use chrono::Datelike;

use crate::CACHE_HEADER;
use crate::time::human_time;

const SVG_CSP: HeaderValue =
    HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'");
const HTML_CSP: HeaderValue =
    HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'");
const CROSS_ORIGIN_RESOURCE_POLICY: HeaderName =
    HeaderName::from_static("cross-origin-resource-policy");

pub fn build_headers(content_type: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    let content_type_value = HeaderValue::from_str(content_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    headers.insert(header::CONTENT_TYPE, content_type_value);
    headers.insert(header::CACHE_CONTROL, CACHE_HEADER);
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
    } else if content_type == "text/html" {
        headers.insert(header::CONTENT_SECURITY_POLICY, HTML_CSP);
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

pub fn format_cell_label(date: &chrono::NaiveDate, seconds: u32) -> String {
    let date_str = date.format("%B %-d").to_string();
    let suffix = format_day_suffix(date.day());

    if seconds > 0 {
        format!("{} on {}{}", human_time(seconds), date_str, suffix)
    } else {
        format!("No activity on {}{}", date_str, suffix)
    }
}

pub fn validate_ranges(ranges_str: &str) -> Result<[u32; 3], String> {
    let parts: Vec<&str> = ranges_str.split(',').collect();
    if parts.len() != 3 {
        return Err("Invalid ranges parameter, must be three comma-separated integers".to_string());
    }

    let mut ranges = [0u32; 3];
    for (slot, part) in ranges.iter_mut().zip(parts) {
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