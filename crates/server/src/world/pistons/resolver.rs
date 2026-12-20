use std::sync::LazyLock;

use calcite_data::{Block, BlockState, Direction, PushReaction, RedstoneRule};

use super::super::Level;
use super::super::blocks::Pos;
use super::super::interaction::{is_true, within_border};

pub const MAX_PUSH_DEPTH: usize = 12;
const EXTENDED: &str = "extended";
const UNBREAKABLE: f32 = -1.0;

static SLIME: LazyLock<Block> = LazyLock::new(|| Block::from_name("minecraft:slime_block").expect("a vanilla block"));
static HONEY: LazyLock<Block> = LazyLock::new(|| Block::from_name("minecraft:honey_block").expect("a vanilla block"));

pub fn is_piston(state: BlockState) -> bool {
    state.block().redstone_rule() == RedstoneRule::Piston
}

pub fn is_pushable(
    level: &Level,
    state: BlockState,
    pos: Pos,
    direction: Direction,
    allow_destroyable: bool,
    connection: Direction,
) -> bool {
    let y = pos[1];
    if y < level.min_y() || y > level.max_y() || !within_border(&level.border, pos) {
        return false;
    }
    if state.is_air() {
        return true;
    }
    if direction == Direction::Down && y == level.min_y() || direction == Direction::Up && y == level.max_y() {
        return false;
    }
    if is_piston(state) {
        if is_true(state, EXTENDED) {
            return false;
        }
    } else {
        if state.block().destroy_time() == UNBREAKABLE {
            return false;
        }
        match state.block().push_reaction() {
            PushReaction::Immoveable => return false,
            PushReaction::Popped => return allow_destroyable,
            PushReaction::Push => return direction == connection,
            PushReaction::PushPull | PushReaction::IgnoreEntity => {}
        }
    }
    !state.has_block_entity()
}

fn is_sticky(state: BlockState) -> bool {
    state.block() == *SLIME || state.block() == *HONEY
}

fn stick_to_each_other(first: BlockState, second: BlockState) -> bool {
    let mixed = first.block() == *HONEY && second.block() == *SLIME || first.block() == *SLIME && second.block() == *HONEY;
    !mixed && (is_sticky(first) || is_sticky(second))
}

fn step(pos: Pos, direction: Direction, distance: i32) -> Pos {
    let [x, y, z] = pos;
    let [dx, dy, dz] = direction.offset();
    [x + dx * distance, y + dy * distance, z + dz * distance]
}

pub struct Resolver<'l> {
    level: &'l Level,
    piston: Pos,
    piston_direction: Direction,
    pub push_direction: Direction,
    start: Pos,
    extending: bool,
    pub to_push: Vec<Pos>,
    pub to_destroy: Vec<Pos>,
}

impl<'l> Resolver<'l> {
    pub fn new(level: &'l Level, piston: Pos, direction: Direction, extending: bool) -> Resolver<'l> {
        let (push_direction, start) = if extending {
            (direction, direction.relative(piston))
        } else {
            (direction.opposite(), step(piston, direction, 2))
        };
        Resolver {
            level,
            piston,
            piston_direction: direction,
            push_direction,
            start,
            extending,
            to_push: Vec::new(),
            to_destroy: Vec::new(),
        }
    }

    pub fn resolve(&mut self) -> bool {
        self.to_push.clear();
        self.to_destroy.clear();
        let state = self.level.block(self.start);
        if !is_pushable(self.level, state, self.start, self.push_direction, false, self.piston_direction) {
            if self.extending && state.block().push_reaction() == PushReaction::Popped {
                self.to_destroy.push(self.start);
                return true;
            }
            return false;
        }
        if !self.add_block_line(self.start, self.push_direction) {
            return false;
        }
        let mut index = 0;
        while index < self.to_push.len() {
            let pos = self.to_push[index];
            if is_sticky(self.level.block(pos)) && !self.add_branching_blocks(pos) {
                return false;
            }
            index += 1;
        }
        true
    }

    fn add_block_line(&mut self, start: Pos, direction: Direction) -> bool {
        let mut state = self.level.block(start);
        if state.is_air()
            || !is_pushable(self.level, state, start, self.push_direction, false, direction)
            || start == self.piston
            || self.to_push.contains(&start)
        {
            return true;
        }
        let mut count = 1;
        if count + self.to_push.len() > MAX_PUSH_DEPTH {
            return false;
        }
        let back = self.push_direction.opposite();
        while is_sticky(state) {
            let pos = step(start, back, count as i32);
            let previous = state;
            state = self.level.block(pos);
            if state.is_air()
                || !stick_to_each_other(previous, state)
                || !is_pushable(self.level, state, pos, self.push_direction, false, back)
                || pos == self.piston
            {
                break;
            }
            count += 1;
            if count + self.to_push.len() > MAX_PUSH_DEPTH {
                return false;
            }
        }
        let mut added = 0;
        for offset in (0..count).rev() {
            self.to_push.push(step(start, back, offset as i32));
            added += 1;
        }
        let mut distance = 1;
        loop {
            let pos = step(start, self.push_direction, distance);
            if let Some(collision) = self.to_push.iter().position(|&pushed| pushed == pos) {
                self.reorder_at_collision(added, collision);
                for index in 0..=collision + added {
                    let pushed = self.to_push[index];
                    if is_sticky(self.level.block(pushed)) && !self.add_branching_blocks(pushed) {
                        return false;
                    }
                }
                return true;
            }
            if !self.extending && pos == self.piston_direction.relative(self.piston) { return true; }
            let state = self.level.block(pos);
            if state.is_air() {
                return true;
            }
            if !is_pushable(self.level, state, pos, self.push_direction, true, self.push_direction) || pos == self.piston {
                return false;
            }
            if state.block().push_reaction() == PushReaction::Popped {
                self.to_destroy.push(pos);
                return true;
            }
            if self.to_push.len() >= MAX_PUSH_DEPTH {
                return false;
            }
            self.to_push.push(pos);
            added += 1;
            distance += 1;
        }
    }

    fn reorder_at_collision(&mut self, added: usize, collision: usize) {
        let length = self.to_push.len();
        let mut reordered = self.to_push[..collision].to_vec();
        reordered.extend_from_slice(&self.to_push[length - added..]);
        reordered.extend_from_slice(&self.to_push[collision..length - added]);
        self.to_push = reordered;
    }

    fn add_branching_blocks(&mut self, from: Pos) -> bool {
        let state = self.level.block(from);
        for direction in Direction::ALL {
            if direction.axis() == self.push_direction.axis() {
                continue;
            }
            let neighbor = direction.relative(from);
            if stick_to_each_other(self.level.block(neighbor), state) && !self.add_block_line(neighbor, direction) {
                return false;
            }
        }
        true
    }
}
