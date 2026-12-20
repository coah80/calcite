use calcite_math::JavaFloat;
use calcite_physics::{Aabb, CollisionContext};

use calcite_plugins::{Location, smp_events::Portal};
use super::World;
use super::blocks::Pos;
use super::interaction::clamp_to_bounds;
use super::portal::{X, Z, portal_axis};
use super::portal_kind::{NETHER, OVERWORLD};
use super::rectangle::{FoundRectangle, largest_rectangle_around};
use crate::physics::{Dimensions, free_position};

const Y: usize = 1;
const MAX_PORTAL_SIZE: i32 = 21;
const QUARTER_TURN: f32 = 90.0;
const LARGE_ENTITY: f32 = 4.0;
const CENTER_MARGIN: f64 = 1.0e-6;

pub struct Traveler {
    pub position: [f64; 3],
    pub entry: Pos,
    pub size: Dimensions,
    pub spectator: bool,
    pub centers_forward: bool,
}

pub(crate) struct Site {
    pub level: usize,
    pub changes: Vec<(Pos, calcite_data::BlockState, u32)>,
    exit: FoundRectangle,
    ticket: Option<Pos>,
}

pub struct Exit {
    pub level: usize,
    pub position: [f64; 3],
    pub y_turn: f32,
    pub ticket: Option<Pos>,
}

impl World {
    pub(crate) fn nether_target(&self, from: Location, spectator: bool) -> Option<Portal> {
        let destination = if self.levels[from.world].name == NETHER { OVERWORLD } else { NETHER };
        let world = self.level_index(destination)?;
        let scale = self.levels[from.world].dimension_type.teleportation_scale(self.levels[world].dimension_type);
        let [x, y, z] = from.position;
        let position = clamp_to_bounds(&self.levels[world].border, [x * scale, y, z * scale]);
        let to = Location { world, position, rotation: from.rotation };
        Some(Portal { from, to, search: if destination == NETHER { 16 } else { 128 }, creation: 16, create: !spectator })
    }

    pub fn nether_exit(&mut self, from: usize, traveler: &Traveler) -> Option<Exit> {
        let origin = Location { world: from, position: traveler.position, rotation: [0.0; 2] };
        let target = self.nether_target(origin, traveler.spectator)?;
        let site = self.portal_site(from, traveler, &target, false)?;
        Some(self.finish_portal_exit(from, traveler, site))
    }

    pub(crate) fn portal_site(&mut self, from: usize, traveler: &Traveler, target: &Portal, capture: bool) -> Option<Site> {
        let to = target.to.world;
        let approximate = clamp_to_bounds(&self.levels.get(to)?.border, target.to.position).map(|value| value.floor() as i32);
        self.load_portal_search(to, approximate, target.search);
        let mut changes = Vec::new();
        let (exit, ticket) = match self.find_closest_portal_position(to, approximate, target.search) {
            Some(found) => {
                let state = self.levels[to].block(found);
                let axis = portal_axis(state).unwrap_or(X);
                let rectangle = self.reading_loaded(to, |world| {
                    let level = &world.levels[to];
                    largest_rectangle_around(found, (axis, MAX_PORTAL_SIZE), (Y, MAX_PORTAL_SIZE), |pos| level.block(pos) == state)
                });
                (rectangle, Some(found))
            }
            None if !target.create => return None,
            None => {
                let source_axis = portal_axis(self.levels[from].block(traveler.entry)).unwrap_or(X);
                let created = self.create_portal(to, approximate, source_axis, target.creation, |level, pos, state, flags| {
                    if capture { changes.push((pos, state, flags)); } else { level.set_block(pos, state, flags); }
                })?;
                (created, None)
            }
        };
        Some(Site { level: to, exit, ticket, changes })
    }

    pub(crate) fn finish_portal_exit(&mut self, from: usize, traveler: &Traveler, site: Site) -> Exit {
        let Site { level: to, exit, ticket, .. } = site;
        if ticket.is_none() { self.levels[to].update_light(); }
        let (axis, offset) = self.relative_portal_position(from, traveler);
        let (position, y_turn) = self.exit_position(to, &exit, axis, offset, traveler.size);
        Exit { level: to, position, y_turn, ticket }
    }

    fn relative_portal_position(&mut self, from: usize, traveler: &Traveler) -> (usize, [f64; 3]) {
        let state = self.levels[from].block(traveler.entry);
        let Some(axis) = portal_axis(state) else {
            return (X, [0.5, 0.0, 0.0]);
        };
        let area = self.reading_loaded(from, |world| {
            let level = &world.levels[from];
            largest_rectangle_around(traveler.entry, (axis, MAX_PORTAL_SIZE), (Y, MAX_PORTAL_SIZE), |pos| level.block(pos) == state)
        });
        let [right, up, forward] = relative_position(&area, axis, traveler.position, traveler.size);
        (axis, [right, up, if traveler.centers_forward { 0.0 } else { forward }])
    }

    fn exit_position(&self, to: usize, exit: &FoundRectangle, portal_axis_from: usize, offset: [f64; 3], size: Dimensions) -> ([f64; 3], f32) {
        let corner = exit.min_corner;
        let axis = portal_axis(self.levels[to].block(corner)).unwrap_or(X);
        let (width, height) = (f64::from(exit.axis1_size), f64::from(exit.axis2_size));
        let (entity_width, entity_height) = (f64::from(size.width), f64::from(size.height));
        let y_turn = if portal_axis_from == axis { 0.0 } else { QUARTER_TURN };
        let right = entity_width / 2.0 + (width - entity_width) * offset[0];
        let up = (height - entity_height) * offset[1];
        let forward = 0.5 + offset[2];
        let x_aligned = axis == X;
        let [x, y, z] = corner.map(f64::from);
        let target = [x + if x_aligned { right } else { forward }, y + up, z + if x_aligned { forward } else { right }];
        (self.collision_free_position(to, target, size), y_turn)
    }

    fn collision_free_position(&self, level: usize, bottom_center: [f64; 3], size: Dimensions) -> [f64; 3] {
        if size.width > LARGE_ENTITY || size.height > LARGE_ENTITY {
            return bottom_center;
        }
        let half_height = f64::from(size.height) / 2.0;
        let width = f64::from(size.width);
        let center = [bottom_center[0], bottom_center[1] + half_height, bottom_center[2]];
        let half = width / 2.0;
        let allowed = Aabb::new([center[0] - half, center[1], center[2] - half], [center[0] + half, center[1], center[2] + half])
            .expand_towards([0.0, 1.0, 0.0])
            .inflate([CENTER_MARGIN; 3]);
        let found = free_position(&self.levels[level], &CollisionContext::empty(), &allowed, center, [width, f64::from(size.height), width]);
        found.map_or(bottom_center, |[x, y, z]| [x, y - half_height, z])
    }
}


fn relative_position(area: &FoundRectangle, axis: usize, position: [f64; 3], size: Dimensions) -> [f64; 3] {
    let width = f64::from(area.axis1_size) - f64::from(size.width);
    let height = f64::from(area.axis2_size) - f64::from(size.height);
    let corner = area.min_corner.map(f64::from);
    let inverse_lerp = |value: f64, end: f64| (value / end).java_clamp(0.0, 1.0);
    let right = if width > 0.0 { inverse_lerp(position[axis] - (corner[axis] + f64::from(size.width) / 2.0), width) } else { 0.5 };
    let up = if height > 0.0 { inverse_lerp(position[Y] - corner[Y], height) } else { 0.0 };
    let forward_axis = if axis == X { Z } else { X };
    [right, up, position[forward_axis] - (corner[forward_axis] + 0.5)]
}
