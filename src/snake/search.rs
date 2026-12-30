use std::collections::{HashMap, VecDeque};

use super::point::Point;
use super::types::{Grid, SNAKE_LEN, Snake};

const MARGIN: usize = 2;
const BODY_STATES: usize = 125;
pub(crate) const NO_PARENT: usize = usize::MAX;

pub(crate) struct SearchScratch {
    grid_width: usize,
    grid_height: usize,
    padded_width: usize,
    padded_height: usize,
    gen_stamp: Vec<u32>,
    best_cost: Vec<i32>,
    current_gen: u32,
    fallback: HashMap<Snake, i32>,
    grid_stamp: Vec<u32>,
    grid_gen: u32,
    cell_stamp: Vec<u32>,
    cell_best_cost: Vec<i32>,
    cell_gen: u32,
    trim_stamp: Vec<u32>,
    trim_count: Vec<u16>,
    trim_gen: u32,
    pub(crate) escape_q_near: VecDeque<(i32, usize)>,
    pub(crate) escape_q_far: VecDeque<(i32, usize)>,
    pub(crate) escape_nodes: Vec<(Snake, usize)>,
    pub(crate) bfs_nodes: Vec<(Snake, usize)>,
    pub(crate) bfs_queue: VecDeque<usize>,
    pub(crate) cell_nodes: Vec<(i32, i32, usize)>,
    pub(crate) cell_queue: VecDeque<(usize, u32)>,
    pub(crate) temp_grid: Grid,
}

impl SearchScratch {
    pub(crate) fn new(width: usize, height: usize) -> Self {
        let padded_w = width + MARGIN * 2;
        let padded_h = height + MARGIN * 2;
        let padded_cells = padded_w * padded_h;
        let total_states = padded_cells * BODY_STATES;
        let grid_cells = width * height;

        Self {
            grid_width: width,
            grid_height: height,
            padded_width: padded_w,
            padded_height: padded_h,
            gen_stamp: vec![0; total_states],
            best_cost: vec![0; total_states],
            current_gen: 0,
            fallback: HashMap::new(),
            grid_stamp: vec![0; grid_cells],
            grid_gen: 0,
            cell_stamp: vec![0; padded_cells],
            cell_best_cost: vec![0; padded_cells],
            cell_gen: 0,
            trim_stamp: vec![0; grid_cells],
            trim_count: vec![0; grid_cells],
            trim_gen: 0,
            escape_q_near: VecDeque::with_capacity(128),
            escape_q_far: VecDeque::with_capacity(128),
            escape_nodes: Vec::with_capacity(128),
            bfs_nodes: Vec::with_capacity(256),
            bfs_queue: VecDeque::with_capacity(256),
            cell_nodes: Vec::with_capacity(padded_cells),
            cell_queue: VecDeque::with_capacity(padded_cells),
            temp_grid: Grid::new(width, height),
        }
    }

    pub(crate) fn begin_search(&mut self) {
        self.current_gen = self.current_gen.wrapping_add(1);
        if self.current_gen == 0 {
            self.gen_stamp.fill(0);
            self.current_gen = 1;
        }
        self.fallback.clear();
    }

    #[inline]
    pub(crate) fn try_visit(&mut self, snake: Snake, cost: i32) -> bool {
        if let Some(idx) = self.state_index(snake) {
            if self.gen_stamp[idx] != self.current_gen || cost < self.best_cost[idx] {
                self.gen_stamp[idx] = self.current_gen;
                self.best_cost[idx] = cost;
                true
            } else {
                false
            }
        } else {
            match self.fallback.get_mut(&snake) {
                Some(prev) if cost >= *prev => false,
                Some(prev) => {
                    *prev = cost;
                    true
                }
                None => {
                    self.fallback.insert(snake, cost);
                    true
                }
            }
        }
    }

    #[inline]
    pub(crate) fn best_cost_of(&self, snake: Snake) -> Option<i32> {
        if let Some(idx) = self.state_index(snake) {
            (self.gen_stamp[idx] == self.current_gen).then_some(self.best_cost[idx])
        } else {
            self.fallback.get(&snake).copied()
        }
    }

    pub(crate) fn begin_grid_mark(&mut self) {
        self.grid_gen = self.grid_gen.wrapping_add(1);
        if self.grid_gen == 0 {
            self.grid_stamp.fill(0);
            self.grid_gen = 1;
        }
    }

    #[inline]
    pub(crate) fn mark_grid(&mut self, x: i32, y: i32) -> bool {
        if x >= 0 && y >= 0 && (x as usize) < self.grid_width && (y as usize) < self.grid_height {
            let idx = (x as usize) * self.grid_height + (y as usize);
            if self.grid_stamp[idx] == self.grid_gen {
                false
            } else {
                self.grid_stamp[idx] = self.grid_gen;
                true
            }
        } else {
            false
        }
    }

    #[inline]
    pub(crate) fn unmark_grid(&mut self, x: i32, y: i32) -> bool {
        if x >= 0 && y >= 0 && (x as usize) < self.grid_width && (y as usize) < self.grid_height {
            let idx = (x as usize) * self.grid_height + (y as usize);
            if self.grid_stamp[idx] == self.grid_gen {
                self.grid_stamp[idx] = 0;
                true
            } else {
                false
            }
        } else {
            false
        }
    }

    pub(crate) fn begin_cell_bfs(&mut self) {
        self.cell_gen = self.cell_gen.wrapping_add(1);
        if self.cell_gen == 0 {
            self.cell_stamp.fill(0);
            self.cell_gen = 1;
        }
        self.cell_nodes.clear();
        self.cell_queue.clear();
    }

    #[inline]
    pub(crate) fn visit_cell(&mut self, x: i32, y: i32) -> bool {
        let ox = x + MARGIN as i32;
        let oy = y + MARGIN as i32;
        if ox >= 0
            && oy >= 0
            && (ox as usize) < self.padded_width
            && (oy as usize) < self.padded_height
        {
            let idx = (ox as usize) * self.padded_height + (oy as usize);
            if self.cell_stamp[idx] == self.cell_gen {
                false
            } else {
                self.cell_stamp[idx] = self.cell_gen;
                true
            }
        } else {
            false
        }
    }

    #[inline]
    pub(crate) fn try_visit_cell(&mut self, x: i32, y: i32, cost: i32) -> bool {
        let ox = x + MARGIN as i32;
        let oy = y + MARGIN as i32;
        if ox >= 0
            && oy >= 0
            && (ox as usize) < self.padded_width
            && (oy as usize) < self.padded_height
        {
            let idx = (ox as usize) * self.padded_height + (oy as usize);
            if self.cell_stamp[idx] != self.cell_gen || cost < self.cell_best_cost[idx] {
                self.cell_stamp[idx] = self.cell_gen;
                self.cell_best_cost[idx] = cost;
                true
            } else {
                false
            }
        } else {
            false
        }
    }

    #[inline]
    pub(crate) fn best_cell_cost(&self, x: i32, y: i32) -> Option<i32> {
        let ox = x + MARGIN as i32;
        let oy = y + MARGIN as i32;
        if ox >= 0
            && oy >= 0
            && (ox as usize) < self.padded_width
            && (oy as usize) < self.padded_height
        {
            let idx = (ox as usize) * self.padded_height + (oy as usize);
            (self.cell_stamp[idx] == self.cell_gen).then_some(self.cell_best_cost[idx])
        } else {
            None
        }
    }

    pub(crate) fn begin_trim(&mut self) {
        self.trim_gen = self.trim_gen.wrapping_add(1);
        if self.trim_gen == 0 {
            self.trim_stamp.fill(0);
            self.trim_gen = 1;
        }
    }

    #[inline]
    pub(crate) fn inc_trim(&mut self, x: i32, y: i32) {
        if x >= 0 && y >= 0 && (x as usize) < self.grid_width && (y as usize) < self.grid_height {
            let idx = (x as usize) * self.grid_height + (y as usize);
            if self.trim_stamp[idx] != self.trim_gen {
                self.trim_stamp[idx] = self.trim_gen;
                self.trim_count[idx] = 1;
            } else {
                self.trim_count[idx] = self.trim_count[idx].saturating_add(1);
            }
        }
    }

    #[inline]
    pub(crate) fn trim_count_and_dec(&mut self, x: i32, y: i32) -> u16 {
        if x >= 0 && y >= 0 && (x as usize) < self.grid_width && (y as usize) < self.grid_height {
            let idx = (x as usize) * self.grid_height + (y as usize);
            if self.trim_stamp[idx] == self.trim_gen {
                let c = self.trim_count[idx];
                self.trim_count[idx] = c.saturating_sub(1);
                c
            } else {
                0
            }
        } else {
            0
        }
    }

    #[inline]
    fn state_index(&self, snake: Snake) -> Option<usize> {
        let margin = MARGIN as i32;
        let ox = snake.head_x() + margin;
        let oy = snake.head_y() + margin;
        let max_x = (self.grid_width + MARGIN * 2) as i32;
        let max_y = (self.grid_height + MARGIN * 2) as i32;

        if ox < 0 || oy < 0 || ox >= max_x || oy >= max_y {
            return None;
        }

        let mut body_code = 0usize;
        let mut mul = 1usize;
        for i in 1..SNAKE_LEN {
            let d = delta_code(Point::new(
                snake.cells[i].x - snake.cells[i - 1].x,
                snake.cells[i].y - snake.cells[i - 1].y,
            ))?;
            body_code += d * mul;
            mul *= 5;
        }

        let cell_idx = (ox as usize) * self.padded_height + (oy as usize);
        Some(cell_idx * BODY_STATES + body_code)
    }
}

#[inline]
const fn delta_code(d: Point) -> Option<usize> {
    match (d.x, d.y) {
        (0, 0) => Some(0),
        (1, 0) => Some(1),
        (-1, 0) => Some(2),
        (0, 1) => Some(3),
        (0, -1) => Some(4),
        _ => None,
    }
}
