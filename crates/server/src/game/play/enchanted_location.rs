use crate::outbox::Outbox;
use calcite_data::{BlockState, EntityEffect, FloatProvider, LocationCondition, LocationPart, ParticleSpawn, PositionKind, PositionSource, SoundHolder, VelocitySource, enchantment_attributes};
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_protocol::play::{self, Particles, Sound};
use calcite_loot::{Enchanted, EntityParams};
use calcite_random::{LegacyRandom, RandomSource};


use super::PlayListener;
use super::body::Place;
use super::falling::PARTICLE_RANGE;
use super::scores::Scores;
use super::sight::Signal;
use super::wear::Wear;
use crate::game::enchanted_conditions::enchantment_condition;
use crate::game::enchanted_particle::particle_bytes;
use crate::game::sounds::{PLAYERS, holder_packet, range};
use crate::world::predicate_checks::EnchantedUse;
use crate::game::{Shared, send};
use crate::physics::Aabb;
use crate::world::interaction::has_tag;

const AFFECTING_OFFSET: f32 = 0.500_001;
const TICKS_PER_SECOND: f64 = 20.0;

pub struct Grounds<'a, 'b> {
    pub commands: &'a Outbox,
    pub shared: &'a mut Shared,
    pub scores: &'a mut Scores<'b>,
    pub obstacles: &'a [Aabb],
}

pub struct Active {
    slot: EquipmentSlot,
    enchantment: u32,
    effects: Vec<usize>,
}

#[derive(Default)]
pub struct Located {
    active: Vec<Active>,
    last_pos: Option<[i32; 3]>,
}

pub type LootCheck<'a> = &'a dyn Fn(&'static str, (i32, bool), &mut LegacyRandom) -> bool;

pub struct Stance<'a> {
    pub loot: LootCheck<'a>,
    pub on_ground: bool,
    pub flying: bool,
    pub in_vehicle: bool,
    pub below: &'a dyn Fn() -> Option<BlockState>,
    pub horizontal_speed_sqr: f64,
    pub tick: i32,
}

pub struct Applied {
    pub slot: EquipmentSlot,
    pub enchantment_level: i32,
    pub became_active: bool,
}

impl Located {
    pub fn last_pos(&self) -> Option<[i32; 3]> {
        self.last_pos
    }

    pub fn set_last_pos(&mut self, pos: [i32; 3]) {
        self.last_pos = Some(pos);
    }

    pub fn is_active(&self, slot: EquipmentSlot, enchantment: u32, effect: usize) -> bool {
        self.active.iter().any(|active| active.slot == slot && active.enchantment == enchantment && active.effects.contains(&effect))
    }

    pub fn activate(&mut self, slot: EquipmentSlot, enchantment: u32, effect: usize) {
        match self.active.iter_mut().find(|active| active.slot == slot && active.enchantment == enchantment) {
            Some(active) => active.effects.push(effect),
            None => self.active.push(Active { slot, enchantment, effects: vec![effect] }),
        }
    }

    pub fn deactivate(&mut self, slot: EquipmentSlot, enchantment: u32, effect: usize) -> bool {
        let Some(index) = self.active.iter().position(|active| active.slot == slot && active.enchantment == enchantment) else {
            return false;
        };
        let effects = &mut self.active[index].effects;
        let Some(at) = effects.iter().position(|&active| active == effect) else {
            return false;
        };
        effects.remove(at);
        if effects.is_empty() {
            self.active.remove(index);
        }
        true
    }

    pub fn take(&mut self, slot: EquipmentSlot, enchantment: u32) -> Vec<usize> {
        match self.active.iter().position(|active| active.slot == slot && active.enchantment == enchantment) {
            Some(index) => self.active.remove(index).effects,
            None => Vec::new(),
        }
    }
}

fn coordinate(source: &PositionSource, (position, center): (f64, f64), span: f32, random: &mut impl RandomSource) -> f64 {
    let base = match source.kind {
        PositionKind::EntityPosition => position,
        PositionKind::InBoundingBox => center + (random.next_double() - 0.5) * f64::from(span * source.scale),
    };
    base + f64::from(source.offset)
}

fn velocity(source: &VelocitySource, movement: f64, random: &mut impl RandomSource) -> f64 {
    movement * f64::from(source.movement_scale) + f64::from(source.base.sample(random))
}

pub fn loaded_block(place: &Place, pos: [i32; 3]) -> Option<BlockState> {
    place.world.is_loaded(place.level, pos).then(|| place.world.block_state(place.level, pos))
}

pub fn location_holds(condition: &LocationCondition, (enchantment_level, active): (i32, bool), stance: &Stance, random: &mut LegacyRandom) -> bool {
    match condition {
        LocationCondition::All(terms) => terms.iter().all(|term| location_holds(term, (enchantment_level, active), stance, random)),
        LocationCondition::Any(terms) => terms.iter().any(|term| location_holds(term, (enchantment_level, active), stance, random)),
        LocationCondition::Not(term) => !location_holds(term, (enchantment_level, active), stance, random),
        LocationCondition::Active(expected) => active == *expected,
        LocationCondition::Chance(chance) => random.next_float() < chance.calculate(enchantment_level),
        LocationCondition::OnGround(expected) => stance.on_ground == *expected,
        LocationCondition::Flying(expected) => stance.flying == *expected,
        LocationCondition::InVehicle => stance.in_vehicle,
        LocationCondition::AffectedBy(tag) => (stance.below)().is_some_and(|state| has_tag(state, tag)),
        LocationCondition::HorizontalSpeedAtLeast(min) => min * min <= stance.horizontal_speed_sqr,
        LocationCondition::EveryTicks(period) => stance.tick.wrapping_rem(*period) == 0,
        LocationCondition::Loot(json) => (stance.loot)(json, (enchantment_level, active), random),
    }
}

pub fn modifier_id(id: &str, slot: EquipmentSlot) -> String {
    format!("{id}/{}", slot.name())
}

pub fn enchanted_particles(spawn: &ParticleSpawn, ([x, y, z], [width, height], [dx, dy, dz]): ([f64; 3], [f32; 2], [f64; 3]), random: &mut impl RandomSource) -> ([f64; 3], Vec<u8>) {
    let at_x = coordinate(&spawn.horizontal, (x, x), width, random);
    let at_y = coordinate(&spawn.vertical, (y, y + f64::from(height / 2.0)), height, random);
    let at_z = coordinate(&spawn.horizontal, (z, z), width, random);
    let spread = [
        velocity(&spawn.horizontal_velocity, dx, random) as f32,
        velocity(&spawn.vertical_velocity, dy, random) as f32,
        velocity(&spawn.horizontal_velocity, dz, random) as f32,
    ];
    let speed = spawn.speed.sample(random);
    let particle = particle_bytes(spawn.particle);
    let position = [at_x, at_y, at_z];
    (position, play::level_particles(&Particles { particle, override_limiter: false, position, spread, speed: [speed; 3], randomization: 0, count: 0, always_show: false }))
}

impl PlayListener {
    fn holds(&self, requirement: &LocationCondition, activity: (i32, bool), shared: &mut Shared) -> bool {
        let mut random = shared.world.levels[self.level].random.clone();
        let place = Place { world: &shared.world, level: self.level, size: self.dimensions(shared) };
        let below = || loaded_block(&place, self.movement.body.on_pos_below(&place, AFFECTING_OFFSET));
        let loot = |json: &'static str, (level, active): (i32, bool), random: &mut LegacyRandom| {
            let this = EntityParams { this: self.loot_facts(shared), ..EntityParams::default() };
            let enchanted = EnchantedUse { enchantment: Enchanted { level, active: Some(active) }, state: None };
            enchantment_condition(json).is_some_and(|condition| shared.world.levels[self.level].enchanted_holds(condition, self.position(), &this, &enchanted, random))
        };
        let stance = self.stance(&below, &loot);
        let holds = location_holds(requirement, activity, &stance, &mut random);
        shared.world.levels[self.level].random = random;
        holds
    }

    fn stance<'a>(&self, below: &'a dyn Fn() -> Option<BlockState>, loot: LootCheck<'a>) -> Stance<'a> {
        let [x, _, z] = self.movement.known_movement().map(|axis| axis * TICKS_PER_SECOND);
        Stance {
            loot,
            on_ground: self.movement.body.on_ground,
            flying: self.entity_data.fall_flying() || self.abilities.flying(),
            in_vehicle: self.vehicle.is_some(),
            below,
            horizontal_speed_sqr: x * x + z * z,
            tick: self.timers.age as i32,
        }
    }

    pub fn wears_disk(&self) -> bool {
        self.equipped_stacks().iter().any(|(slot, stack)| {
            stack.enchantments_in(*slot).into_iter().any(|(enchantment, _)| {
                let effects = enchantment_attributes(enchantment).location_changed;
                effects.iter().flat_map(|effect| effect.parts).any(|part| matches!(part, LocationPart::Entity(EntityEffect::Disk(_))))
            })
        })
    }

    fn equipped_stacks(&self) -> Vec<(EquipmentSlot, ItemStack)> {
        EquipmentSlot::VALUES
            .into_iter()
            .filter_map(|slot| self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty()).map(|stack| (slot, stack.clone())))
            .collect()
    }

    pub(super) fn tick_enchantments(&mut self, grounds: &mut Grounds) {
        for (slot, stack) in self.equipped_stacks() {
            for (enchantment, enchantment_level) in stack.enchantments_in(slot) {
                for effect in enchantment_attributes(enchantment).tick {
                    if self.holds(&effect.requirement, (enchantment_level, false), grounds.shared) {
                        let applied = Applied { slot, enchantment_level, became_active: false };
                        self.apply_location_parts(effect.parts, &applied, grounds);
                    }
                }
            }
        }
    }

    pub(super) fn changed_block(&mut self, grounds: &mut Grounds) {
        if self.is_spectator() {
            return;
        }
        self.run_location_changed(grounds);
    }

    pub(in crate::game) fn run_location_changed(&mut self, grounds: &mut Grounds) {
        for (slot, stack) in self.equipped_stacks() {
            self.run_location_changed_in(slot, &stack, grounds);
        }
    }

    pub(super) fn track_block_position(&mut self, grounds: &mut Grounds) {
        let pos = self.movement.body.block_position();
        if self.located.last_pos != Some(pos) {
            self.located.last_pos = Some(pos);
            self.changed_block(grounds);
        }
    }

    pub(super) fn run_location_changed_in(&mut self, slot: EquipmentSlot, stack: &ItemStack, grounds: &mut Grounds) {
        for (enchantment, enchantment_level) in stack.enchantments_in(slot) {
            for effect in enchantment_attributes(enchantment).location_changed {
                let was_active = self.located.is_active(slot, enchantment, effect.key);
                if self.holds(&effect.requirement, (enchantment_level, was_active), grounds.shared) {
                    if !was_active {
                        self.located.activate(slot, enchantment, effect.key);
                    }
                    let applied = Applied { slot, enchantment_level, became_active: !was_active };
                    self.apply_location_parts(effect.parts, &applied, grounds);
                } else if self.located.deactivate(slot, enchantment, effect.key) {
                    self.deactivate_parts(effect.parts, slot);
                }
            }
        }
    }

    pub(super) fn relocate_equipment(&mut self, changed: &[(EquipmentSlot, Option<ItemStack>)], grounds: &mut Grounds) {
        for (slot, previous) in changed {
            if let Some(previous) = previous.as_ref().filter(|stack| !stack.is_empty()) {
                self.stop_location_effects_of(*slot, previous);
            }
        }
        for (slot, _) in changed {
            if let Some(current) = self.inventory.item_by_slot(*slot).filter(|stack| !stack.is_empty() && !stack.is_broken()).cloned() {
                self.run_location_changed_in(*slot, &current, grounds);
            }
        }
    }

    pub(in crate::game) fn stop_location_effects(&mut self) {
        for (slot, stack) in self.equipped_stacks() {
            self.stop_location_effects_of(slot, &stack);
        }
    }

    pub(super) fn stop_location_effects_of(&mut self, slot: EquipmentSlot, stack: &ItemStack) {
        for (enchantment, _) in stack.enchantments_in(slot) {
            let effects = enchantment_attributes(enchantment).location_changed;
            for index in self.located.take(slot, enchantment) {
                self.deactivate_parts(effects[index].parts, slot);
            }
        }
    }

    fn deactivate_parts(&mut self, parts: &[LocationPart], slot: EquipmentSlot) {
        for part in parts {
            if let LocationPart::Attribute(effect) = part {
                self.attributes.remove_modifier(effect.attribute, &modifier_id(effect.id, slot));
            }
        }
    }

    fn apply_location_parts(&mut self, parts: &'static [LocationPart], applied: &Applied, grounds: &mut Grounds) {
        for part in parts {
            match part {
                LocationPart::Attribute(effect) if applied.became_active => {
                    let amount = f64::from(effect.amount.calculate(applied.enchantment_level));
                    let id = modifier_id(effect.id, applied.slot);
                    self.attributes.replace_modifier(effect.attribute, &id, amount, effect.operation);
                }
                LocationPart::Attribute(_) => {}
                LocationPart::Entity(effect) => self.apply_located_effect(effect, applied, grounds),
            }
        }
    }

    fn apply_located_effect(&mut self, effect: &'static EntityEffect, applied: &Applied, grounds: &mut Grounds) {
        match effect {
            EntityEffect::ItemDamage(amount) => {
                let Grounds { commands, shared, scores, .. } = grounds;
                self.hurt_equipped(applied.slot, amount.calculate(applied.enchantment_level) as i32, &mut Wear { shared, commands, scores });
            }
            EntityEffect::Particles(spawn) => self.spawn_enchanted_particles(spawn, grounds),
            EntityEffect::Sound { sounds, volume, pitch } => self.play_enchanted_sound((sounds, *volume, *pitch), applied.enchantment_level, grounds),
            EntityEffect::Disk(disk) => self.replace_disk(disk, applied.enchantment_level, grounds),
            other => self.signal(Signal::Enchanted(other, applied.enchantment_level, applied.slot)),
        }
    }

    fn spawn_enchanted_particles(&mut self, spawn: &ParticleSpawn, grounds: &mut Grounds) {
        let size = self.dimensions(grounds.shared);
        let movement = self.movement.known_movement();
        let (position, packet) = enchanted_particles(spawn, (self.position(), [size.width, size.height], movement), &mut self.random);
        if self.movement.body.block_center_within(position, PARTICLE_RANGE) {
            send(grounds.commands, packet.clone());
        }
        self.signal(Signal::Particles { position, packet });
    }

    fn play_enchanted_sound(&mut self, (sounds, volume, pitch): (&[SoundHolder], FloatProvider, FloatProvider), enchantment_level: i32, grounds: &mut Grounds) {
        let index = (enchantment_level - 1).clamp(0, sounds.len() as i32 - 1) as usize;
        let volume = volume.sample(&mut self.random);
        let pitch = pitch.sample(&mut self.random);
        let seed = grounds.shared.world.levels[self.level].sound_seeds.borrow_mut().next_long();
        let sound = Sound { source: PLAYERS, position: self.position(), volume, pitch, seed };
        let (packet, fixed) = holder_packet(sounds[index], &sound);
        let reach = f64::from(fixed.unwrap_or_else(|| range(volume)));
        self.play_packet_at(packet, (sound.position, reach), false, grounds.commands);
    }
}
