use std::cmp::Ordering;
use std::collections::HashMap;

use super::outside::Outside;
use super::point::{AROUND4, Point};
use super::search::{NO_PARENT, SearchScratch};
use super::types::{Grid, SNAKE_LEN, Snake};

const TARGET_COLOR_COST: i32 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TunnelPriority {
    pub less: u32,
    pub color: u32,
}

impl Ord for TunnelPriority {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.color == 0, other.color == 0) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => (u64::from(self.less) * u64::from(other.color))
                .cmp(&(u64::from(other.less) * u64::from(self.color))),
        }
    }
}

impl PartialOrd for TunnelPriority {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[inline]
fn pop_min_queue(
    q_near: &mut std::collections::VecDeque<(i32, usize)>,
    q_far: &mut std::collections::VecDeque<(i32, usize)>,
) -> Option<(i32, usize)> {
    match (q_near.front().copied(), q_far.front().copied()) {
        (Some((w1, _)), Some((w2, _))) => {
            if w1 <= w2 {
                q_near.pop_front()
            } else {
                q_far.pop_front()
            }
        }
        (Some(_), None) => q_near.pop_front(),
        (None, Some(_)) => q_far.pop_front(),
        (None, None) => None,
    }
}

enum CellEscapeResult {
    Found(Vec<Point>),
    Unreachable,
    BlockedByBody,
}

/// Fast 2D cell-level two-queue Dijkstra for escape paths.
/// Avoids expanding the 125 body-shape states per cell in the common case.
/// Returns `Unreachable` when no path exists even ignoring self-collision,
/// so callers never run the expensive 125-state search for enclosed cells.
fn get_snake_escape_path_cell(
    grid: &Grid,
    outside: &Outside,
    snake0: Snake,
    color: u8,
    scratch: &mut SearchScratch,
) -> CellEscapeResult {
    let head0 = snake0.head();
    if outside.is_outside(head0.x, head0.y) {
        return CellEscapeResult::Found(vec![head0]);
    }

    scratch.begin_cell_bfs();
    scratch.escape_q_near.clear();
    scratch.escape_q_far.clear();

    scratch.try_visit_cell(head0.x, head0.y, 0);
    scratch.cell_nodes.push((head0.x, head0.y, NO_PARENT));
    scratch.escape_q_near.push_back((0, 0));

    let same_start = snake0.cells.iter().all(|&c| c == head0);
    let mut blocked_by_body = false;

    while let Some((w, index)) =
        pop_min_queue(&mut scratch.escape_q_near, &mut scratch.escape_q_far)
    {
        let (cx, cy, _) = scratch.cell_nodes[index];
        if scratch.best_cell_cost(cx, cy) != Some(w) {
            continue;
        }

        if outside.is_outside(cx, cy) {
            let mut path = Vec::new();
            let mut curr = index;
            while curr != NO_PARENT {
                let (x, y, parent) = scratch.cell_nodes[curr];
                path.push(Point::new(x, y));
                curr = parent;
            }
            path.reverse();
            return CellEscapeResult::Found(path);
        }

        for a in AROUND4 {
            let nx = cx + a.x;
            let ny = cy + a.y;
            if !grid.is_inside_large(1, nx, ny) {
                continue;
            }

            // Avoid colliding with the initial body segments when starting from a stretched pose.
            if !same_start {
                let depth = (w % TARGET_COLOR_COST) as usize;
                let step = depth + 1;
                if step < SNAKE_LEN - 1 {
                    let last_occupied = SNAKE_LEN - 1 - step;
                    if snake0.cells[1..=last_occupied]
                        .iter()
                        .any(|c| c.x == nx && c.y == ny)
                    {
                        blocked_by_body = true;
                        continue;
                    }
                }
            }

            let c = grid.get_color_safe(nx, ny);
            if c <= color {
                let is_target_color = c == color;
                let next_w = w
                    + 1
                    + if is_target_color {
                        TARGET_COLOR_COST
                    } else {
                        0
                    };
                if scratch.try_visit_cell(nx, ny, next_w) {
                    let next_idx = scratch.cell_nodes.len();
                    scratch.cell_nodes.push((nx, ny, index));
                    if is_target_color {
                        scratch.escape_q_far.push_back((next_w, next_idx));
                    } else {
                        scratch.escape_q_near.push_back((next_w, next_idx));
                    }
                }
            }
        }
    }

    if blocked_by_body {
        CellEscapeResult::BlockedByBody
    } else {
        CellEscapeResult::Unreachable
    }
}

/// Exact two-queue Dijkstra for strictly two edge weights `{1, 1 + TARGET_COLOR_COST}`.
/// Both queues remain monotonically non-decreasing, so popping the smaller front
/// always yields the global minimum cost in O(1).
fn get_snake_escape_path(
    grid: &Grid,
    outside: &Outside,
    snake0: Snake,
    color: u8,
    scratch: &mut SearchScratch,
) -> Option<Vec<Point>> {
    match get_snake_escape_path_cell(grid, outside, snake0, color, scratch) {
        CellEscapeResult::Found(path) => return Some(path),
        CellEscapeResult::Unreachable => return None,
        CellEscapeResult::BlockedByBody => {}
    }

    scratch.begin_search();
    scratch.try_visit(snake0, 0);

    scratch.escape_nodes.clear();
    scratch.escape_q_near.clear();
    scratch.escape_q_far.clear();

    scratch.escape_nodes.push((snake0, NO_PARENT));
    scratch.escape_q_near.push_back((0, 0));

    while let Some((w, index)) =
        pop_min_queue(&mut scratch.escape_q_near, &mut scratch.escape_q_far)
    {
        let current_snake = scratch.escape_nodes[index].0;
        // Skip stale entries superseded by a cheaper path.
        if scratch.best_cost_of(current_snake) != Some(w) {
            continue;
        }

        let head = current_snake.head();
        if outside.is_outside(head.x, head.y) {
            let mut path = Vec::new();
            let mut curr = index;
            while curr != NO_PARENT {
                let (s, parent) = scratch.escape_nodes[curr];
                path.push(s.head());
                curr = parent;
            }
            path.reverse();
            return Some(path);
        }

        for a in AROUND4 {
            let nx = head.x + a.x;
            let ny = head.y + a.y;
            let c = grid.get_color_safe(nx, ny);

            if c <= color && !current_snake.will_self_collide(a.x, a.y) {
                let nsnake = current_snake.next(a.x, a.y);
                let is_target_color = c == color;
                let next_w = w
                    + 1
                    + if is_target_color {
                        TARGET_COLOR_COST
                    } else {
                        0
                    };
                if scratch.try_visit(nsnake, next_w) {
                    let next_idx = scratch.escape_nodes.len();
                    scratch.escape_nodes.push((nsnake, index));
                    if is_target_color {
                        scratch.escape_q_far.push_back((next_w, next_idx));
                    } else {
                        scratch.escape_q_near.push_back((next_w, next_idx));
                    }
                }
            }
        }
    }

    None
}

pub(crate) fn get_best_tunnel_with_scratch(
    grid: &Grid,
    outside: &Outside,
    x: i32,
    y: i32,
    color: u8,
    scratch: &mut SearchScratch,
) -> Option<Vec<Point>> {
    let target = Point::new(x, y);
    let snake0 = Snake::from_cells([target; SNAKE_LEN]);

    let mut one = get_snake_escape_path(grid, outside, snake0, color, scratch)?;
    let last = *one.last()?;
    let snake_i = Snake::from_cells(std::array::from_fn(|i| one.get(i).copied().unwrap_or(last)));

    // Swap out temp_grid to reuse its allocation without cloning.
    let mut grid_i = std::mem::replace(&mut scratch.temp_grid, Grid::new(0, 0));
    if grid_i.data.len() != grid.data.len() {
        grid_i = grid.clone();
    } else {
        grid_i.data.copy_from_slice(&grid.data);
    }
    for p in &one {
        grid_i.set_empty_safe(p.x, p.y);
    }

    let two_opt = get_snake_escape_path(&grid_i, outside, snake_i, color, scratch);
    scratch.temp_grid = grid_i;
    let two = two_opt?;

    if !one.is_empty() {
        one.remove(0);
    }
    one.reverse();
    one.extend(two);

    trim_tunnel_start(grid, &mut one);
    trim_tunnel_end_with_scratch(grid, &mut one, scratch);

    if one.is_empty() { None } else { Some(one) }
}

#[must_use]
pub fn get_tunnel_path(snake0: Snake, tunnel: &[Point]) -> Vec<Snake> {
    let mut chain = Vec::with_capacity(tunnel.len().saturating_sub(1));
    let mut snake = snake0;

    for point in tunnel.iter().skip(1) {
        let dx = point.x - snake.head_x();
        let dy = point.y - snake.head_y();
        snake = snake.next(dx, dy);
        chain.push(snake);
    }

    chain
}

pub fn trim_tunnel_start(grid: &Grid, tunnel: &mut Vec<Point>) {
    let first_non_empty = tunnel
        .iter()
        .position(|p| !grid.is_empty_safe(p.x, p.y))
        .unwrap_or(tunnel.len());
    if first_non_empty > 0 {
        tunnel.drain(0..first_non_empty);
    }
}

fn trim_tunnel_end_with_scratch(grid: &Grid, tunnel: &mut Vec<Point>, scratch: &mut SearchScratch) {
    scratch.begin_trim();
    for &p in tunnel.iter() {
        scratch.inc_trim(p.x, p.y);
    }

    while let Some(&p_val) = tunnel.last() {
        let is_empty = grid.is_empty_safe(p_val.x, p_val.y);
        let prev_count = scratch.trim_count_and_dec(p_val.x, p_val.y);
        if is_empty || prev_count > 1 {
            tunnel.pop();
        } else {
            break;
        }
    }
}

#[allow(dead_code)]
pub fn trim_tunnel_end(grid: &Grid, tunnel: &mut Vec<Point>) {
    let mut counts: HashMap<Point, usize> = HashMap::with_capacity(tunnel.len());
    for &p in tunnel.iter() {
        *counts.entry(p).or_insert(0) += 1;
    }

    while let Some(&p_val) = tunnel.last() {
        let is_empty = grid.is_empty_safe(p_val.x, p_val.y);
        let is_duplicate = counts.get(&p_val).copied().unwrap_or(0) > 1;

        if is_empty || is_duplicate {
            if let Some(c) = counts.get_mut(&p_val) {
                *c -= 1;
            }
            tunnel.pop();
        } else {
            break;
        }
    }
}

pub(crate) fn get_priority_with_scratch(
    grid: &Grid,
    color: u8,
    tunnel: &[Point],
    scratch: &mut SearchScratch,
) -> TunnelPriority {
    let mut n_color = 0u32;
    let mut n_less = 0u32;
    scratch.begin_grid_mark();

    for p in tunnel {
        let c = grid.get_color_safe(p.x, p.y);
        if c > 0 && scratch.mark_grid(p.x, p.y) {
            if c == color {
                n_color += 1;
            } else if c < color {
                n_less += u32::from(color - c);
            }
        }
    }

    TunnelPriority {
        less: n_less,
        color: n_color,
    }
}
