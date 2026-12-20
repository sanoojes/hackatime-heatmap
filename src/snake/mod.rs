mod outside;
mod pathfinding;
mod point;
mod search;
mod solver;
mod svg;
mod tunnel;
mod types;

use chrono::{Datelike, NaiveDate};
use serde::Deserialize;

use self::solver::get_best_route;
pub(crate) use self::svg::{DrawOptions, create_snake_svg, validate_css_color};
use self::types::{Grid, default_snake};
use crate::DayBuckets;
use crate::palette::{level_index, resolve_theme_palettes};

const DEFAULT_ROWS: usize = 7;
const DEFAULT_COLS: usize = 53;

#[derive(Debug, Deserialize, PartialEq, Eq, Hash, Clone, utoipa::IntoParams)]
#[serde(default)]
#[into_params(parameter_in = Query)]
pub struct SnakeParams {
    /// Hackatime ID, username, or Slack ID.
    #[param(required = true)]
    pub id: Option<String>,
    /// IANA timezone identifier (for example `America/Los_Angeles`).
    pub timezone: String,
    /// Palette name: `dark`, `light`, `catppuccin_dark`, `catppuccin_light`, `auto`, or `catppuccin`.
    pub theme: String,
    /// Three descending percentage thresholds, for example `70,30,10`.
    pub ranges: String,
    /// Cell size in pixels, 1-50.
    #[param(minimum = 1, maximum = 50, default = 14)]
    pub cell_size: Option<u32>,
    /// Activity dot size in pixels, 1-40 (clamped to cell_size).
    #[param(minimum = 1, maximum = 40, default = 10)]
    pub dot_size: Option<u32>,
    /// Animation step duration in milliseconds, 20-1000.
    #[param(minimum = 20, maximum = 1000, default = 120)]
    pub speed: Option<u64>,
    /// Hex or named snake color, for example `#7c3aed`.
    pub snake_color: Option<String>,
    /// Calendar year (2010-2100), or `current`.
    pub year: Option<String>,
}

impl Default for SnakeParams {
    fn default() -> Self {
        Self {
            id: None,
            timezone: "Europe/London".to_string(),
            theme: "dark".to_string(),
            ranges: "70,30,10".to_string(),
            cell_size: None,
            dot_size: None,
            speed: None,
            snake_color: None,
            year: None,
        }
    }
}

#[must_use]
pub fn calculate_level(value: u32, max: u32, ranges: &[u32]) -> u8 {
    level_index(value, max, ranges) as u8
}

#[must_use]
pub fn generate_snake_animation_svg(
    all_dates: &[NaiveDate],
    day_buckets: &DayBuckets,
    ranges: &[u32],
    params: &SnakeParams,
) -> String {
    let max_duration = all_dates
        .iter()
        .map(|date| *day_buckets.get(date).unwrap_or(&0))
        .max()
        .unwrap_or(0);

    let start_offset = all_dates
        .first()
        .map_or(0, |d| d.weekday().num_days_from_sunday() as usize);
    let cols = (all_dates.len() + start_offset)
        .div_ceil(DEFAULT_ROWS)
        .max(DEFAULT_COLS);

    let mut grid = Grid::new(cols, DEFAULT_ROWS);

    for (i, date) in all_dates.iter().enumerate() {
        let slot = i + start_offset;
        let col = slot / DEFAULT_ROWS;
        let row = slot % DEFAULT_ROWS;
        if col < cols && row < DEFAULT_ROWS {
            let seconds = *day_buckets.get(date).unwrap_or(&0);
            let level = calculate_level(seconds, max_duration, ranges);
            grid.set_color(col, row, level);
        }
    }

    let initial_snake = default_snake();
    let mut solve_grid = grid.clone();
    let chain = get_best_route(&mut solve_grid, initial_snake);

    let (palette, dark_palette) = resolve_theme_palettes(&params.theme);

    let cell_size = (params.cell_size.unwrap_or(14) as f32).clamp(1.0, 50.0);
    let dot_size = params
        .dot_size
        .map_or(cell_size * 0.75, |d| (d as f32).clamp(0.5, cell_size));
    let step_duration_ms = params.speed.unwrap_or(120).clamp(20, 1000);

    let color_snake = params
        .snake_color
        .as_deref()
        .and_then(validate_css_color)
        .unwrap_or("#7c3aed")
        .to_string();

    let draw_options = DrawOptions {
        size_cell: cell_size,
        size_dot: dot_size,
        size_border_radius: 2.0,
        step_duration_ms,
        color_snake,
    };

    create_snake_svg(&grid, &chain, palette, dark_palette, &draw_options)
}