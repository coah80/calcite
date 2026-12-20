use calcite_data::damage_tags::{BYPASSES_INVULNERABILITY, IS_EXPLOSION};
use calcite_data::entity_data_ids::{ITEM_FRAME_DATA_ITEM, ITEM_FRAME_DATA_ROTATION};
use calcite_data::{Direction, GameEvent};
use calcite_items::{ItemStack, Patch};
use calcite_nbt::Tag;
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::{Cause, Hanging, attached_hurt, cause_of, coexists, collides_with_blocks, drop_position, from_3d, horizontal_index, of_size, set_direction_data, sound, turn_to, wall_center};
use crate::game::entities::Entities;
use crate::game::entities::data::INVISIBLE_FLAG;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::item::encoded;
use crate::game::entities::load_codecs::legacy_byte;
use crate::game::value_input::Input;
use crate::game::entities::mob::{Held, Interacted, Swing};
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;
use crate::physics::Aabb;
use crate::world::World;
use crate::world::frames::FrameSignal;
use crate::world::maps::{MapFrame, map_id};
use crate::world::redstone::is_diode;

pub const ITEM_FRAME: &str = "minecraft:item_frame";
pub const GLOW_ITEM_FRAME: &str = "minecraft:glow_item_frame";
const CEILING_DROP_OFFSET: f32 = -0.25;
const WALL_SHIFT: f64 = 0.46875;
const DEPTH: f64 = 0.0625;
const WIDTH: f64 = 0.75;
const MAP_WIDTH: f64 = 1.0;
const ROTATIONS: i32 = 8;
const QUARTER_TURN: i32 = 90;
const MAP_ID: &str = "minecraft:map_id";
const BLOCK_CHANGE: &str = "minecraft:block_change";

struct Sounds {
    add: &'static str,
    remove: &'static str,
    rotate: &'static str,
    broken: &'static str,
    place: &'static str,
    item: &'static str,
}

const PLAIN: Sounds = Sounds {
    add: "minecraft:entity.item_frame.add_item",
    remove: "minecraft:entity.item_frame.remove_item",
    rotate: "minecraft:entity.item_frame.rotate_item",
    broken: "minecraft:entity.item_frame.break",
    place: "minecraft:entity.item_frame.place",
    item: "minecraft:item_frame",
};

const GLOWING: Sounds = Sounds {
    add: "minecraft:entity.glow_item_frame.add_item",
    remove: "minecraft:entity.glow_item_frame.remove_item",
    rotate: "minecraft:entity.glow_item_frame.rotate_item",
    broken: "minecraft:entity.glow_item_frame.break",
    place: "minecraft:entity.glow_item_frame.place",
    item: "minecraft:glow_item_frame",
};

pub struct FrameState {
    pub hanging: Hanging,
    pub stack: ItemStack,
    pub fixed: bool,
    drop_chance: f32,
    glow: bool,
    pub load_sound: Option<[f64; 3]>,
}

pub struct FramedMap<'a> {
    pub map_id: i32,
    pub frame: MapFrame,
    pub stack: &'a ItemStack,
}

impl FrameState {
    pub fn new(glow: bool) -> FrameState {
        FrameState { hanging: Hanging::new(), stack: empty(), fixed: false, drop_chance: 1.0, glow, load_sound: None }
    }

    fn sounds(&self) -> &'static Sounds {
        if self.glow { &GLOWING } else { &PLAIN }
    }

    fn has_map(&self) -> bool {
        self.stack.component(MAP_ID).is_some()
    }
}

fn empty() -> ItemStack {
    ItemStack::new(0, 0, Patch::default())
}

fn frame(entity: &Entity) -> &FrameState {
    match &entity.behavior {
        Behavior::Frame(frame) => frame,
        _ => unreachable!("only item frames are framed"),
    }
}

fn frame_mut(entity: &mut Entity) -> &mut FrameState {
    match &mut entity.behavior {
        Behavior::Frame(frame) => frame,
        _ => unreachable!("only item frames are framed"),
    }
}

fn create_box(pos: [i32; 3], direction: Direction, has_map: bool) -> Aabb {
    let center = wall_center(pos, direction, WALL_SHIFT);
    let side = if has_map { MAP_WIDTH } else { WIDTH };
    of_size(center, [0, 1, 2].map(|axis| if direction.axis() == axis { DEPTH } else { side }))
}

pub fn bounding_box(frame: &FrameState) -> Aabb {
    create_box(frame.hanging.pos, frame.hanging.direction, frame.has_map())
}

pub(super) fn pop_box(frame: &FrameState) -> Aabb {
    create_box(frame.hanging.pos, frame.hanging.direction, false)
}

fn recalculate(entity: &mut Entity) {
    entity.body.position = bounding_box(frame(entity)).center();
}

pub fn place(entity: &mut Entity, pos: [i32; 3], direction: Direction) {
    frame_mut(entity).hanging.pos = pos;
    set_direction(entity, direction);
}

pub(super) fn set_direction(entity: &mut Entity, direction: Direction) {
    frame_mut(entity).hanging.direction = direction;
    set_direction_data(&mut entity.data, direction);
    turn_to(entity, direction);
    recalculate(entity);
}

pub fn snap(entity: &mut Entity) {
    frame_mut(entity).hanging.pos = entity.body.position.map(|value| value.floor() as i32);
    recalculate(entity);
}

pub fn survives(entity: &Entity, world: &World, level: usize, store: &Entities) -> bool {
    let frame = frame(entity);
    if frame.fixed {
        return true;
    }
    let pop = pop_box(frame);
    if collides_with_blocks(world, level, pop) {
        return false;
    }
    let direction = frame.hanging.direction;
    let state = world.block_state(level, direction.opposite().relative(frame.hanging.pos));
    let supported = state.is_solid() || direction.is_horizontal() && is_diode(state.block().redstone_rule());
    supported && coexists(store, entity.id, &pop, (None, direction))
}

pub fn add_item_sound(entity: &Entity) -> u32 {
    crate::game::sounds::sound_id(frame(entity).sounds().add)
}

pub fn placement_sound(entity: &Entity) -> Option<Effect> {
    sound(entity, frame(entity).sounds().place)
}

pub fn drop_item(entity: &mut Entity, cause: Cause, entity_drops: bool, causer: Option<u128>) -> Vec<Effect> {
    let mut effects: Vec<Effect> = sound(entity, frame(entity).sounds().broken).into_iter().collect();
    effects.extend(drop_contents(entity, cause, true, entity_drops));
    effects.push(changed(entity, causer));
    effects
}

fn changed(entity: &Entity, causer: Option<u128>) -> Effect {
    Effect::OwnerGameEvent(GameEvent::named(BLOCK_CHANGE), entity.body.position, causer)
}

fn drop_contents(entity: &mut Entity, cause: Cause, with_frame: bool, entity_drops: bool) -> Vec<Effect> {
    if frame(entity).fixed {
        return Vec::new();
    }
    let stack = frame(entity).stack.clone();
    let mut effects = set_item(entity, empty(), true);
    if !entity_drops {
        effects.extend(matches!(cause, Cause::Nothing).then(|| remove_framed_map(entity, &stack)).flatten());
        return effects;
    }
    if matches!(cause, Cause::Player { infinite: true }) {
        effects.extend(remove_framed_map(entity, &stack));
        return effects;
    }
    let direction = frame(entity).hanging.direction;
    let mut at = drop_position(entity, direction);
    if direction == Direction::Down {
        at[1] += f64::from(CEILING_DROP_OFFSET);
    }
    if with_frame {
        effects.push(Effect::DropAt(frame_item(entity), at));
    }
    if !stack.is_empty() {
        effects.extend(remove_framed_map(entity, &stack));
        if entity.random.next_float() < frame(entity).drop_chance {
            effects.push(Effect::DropAt(stack, at));
        }
    }
    effects
}

pub fn pick_result(entity: &Entity) -> ItemStack {
    let stack = &frame(entity).stack;
    if stack.is_empty() { frame_item(entity) } else { stack.clone() }
}

fn frame_item(entity: &Entity) -> ItemStack {
    entity.named_item(frame(entity).sounds().item)
}

pub(in crate::game) fn set_item(entity: &mut Entity, stack: ItemStack, update_neighbours: bool) -> Vec<Effect> {
    let stack = if stack.is_empty() { stack } else { stack.copy_with_count(1) };
    let present = !stack.is_empty();
    if present || !frame(entity).stack.is_empty() {
        entity.data.set(ITEM_FRAME_DATA_ITEM, EntityValue::Item(encoded(&stack)));
    }
    frame_mut(entity).stack = stack;
    recalculate(entity);
    let mut effects = Vec::new();
    if present {
        effects.extend(sound(entity, frame(entity).sounds().add));
    }
    if update_neighbours {
        effects.push(Effect::FrameChanged(frame(entity).hanging.pos));
    }
    effects
}

pub(in crate::game) fn rotation(entity: &Entity) -> i32 {
    entity.data.int(ITEM_FRAME_DATA_ROTATION)
}

pub(in crate::game) fn set_rotation(entity: &mut Entity, rotation: i32, update_neighbours: bool) -> Vec<Effect> {
    entity.data.set(ITEM_FRAME_DATA_ROTATION, EntityValue::Int(rotation % ROTATIONS));
    if update_neighbours { vec![Effect::FrameChanged(frame(entity).hanging.pos)] } else { Vec::new() }
}

pub fn interact(entity: &mut Entity, held: Option<&ItemStack>, player: u128) -> Interacted {
    let state = frame(entity);
    if state.fixed {
        return Interacted::pass();
    }
    if state.stack.is_empty() {
        let Some(held) = held.filter(|held| !held.is_empty() && !entity.removed) else {
            return Interacted::pass();
        };
        let mut effects = set_item(entity, held.clone(), true);
        effects.push(changed(entity, Some(player)));
        return Interacted { swing: Some(Swing::Predicted), held: Held::Consumed, effects };
    }
    let mut effects: Vec<Effect> = sound(entity, state.sounds().rotate).into_iter().collect();
    effects.extend(set_rotation(entity, rotation(entity) + 1, true));
    effects.push(changed(entity, Some(player)));
    Interacted { swing: Some(Swing::Predicted), held: Held::Kept, effects }
}

pub fn hurt(entity: &mut Entity, source: &DamageSource, (entity_drops, mob_griefing): (bool, bool)) -> Option<Vec<Effect>> {
    let invulnerable = entity.invulnerable_to_base(source);
    if frame(entity).fixed {
        let breaks = source.is(BYPASSES_INVULNERABILITY) || source.is_creative_player();
        return if breaks { attached_hurt(entity, source, invulnerable, (entity_drops, mob_griefing)) } else { None };
    }
    if invulnerable {
        return None;
    }
    if source.is(IS_EXPLOSION) || frame(entity).stack.is_empty() {
        return attached_hurt(entity, source, invulnerable, (entity_drops, mob_griefing));
    }
    let mut effects = drop_contents(entity, cause_of(source), false, entity_drops);
    effects.push(changed(entity, source.causing.as_ref().map(|causing| causing.uuid)));
    effects.extend(sound(entity, frame(entity).sounds().remove));
    Some(effects)
}

pub fn analog_output(entity: &Entity) -> i32 {
    if frame(entity).stack.is_empty() { 0 } else { rotation(entity) % ROTATIONS + 1 }
}

pub fn signal(entity: &Entity) -> Option<([i32; 3], FrameSignal)> {
    let Behavior::Frame(frame) = &entity.behavior else {
        return None;
    };
    if entity.removed {
        return None;
    }
    let signal = FrameSignal { id: entity.id, direction: frame.hanging.direction, output: analog_output(entity) };
    Some((frame.hanging.pos, signal))
}

pub fn framed_map(entity: &Entity) -> Option<FramedMap<'_>> {
    let Behavior::Frame(frame) = &entity.behavior else {
        return None;
    };
    let map_id = map_id(&frame.stack)?;
    let rotation = horizontal_index(frame.hanging.direction) * QUARTER_TURN;
    Some(FramedMap { map_id, frame: MapFrame { pos: frame.hanging.pos, rotation, entity_id: entity.id }, stack: &frame.stack })
}

fn remove_framed_map(entity: &Entity, stack: &ItemStack) -> Option<Effect> {
    map_id(stack).map(|id| Effect::RemovedFromFrame(id, frame(entity).hanging.pos))
}

pub fn is_empty(entity: &Entity) -> bool {
    frame(entity).stack.is_empty()
}

pub fn framed_stack(entity: &Entity) -> Option<ItemStack> {
    match &entity.behavior {
        Behavior::Frame(frame) => Some(frame.stack.clone()),
        _ => None,
    }
}

pub fn on_killed(entity: &Entity) -> Vec<Effect> {
    remove_framed_map(entity, &frame(entity).stack).into_iter().collect()
}

pub fn reloaded(entity: &Entity, previous: &ItemStack) -> Option<Effect> {
    let current = &frame(entity).stack;
    if previous.is_empty() || previous == current {
        return None;
    }
    remove_framed_map(entity, previous)
}

pub fn load(entity: &mut Entity, input: &mut Input) {
    let block = entity.body.position.map(|value| value.floor() as i32);
    frame_mut(entity).hanging.pos = block;
    recalculate(entity);
    super::load_block_pos(entity, input);
    let stack = input.read("Item", ItemStack::decode_reported).unwrap_or_else(empty);
    if !stack.is_empty() && !entity.silent() {
        frame_mut(entity).load_sound = Some(bounding_box_with(entity, &stack).center());
    }
    set_item(entity, stack, false);
    set_rotation(entity, i32::from(input.byte_or("ItemRotation", 0)), false);
    frame_mut(entity).drop_chance = input.float_or("ItemDropChance", 1.0);
    let facing = input.read("Facing", legacy_byte).unwrap_or(0);
    set_direction(entity, from_3d(i32::from(facing)));
    let invisible = input.boolean_or("Invisible", false);
    entity.data.set_flag(INVISIBLE_FLAG, invisible);
    frame_mut(entity).fixed = input.boolean_or("Fixed", false);
}

fn bounding_box_with(entity: &Entity, stack: &ItemStack) -> Aabb {
    let frame = frame(entity);
    create_box(frame.hanging.pos, frame.hanging.direction, stack.component(MAP_ID).is_some())
}

pub fn save(entity: &Entity, put: &mut dyn FnMut(&str, Tag)) {
    let frame = frame(entity);
    put("block_pos", Tag::IntArray(frame.hanging.pos.to_vec()));
    if !frame.stack.is_empty() {
        put("Item", frame.stack.encode());
    }
    put("ItemRotation", Tag::Byte(rotation(entity) as i8));
    put("ItemDropChance", Tag::Float(frame.drop_chance));
    put("Facing", Tag::Byte(frame.hanging.direction as i8));
    put("Invisible", Tag::Byte(i8::from(entity.data.flag(INVISIBLE_FLAG))));
    put("Fixed", Tag::Byte(i8::from(frame.fixed)));
}

pub fn movable(entity: &Entity) -> bool {
    !frame(entity).fixed
}
