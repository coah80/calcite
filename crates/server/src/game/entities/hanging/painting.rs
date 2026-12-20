use calcite_data::entity_data_ids::PAINTING_DATA_PAINTING_VARIANT_ID;
use calcite_data::{Direction, data_serializers, painting_size, tags};
use calcite_items::{ItemStack, Value};

use crate::game::entities::load_codecs::{identifier_of, legacy_byte};
use crate::game::value_input::Input;
use calcite_nbt::Tag;
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::{Hanging, can_be_placed, coexists, collides_with_blocks, drop_position, horizontal_index, is_supporting, of_size, set_direction_data, sound, face_sideways, wall_center};
use crate::game::entities::Entities;
use crate::game::entities::data::{SynchedData, holder_wire};
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::physics::Aabb;
use crate::world::{World, registry_entries, registry_id};

pub const PAINTING: &str = "minecraft:painting";
const VARIANTS: &str = "minecraft:painting_variant";
const PLACEABLE: &str = "minecraft:placeable";
const VARIANT_COMPONENT: &str = "minecraft:painting/variant";
const BREAK_SOUND: &str = "minecraft:entity.painting.break";
const PLACE_SOUND: &str = "minecraft:entity.painting.place";
const WALL_SHIFT: f64 = 0.46875;
const DEPTH: f64 = 0.0625;
const SUPPORT_SHIFT: f64 = -0.5;
const SUPPORT_MARGIN: f64 = 1.0e-7;
const HORIZONTAL: [Direction; 4] = [Direction::South, Direction::West, Direction::North, Direction::East];

pub struct PaintingState {
    pub hanging: Hanging,
    variant: usize,
}

impl PaintingState {
    pub fn new(data: &SynchedData) -> PaintingState {
        let variant = match data.get(PAINTING_DATA_PAINTING_VARIANT_ID) {
            EntityValue::Id(_, id) => (*id - 1).max(0) as usize,
            _ => 0,
        };
        PaintingState { hanging: Hanging::new(), variant }
    }
}

fn painting(entity: &Entity) -> &PaintingState {
    match &entity.behavior {
        Behavior::Painting(painting) => painting,
        _ => unreachable!("only paintings are painted"),
    }
}

fn painting_mut(entity: &mut Entity) -> &mut PaintingState {
    match &mut entity.behavior {
        Behavior::Painting(painting) => painting,
        _ => unreachable!("only paintings are painted"),
    }
}

pub fn implicit_components(entity: &Entity) -> Vec<(u16, Value)> {
    let variant = Tag::String(variant_key(painting(entity).variant).to_owned());
    crate::game::entities::loot_facts::component_value(VARIANT_COMPONENT, &variant).into_iter().collect()
}

fn variant_key(variant: usize) -> &'static str {
    registry_entries(VARIANTS).and_then(|variants| variants.get(variant).copied()).unwrap_or_default()
}

fn variant_id(name: &str) -> Option<usize> {
    let name = if name.contains(':') { name.to_owned() } else { format!("minecraft:{name}") };
    registry_id(VARIANTS, &name).map(|id| id as usize)
}

fn size(variant: usize) -> (i32, i32) {
    painting_size(variant_key(variant)).map_or((1, 1), |size| (size.width, size.height))
}

fn offset(size: i32) -> f64 {
    if size % 2 == 0 { 0.5 } else { 0.0 }
}

pub fn bounding_box(painting: &PaintingState) -> Aabb {
    let (pos, direction) = (painting.hanging.pos, painting.hanging.direction);
    let (width, height) = size(painting.variant);
    let wall = wall_center(pos, direction, WALL_SHIFT);
    let left = direction.counter_clockwise().offset();
    let horizontal = offset(width);
    let center = [0, 1, 2].map(|axis| wall[axis] + f64::from(left[axis]) * horizontal + if axis == 1 { offset(height) } else { 0.0 });
    let side = |axis: usize| if direction.axis() == axis { DEPTH } else { f64::from(width) };
    of_size(center, [side(0), f64::from(height), side(2)])
}

fn recalculate(entity: &mut Entity) {
    entity.body.position = bounding_box(painting(entity)).center();
}

fn set_variant(entity: &mut Entity, variant: usize) {
    painting_mut(entity).variant = variant;
    entity.data.set(PAINTING_DATA_PAINTING_VARIANT_ID, EntityValue::Id(variant_wire(entity), holder_wire(data_serializers::PAINTING_VARIANT, variant as i32)));
    recalculate(entity);
}

fn variant_wire(entity: &Entity) -> i32 {
    match entity.data.get(PAINTING_DATA_PAINTING_VARIANT_ID) {
        EntityValue::Id(wire, _) => *wire,
        _ => unreachable!("a painting's variant is a holder"),
    }
}

pub(super) fn set_direction(entity: &mut Entity, direction: Direction) {
    painting_mut(entity).hanging.direction = direction;
    set_direction_data(&mut entity.data, direction);
    face_sideways(entity, direction);
    recalculate(entity);
}

pub fn snap(entity: &mut Entity) {
    painting_mut(entity).hanging.pos = entity.body.position.map(|value| value.floor() as i32);
    recalculate(entity);
}

pub fn create(entity: &mut Entity, pos: [i32; 3], direction: Direction, (world, level): (&World, usize), store: &Entities) -> bool {
    painting_mut(entity).hanging.pos = pos;
    recalculate(entity);
    let placeable: Vec<usize> = tags().get(VARIANTS, PLACEABLE).unwrap_or_default().iter().map(|&id| id as usize).collect();
    if placeable.is_empty() {
        return false;
    }
    set_direction(entity, direction);
    let fitting: Vec<usize> = placeable
        .into_iter()
        .filter(|&variant| {
            set_variant(entity, variant);
            can_be_placed(entity, world, level, store)
        })
        .collect();
    let area = |variant: usize| {
        let (width, height) = size(variant);
        width * height
    };
    let largest = fitting.iter().map(|&variant| area(variant)).max().unwrap_or(0);
    let largest: Vec<usize> = fitting.into_iter().filter(|&variant| area(variant) >= largest).collect();
    if largest.is_empty() {
        return false;
    }
    let chosen = largest[entity.random.next_int_bounded(largest.len() as i32) as usize];
    set_variant(entity, chosen);
    set_direction(entity, direction);
    true
}

pub fn apply_stack(entity: &mut Entity, stack: &ItemStack) {
    let variant = match stack.component(VARIANT_COMPONENT) {
        Some(Value::Reference(id)) => Some(*id as usize),
        Some(Value::Named(name)) => variant_id(name),
        _ => None,
    };
    if let Some(variant) = variant {
        set_variant(entity, variant);
    }
}

pub fn survives(entity: &Entity, world: &World, level: usize, store: &Entities) -> bool {
    let area = bounding_box(painting(entity));
    if collides_with_blocks(world, level, area) {
        return false;
    }
    let direction = painting(entity).hanging.direction;
    let step = direction.offset().map(|axis| f64::from(axis) * SUPPORT_SHIFT);
    let support = area.moved(step).deflate(SUPPORT_MARGIN);
    let from = support.min.map(|value| value.floor() as i32);
    let to = support.max.map(|value| value.floor() as i32);
    for x in from[0]..=to[0] {
        for y in from[1]..=to[1] {
            for z in from[2]..=to[2] {
                if !is_supporting(world.block_state(level, [x, y, z])) {
                    return false;
                }
            }
        }
    }
    coexists(store, entity.id, &area, (Some(entity.kind), direction))
}

pub fn drop_item(entity: &Entity, infinite: bool, entity_drops: bool) -> Vec<Effect> {
    if !entity_drops {
        return Vec::new();
    }
    let mut effects: Vec<Effect> = sound(entity, BREAK_SOUND).into_iter().collect();
    if !infinite {
        effects.push(Effect::DropAt(entity.named_item(PAINTING), drop_position(entity, painting(entity).hanging.direction)));
    }
    effects
}

pub fn placement_sound(entity: &Entity) -> Option<Effect> {
    sound(entity, PLACE_SOUND)
}

pub fn load(entity: &mut Entity, input: &mut Input) {
    let facing = input.read("facing", legacy_byte).map_or(Direction::South, |value| HORIZONTAL[(i32::from(value) % 4).unsigned_abs() as usize]);
    painting_mut(entity).hanging.pos = entity.body.position.map(|value| value.floor() as i32);
    recalculate(entity);
    super::load_block_pos(entity, input);
    set_direction(entity, facing);
    let variant = input.read("variant", identifier_of).and_then(|name| variant_id(&name));
    if let Some(variant) = variant {
        set_variant(entity, variant);
    }
}

pub fn save(entity: &Entity, put: &mut dyn FnMut(&str, Tag)) {
    let painting = painting(entity);
    put("facing", Tag::Byte(horizontal_index(painting.hanging.direction) as i8));
    put("block_pos", Tag::IntArray(painting.hanging.pos.to_vec()));
    put("variant", Tag::String(variant_key(painting.variant).to_owned()));
}
