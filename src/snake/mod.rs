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
pub const DEFAULT_SNAKE_CELL_SIZE: u32 = 14;
pub const DEFAULT_SNAKE_SPEED_MS: u64 = 120;
pub const DEFAULT_SNAKE_COLOR: &str = "#7c3aed";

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
            timezone: "UTC".to_string(),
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

impl SnakeParams {
    /// Canonicalize omitted defaults so equivalent requests share one cache key.
    pub fn canonicalize_defaults(&mut self) {
        let cell_size = self
            .cell_size
            .unwrap_or(DEFAULT_SNAKE_CELL_SIZE)
            .clamp(1, 50);
        self.cell_size = Some(cell_size);
        self.dot_size = self.dot_size.map(|d| d.min(cell_size));
        if self.dot_size.is_none() && (cell_size * 3).is_multiple_of(4) {
            self.dot_size = Some(cell_size * 3 / 4);
        }
        self.speed = Some(self.speed.unwrap_or(DEFAULT_SNAKE_SPEED_MS).clamp(20, 1000));
        self.snake_color = Some(
            self.snake_color
                .as_deref()
                .map(str::to_ascii_lowercase)
                .unwrap_or_else(|| DEFAULT_SNAKE_COLOR.to_string()),
        );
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

    let cell_size = (params.cell_size.unwrap_or(DEFAULT_SNAKE_CELL_SIZE) as f32).clamp(1.0, 50.0);
    let dot_size = params
        .dot_size
        .map_or(cell_size * 0.75, |d| (d as f32).clamp(0.5, cell_size));
    let step_duration_ms = params
        .speed
        .unwrap_or(DEFAULT_SNAKE_SPEED_MS)
        .clamp(20, 1000);

    let color_snake = params
        .snake_color
        .as_deref()
        .and_then(validate_css_color)
        .unwrap_or(DEFAULT_SNAKE_COLOR)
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

#[cfg(test)]
mod tests {
    use super::outside::Outside;
    use super::point::Point;
    use super::search::SearchScratch;
    use super::solver::get_best_route;
    use super::svg::{DrawOptions, create_snake_svg};
    use super::tunnel::{get_best_tunnel_with_scratch, trim_tunnel_end};
    use super::types::{Grid, SNAKE_LEN, Snake, default_snake};
    use crate::palette::resolve_theme_palettes;

    #[test]
    fn trim_tunnel_end_removes_empty_and_duplicate_tail() {
        let mut grid = Grid::new(5, 5);
        grid.set_color(1, 1, 2);
        grid.set_color(2, 1, 2);
        grid.set_color(3, 1, 2);

        let mut tunnel = vec![
            Point::new(1, 1),
            Point::new(2, 1),
            Point::new(3, 1),
            Point::new(1, 1), // duplicate
            Point::new(4, 1), // empty
        ];
        trim_tunnel_end(&grid, &mut tunnel);
        assert_eq!(
            tunnel,
            vec![Point::new(1, 1), Point::new(2, 1), Point::new(3, 1)]
        );
    }

    #[test]
    fn enclosed_cell_returns_no_escape_tunnel() {
        let mut grid = Grid::new(5, 5);
        for x in 0..5 {
            for y in 0..5 {
                let is_border = x == 0 || x == 4 || y == 0 || y == 4;
                grid.set_color(x, y, if is_border { 4 } else { 1 });
            }
        }
        let outside = Outside::new(&grid, 0);
        let mut scratch = SearchScratch::new(grid.width, grid.height);
        assert!(get_best_tunnel_with_scratch(&grid, &outside, 2, 2, 3, &mut scratch).is_none());
    }

    #[test]
    fn shared_keyframes_used_for_closed_loop_and_no_redundant_dot_zero() {
        let mut grid = Grid::new(10, 7);
        grid.set_color(2, 2, 2);
        grid.set_color(3, 2, 3);
        grid.set_color(2, 3, 4);

        let initial = default_snake();
        let mut solve_grid = grid.clone();
        let chain = get_best_route(&mut solve_grid, initial);

        assert_eq!(chain.first(), chain.last());
        for w in chain.windows(2) {
            let dx = w[1].head_x() - w[0].head_x();
            let dy = w[1].head_y() - w[0].head_y();
            assert_eq!(dx.abs() + dy.abs(), 1);
            assert!(!w[0].will_self_collide(dx, dy));
        }

        let (palette, dark) = resolve_theme_palettes("dark");
        let svg = create_snake_svg(&grid, &chain, palette, dark, &DrawOptions::default());

        assert!(svg.contains("@keyframes s0{"));
        for part in 1..SNAKE_LEN {
            assert!(!svg.contains(&format!("@keyframes s{part}{{")));
            assert!(svg.contains(&format!(".s.s{part}{{")));
            assert!(svg.contains("animation-name:s0;animation-delay:-"));
        }
        assert!(!svg.contains(".0px"));
    }

    #[test]
    fn open_loop_falls_back_to_individual_snake_keyframes() {
        let grid = Grid::new(6, 6);
        let s0 = Snake::from_cells([
            Point::new(0, 0),
            Point::new(1, 0),
            Point::new(2, 0),
            Point::new(3, 0),
        ]);
        let s1 = s0.next(0, 1);
        let s2 = s1.next(0, 1);
        let (palette, dark) = resolve_theme_palettes("dark");
        let svg = create_snake_svg(&grid, &[s0, s1, s2], palette, dark, &DrawOptions::default());
        for part in 0..SNAKE_LEN {
            assert!(svg.contains(&format!("@keyframes s{part}{{")));
        }
    }
}
