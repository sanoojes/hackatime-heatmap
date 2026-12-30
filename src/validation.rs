use chrono::{Datelike, NaiveDate};
use chrono_tz::Tz;

pub const MAX_ID_LEN: usize = 64;
pub const MAX_TIMEZONE_LEN: usize = 64;
pub const MAX_YEAR_LEN: usize = 16;
pub const MIN_YEAR: i32 = 2010;
pub const MAX_YEAR: i32 = 2100;
pub const MIN_HEATMAP_CELL_SIZE: usize = 1;
pub const MAX_HEATMAP_CELL_SIZE: usize = 50;
pub const MAX_PADDING: usize = 20;
pub const MAX_ROUNDING: u8 = 100;
pub const MIN_SNAKE_CELL_SIZE: u32 = 1;
pub const MAX_SNAKE_CELL_SIZE: u32 = 50;
pub const MIN_SNAKE_DOT_SIZE: u32 = 1;
pub const MAX_SNAKE_DOT_SIZE: u32 = 40;
pub const MIN_SNAKE_SPEED_MS: u64 = 20;
pub const MAX_SNAKE_SPEED_MS: u64 = 1000;

pub fn validate_id(id: &str) -> Result<&str, &'static str> {
    let valid_len = !id.is_empty() && id.len() <= MAX_ID_LEN;
    let valid_chars = id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    let valid_dots = !matches!(id, "." | "..");

    if valid_len && valid_chars && valid_dots {
        Ok(id)
    } else {
        Err("Invalid id parameter")
    }
}

pub fn validate_theme(theme: &str) -> Result<&str, &'static str> {
    match theme {
        "dark" | "light" | "catppuccin_dark" | "catppuccin_light" | "auto" | "catppuccin" => {
            Ok(theme)
        }
        _ => Err("Invalid theme parameter"),
    }
}

pub fn validate_timezone(timezone: &str) -> Result<Tz, &'static str> {
    if timezone.is_empty() || timezone.len() > MAX_TIMEZONE_LEN {
        return Err("Unsupported timezone");
    }

    timezone.parse::<Tz>().map_err(|_| "Unsupported timezone")
}

pub fn validate_heatmap_cell_size(cell_size: usize) -> Result<usize, &'static str> {
    if (MIN_HEATMAP_CELL_SIZE..=MAX_HEATMAP_CELL_SIZE).contains(&cell_size) {
        Ok(cell_size)
    } else {
        Err("Invalid cell_size parameter")
    }
}

pub fn validate_padding(padding: usize) -> Result<usize, &'static str> {
    if padding <= MAX_PADDING {
        Ok(padding)
    } else {
        Err("Invalid padding parameter")
    }
}

pub fn validate_rounding(rounding: u8) -> Result<u8, &'static str> {
    if rounding <= MAX_ROUNDING {
        Ok(rounding)
    } else {
        Err("Invalid rounding parameter")
    }
}

pub fn validate_snake_cell_size(cell_size: Option<u32>) -> Result<Option<u32>, &'static str> {
    match cell_size {
        Some(value) if (MIN_SNAKE_CELL_SIZE..=MAX_SNAKE_CELL_SIZE).contains(&value) => {
            Ok(Some(value))
        }
        Some(_) => Err("Invalid cell_size parameter"),
        None => Ok(None),
    }
}

pub fn validate_snake_dot_size(dot_size: Option<u32>) -> Result<Option<u32>, &'static str> {
    match dot_size {
        Some(value) if (MIN_SNAKE_DOT_SIZE..=MAX_SNAKE_DOT_SIZE).contains(&value) => {
            Ok(Some(value))
        }
        Some(_) => Err("Invalid dot_size parameter"),
        None => Ok(None),
    }
}

pub fn validate_speed(speed: Option<u64>) -> Result<Option<u64>, String> {
    match speed {
        Some(value) if (MIN_SNAKE_SPEED_MS..=MAX_SNAKE_SPEED_MS).contains(&value) => {
            Ok(Some(value))
        }
        Some(_) => Err(format!(
            "Invalid speed parameter, must be between {MIN_SNAKE_SPEED_MS} and {MAX_SNAKE_SPEED_MS}"
        )),
        None => Ok(None),
    }
}

pub fn validate_snake_color(color: &str) -> Result<String, &'static str> {
    crate::snake::validate_css_color(color)
        .map(str::to_ascii_lowercase)
        .ok_or("Invalid snake_color parameter")
}

pub fn parse_year_range(
    year_str: &str,
    current_year: i32,
) -> Result<(NaiveDate, NaiveDate), &'static str> {
    if year_str.is_empty() || year_str.len() > MAX_YEAR_LEN {
        return Err("Invalid year parameter");
    }

    let year = if year_str.eq_ignore_ascii_case("current") {
        current_year
    } else {
        year_str
            .parse::<i32>()
            .map_err(|_| "Invalid year parameter")?
    };

    if !(MIN_YEAR..=MAX_YEAR).contains(&year) {
        return Err("Invalid year parameter");
    }

    let jan_1 = NaiveDate::from_ymd_opt(year, 1, 1).ok_or("Invalid year parameter")?;
    let dec_31 = NaiveDate::from_ymd_opt(year, 12, 31).ok_or("Invalid year parameter")?;
    Ok((jan_1, dec_31))
}

pub fn resolve_date_range(
    year_str: Option<&str>,
    today: NaiveDate,
) -> Result<(NaiveDate, NaiveDate), &'static str> {
    match year_str {
        Some(year_str) => parse_year_range(year_str, today.year()),
        None => Ok((today - chrono::Duration::days(365), today)),
    }
}
