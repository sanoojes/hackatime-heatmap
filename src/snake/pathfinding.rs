use std::cmp::Ordering;
use std::collections::BinaryHeap;

use super::point::{AROUND4, Point};
use super::search::{NO_PARENT, SearchScratch};
use super::tunnel::get_tunnel_path;
use super::types::{Grid, SNAKE_LEN, Snake};

#[inline]
fn hits_initial_body_at_step(snake0: Snake, nx: i32, ny: i32, step: u32) -> bool {
    let step = step as usize;
    if step >= SNAKE_LEN - 1 {
        return false;
    }
    let last_occupied = SNAKE_LEN - 1 - step;
    snake0.cells[1..=last_occupied]
        .iter()
        .any(|c| c.x == nx && c.y == ny)
}

fn reconstruct_snake_path(
    snake0: Snake,
    cell_nodes: &[(i32, i32, usize)],
    end_idx: usize,
) -> Vec<Snake> {
    let mut points = Vec::new();
    let mut curr = end_idx;
    while curr != NO_PARENT {
        let (x, y, parent) = cell_nodes[curr];
        if parent != NO_PARENT {
            points.push(Point::new(x, y));
        }
        curr = parent;
    }
    points.reverse();

    let mut path = Vec::with_capacity(points.len());
    let mut s = snake0;
    for p in points {
        let dx = p.x - s.head_x();
        let dy = p.y - s.head_y();
        debug_assert!(!s.will_self_collide(dx, dy));
        s = s.next(dx, dy);
        path.push(s);
    }
    path
}

fn get_path_to_tunnel_start_cell_bfs(
    grid: &Grid,
    snake0: Snake,
    target: Point,
    tunnel_tail: &[Point],
    scratch: &mut SearchScratch,
) -> Option<Vec<Snake>> {
    scratch.begin_cell_bfs();
    let head = snake0.head();
    scratch.visit_cell(head.x, head.y);
    scratch.cell_nodes.push((head.x, head.y, NO_PARENT));
    scratch.cell_queue.push_back((0, 0));

    while let Some((curr_idx, depth)) = scratch.cell_queue.pop_front() {
        let (cx, cy, _) = scratch.cell_nodes[curr_idx];
        let next_step = depth + 1;

        for a in AROUND4 {
            let nx = cx + a.x;
            let ny = cy + a.y;

            if hits_initial_body_at_step(snake0, nx, ny, next_step) {
                continue;
            }

            if nx == target.x && ny == target.y {
                let mut path = reconstruct_snake_path(snake0, &scratch.cell_nodes, curr_idx);
                let prev = path.last().copied().unwrap_or(snake0);
                if !prev.will_self_collide(a.x, a.y) {
                    let final_snake = prev.next(a.x, a.y);
                    if can_follow_prefix(final_snake, tunnel_tail) {
                        path.push(final_snake);
                        return Some(path);
                    }
                }
                continue;
            }

            if grid.is_inside_large(2, nx, ny)
                && grid.is_empty_safe(nx, ny)
                && scratch.visit_cell(nx, ny)
            {
                let next_idx = scratch.cell_nodes.len();
                scratch.cell_nodes.push((nx, ny, curr_idx));
                scratch.cell_queue.push_back((next_idx, next_step));
            }
        }
    }

    None
}

#[derive(Clone, Copy)]
struct AStarNode {
    snake: Snake,
    parent: Option<usize>,
}

#[derive(Eq, PartialEq)]
struct HeapEntry {
    f: i32,
    w: i32,
    index: usize,
}

impl Ord for HeapEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        other.f.cmp(&self.f).then_with(|| other.w.cmp(&self.w))
    }
}

impl PartialOrd for HeapEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn unwind_path(nodes: &[AStarNode], end_index: usize, final_snake: Option<Snake>) -> Vec<Snake> {
    let mut path = Vec::new();
    if let Some(s) = final_snake {
        path.push(s);
    }

    let mut curr = Some(end_index);
    while let Some(idx) = curr {
        if nodes[idx].parent.is_some() {
            path.push(nodes[idx].snake);
        }
        curr = nodes[idx].parent;
    }
    path.reverse();
    path
}

fn can_follow_prefix(mut snake: Snake, next_points: &[Point]) -> bool {
    for &p in next_points.iter().take(SNAKE_LEN - 1) {
        let dx = p.x - snake.head_x();
        let dy = p.y - snake.head_y();
        if dx.abs() + dy.abs() != 1 || snake.will_self_collide(dx, dy) {
            return false;
        }
        snake = snake.next(dx, dy);
    }
    true
}

pub(crate) fn get_path_to_tunnel_start(
    grid: &Grid,
    snake0: Snake,
    target: Point,
    tunnel_tail: &[Point],
    scratch: &mut SearchScratch,
) -> Option<Vec<Snake>> {
    if snake0.head() == target && can_follow_prefix(snake0, tunnel_tail) {
        return Some(Vec::new());
    }

    if let Some(path) =
        get_path_to_tunnel_start_cell_bfs(grid, snake0, target, tunnel_tail, scratch)
    {
        return Some(path);
    }

    scratch.begin_search();
    scratch.try_visit(snake0, 0);

    let mut nodes: Vec<AStarNode> = Vec::with_capacity(256);
    let mut open_set = BinaryHeap::with_capacity(256);

    let h0 = (snake0.head_x() - target.x).abs() + (snake0.head_y() - target.y).abs();
    nodes.push(AStarNode {
        snake: snake0,
        parent: None,
    });
    open_set.push(HeapEntry {
        f: h0,
        w: 0,
        index: 0,
    });

    while let Some(HeapEntry { w, index, .. }) = open_set.pop() {
        let current_snake = nodes[index].snake;
        if scratch.best_cost_of(current_snake) != Some(w) {
            continue;
        }

        let cx = current_snake.head_x();
        let cy = current_snake.head_y();

        for a in AROUND4 {
            let nx = cx + a.x;
            let ny = cy + a.y;

            if current_snake.will_self_collide(a.x, a.y) {
                continue;
            }

            if nx == target.x && ny == target.y {
                let final_snake = current_snake.next(a.x, a.y);
                // Ensure entry angle does not collide with the first tunnel steps.
                if can_follow_prefix(final_snake, tunnel_tail) {
                    return Some(unwind_path(&nodes, index, Some(final_snake)));
                }
                continue;
            }

            if grid.is_inside_large(2, nx, ny) && grid.is_empty_safe(nx, ny) {
                let nsnake = current_snake.next(a.x, a.y);
                let next_w = w + 1;
                if scratch.try_visit(nsnake, next_w) {
                    let h = (nx - target.x).abs() + (ny - target.y).abs();
                    let next_idx = nodes.len();
                    nodes.push(AStarNode {
                        snake: nsnake,
                        parent: Some(index),
                    });
                    open_set.push(HeapEntry {
                        f: next_w + h,
                        w: next_w,
                        index: next_idx,
                    });
                }
            }
        }
    }

    None
}

pub(crate) fn get_path_to_pose_with_scratch(
    snake0: Snake,
    target: Snake,
    grid: Option<&Grid>,
    scratch: &mut SearchScratch,
) -> Option<Vec<Snake>> {
    if snake0 == target {
        return Some(Vec::new());
    }

    let mut target_cells: [Point; SNAKE_LEN] = target.cells;
    target_cells.reverse();

    let snake_n = SNAKE_LEN as i32;
    let min_x = snake0.head_x().min(target.head_x()) - snake_n - 1;
    let max_x = snake0.head_x().max(target.head_x()) + snake_n + 1;
    let min_y = snake0.head_y().min(target.head_y()) - snake_n - 1;
    let max_y = snake0.head_y().max(target.head_y()) + snake_n + 1;

    let t0 = target_cells[0];
    let forbidden = &target_cells[1..];

    scratch.begin_search();
    scratch.try_visit(snake0, 0);

    let mut nodes: Vec<AStarNode> = Vec::with_capacity(256);
    let mut open_set = BinaryHeap::with_capacity(256);

    let h0 = (snake0.head_x() - t0.x).abs() + (snake0.head_y() - t0.y).abs();
    nodes.push(AStarNode {
        snake: snake0,
        parent: None,
    });
    open_set.push(HeapEntry {
        f: h0,
        w: 0,
        index: 0,
    });

    while let Some(HeapEntry { w, index, .. }) = open_set.pop() {
        let current_snake = nodes[index].snake;
        if scratch.best_cost_of(current_snake) != Some(w) {
            continue;
        }

        let head = current_snake.head();
        if head == t0 && can_follow_prefix(current_snake, forbidden) {
            let mut path = unwind_path(&nodes, index, None);
            path.extend(get_tunnel_path(current_snake, &target_cells));
            return Some(path);
        }

        for a in AROUND4 {
            let nx = head.x + a.x;
            let ny = head.y + a.y;

            let in_bounds = if let Some(g) = grid {
                g.is_inside_large(2, nx, ny) && g.is_empty_safe(nx, ny)
            } else {
                nx >= min_x && nx <= max_x && ny >= min_y && ny <= max_y
            };

            if in_bounds
                && !current_snake.will_self_collide(a.x, a.y)
                && !forbidden.iter().any(|p| p.x == nx && p.y == ny)
            {
                let nsnake = current_snake.next(a.x, a.y);
                let next_w = w + 1;
                if scratch.try_visit(nsnake, next_w) {
                    let h = (nx - t0.x).abs() + (ny - t0.y).abs();
                    let next_idx = nodes.len();
                    nodes.push(AStarNode {
                        snake: nsnake,
                        parent: Some(index),
                    });
                    open_set.push(HeapEntry {
                        f: next_w + h,
                        w: next_w,
                        index: next_idx,
                    });
                }
            }
        }
    }

    None
}
