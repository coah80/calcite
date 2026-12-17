use calcite_data::attribute_ids::KNOCKBACK_RESISTANCE;
use calcite_data::damage_tags::IS_PROJECTILE;
use calcite_items::{BlocksAttacks, EquipmentSlot, ItemStack};

use super::PlayListener;
use super::body::view_vector;
use super::held_sound::{HeldSound, held_sound};
use super::combat::{Arena, Culprit, DamageSource};
use super::sight::Signal;
use super::wear::Wear;
use super::item_use::cooldown_group;
use crate::game::entities::mob::throw_push;
use crate::game::send;

const BLOCK_VOLUME: f32 = 1.0;
const DISABLED_VOLUME: f32 = 0.8;
const PITCH_BASE: f32 = 0.8;
const PITCH_SPREAD: f32 = 0.4;
const BLOCKED_KNOCKBACK: f32 = 0.5;
const RAVAGER: &str = "minecraft:ravager";
const BOARS: [&str; 2] = ["minecraft:hoglin", "minecraft:zoglin"];
const NORMALIZE_EPSILON: f32 = 1.0e-5;

pub struct ShieldSound {
    pub sound: HeldSound,
    pub position: [f64; 3],
    pub volume: f32,
}

impl ShieldSound {
    pub fn pitch(random: f32) -> f32 {
        PITCH_BASE + random * PITCH_SPREAD
    }
}

pub struct Blocked {
    pub amount: f32,
    pub sound: Option<HeldSound>,
    pub broke: bool,
}

pub enum Rebound {
    Ravager(i32),
    Thrown(f64, [f64; 3]),
    Shoved([f64; 3]),
}

pub fn rebound(source: &DamageSource, damage: f32, blocked: f32) -> Option<Rebound> {
    if blocked <= 0.0 || source.is(IS_PROJECTILE) {
        return None;
    }
    let attacker: &Culprit = source.direct.as_ref().filter(|direct| direct.living())?;
    let kind = calcite_data::entity_types()[attacker.kind].name;
    if kind == RAVAGER {
        Some(Rebound::Ravager(attacker.entity_id))
    } else if BOARS.contains(&kind) {
        attacker.throws.map(|power| Rebound::Thrown(power, attacker.position))
    } else {
        (blocked < damage).then_some(Rebound::Shoved(attacker.position))
    }
}

pub fn zero_damage_blocked(source: &DamageSource, blocking: &BlocksAttacks, angle: f64) -> Option<Option<HeldSound>> {
    let blocks = source.knocks_back_at_zero_damage() && blocking.blocked_damage(source.kind as u32, 1.0, angle).is_some();
    blocks.then(|| blocking.block_sound.map(held_sound))
}

pub fn shove_from(attacker: [f64; 3], defender: [f64; 3]) -> (f64, f64, f64) {
    (f64::from(BLOCKED_KNOCKBACK), defender[0] - attacker[0], defender[2] - attacker[2])
}

pub fn angle_to(source: Option<[f64; 3]>, position: [f64; 3], head: f32) -> f64 {
    let Some(from) = source else {
        return f64::from(std::f32::consts::PI);
    };
    let view = view_vector(0.0, head);
    let (x, z) = (from[0] - position[0], from[2] - position[2]);
    let length = (x * x + z * z).sqrt();
    let (x, z) = if length < f64::from(NORMALIZE_EPSILON) { (0.0, 0.0) } else { (x / length, z / length) };
    calcite_math::acos(x * view[0] + z * view[2])
}

impl PlayListener {
    pub(super) fn disables_blocking(&self) -> f32 {
        let wields_active = !self.is_using_item() || self.used_item_hand() == EquipmentSlot::MainHand;
        match self.inventory.item_by_slot(EquipmentSlot::MainHand) {
            Some(weapon) if wields_active => weapon.disable_blocking_seconds(),
            _ => 0.0,
        }
    }

    fn blocking_item(&self,source:&DamageSource)->Option<(ItemStack,f64)>{
        let stack = self.item_blocking_with()?;
        let blocking = stack.attack_blocking()?;
        if blocking.bypassed_by(source.kind as u32) || source.direct.as_ref().is_some_and(|direct| direct.pierces) {
            return None;
        }
        let angle = angle_to(source.source_position(), self.movement.body.position, self.movement.body.head);
        Some((stack,angle))
    }

    pub(super) fn preview_blocking(&self,source:&DamageSource,damage:f32)->Option<f32>{
        let (stack,angle)=self.blocking_item(source)?;
        stack.attack_blocking()?.blocked_damage(source.kind as u32,damage,angle)
    }

    pub(super) fn apply_item_blocking(&mut self, source: &DamageSource, damage: f32, input:&super::HitInput, arena: &mut Arena) -> Option<Blocked> {
        let (stack,angle)=self.blocking_item(source)?;
        let blocking=stack.attack_blocking()?;
        if damage <= 0.0 {
            return zero_damage_blocked(source, &blocking, angle).map(|sound| Blocked { amount: 0.0, sound, broke: false });
        }
        let amount = blocking.blocked_damage(source.kind as u32, damage, angle).map(|blocked|{
            input.adjust_reduction(calcite_plugins::DamageModifier::Blocking,damage,blocked)
        }).filter(|&amount|amount>0.);
        let broke = self.hurt_blocking_item(&stack, &blocking, amount.unwrap_or(0.0), arena);
        let amount = amount?;
        match rebound(source, damage, amount) {
            Some(Rebound::Ravager(ravager)) => self.signal(Signal::BlockedMob(ravager)),
            Some(Rebound::Thrown(power, from)) => self.thrown_by(power, from, arena),
            Some(Rebound::Shoved(from)) => {
                let (power, x, z) = shove_from(from, self.movement.body.position);
                self.shove_by(power, (x, z));
            }
            None => {}
        }
        if !broke && !source.is(IS_PROJECTILE) && let Some(attacker) = source.direct.as_ref().filter(|direct| direct.living() && direct.disables_blocking > 0.0) {
            self.disable_blocking(&stack, &blocking, attacker.disables_blocking, arena);
        }
        Some(Blocked { amount, sound: blocking.block_sound.map(held_sound), broke })
    }

    fn thrown_by(&mut self, power: f64, from: [f64; 3], arena: &Arena) {
        let power = power - self.attributes.value(KNOCKBACK_RESISTANCE);
        let to = self.movement.body.position;
        let push = arena.shared.world.levels[self.level].random.draw_shared(|random| throw_push(random, power, from, to));
        if let Some(push) = push {
            self.push(push);
            self.combat.sync_velocity = true;
        }
    }

    pub(in crate::game) fn blocks_with_item(&mut self, source: &DamageSource, damage: f32, arena: &mut Arena) -> bool {
        self.apply_item_blocking(source,damage,&super::HitInput::Vanilla(damage),arena).is_some()
    }

    fn hurt_blocking_item(&mut self, stack: &ItemStack, blocking: &BlocksAttacks, amount: f32, arena: &mut Arena) -> bool {
        self.award_item_used(stack.item, arena.commands, arena.scores);
        let wear = blocking.item_damage(amount);
        if wear <= 0 {
            return false;
        }
        let hand = self.used_item_hand();
        self.hurt_equipped(hand, wear, &mut Wear { shared: arena.shared, commands: arena.commands, scores: &mut *arena.scores });
        self.inventory.item_by_slot(hand).is_none_or(ItemStack::is_empty)
    }

    fn disable_blocking(&mut self, stack: &ItemStack, blocking: &BlocksAttacks, seconds: f32, arena: &Arena) {
        let ticks = blocking.disable_ticks(seconds);
        if ticks <= 0 {
            return;
        }
        let packet = self.add_cooldown(cooldown_group(stack), ticks);
        send(arena.commands, packet);
        self.stop_using_item();
        if let Some(sound) = blocking.disabled_sound {
            self.play_shield_sound(held_sound(sound), DISABLED_VOLUME);
        }
    }

    pub(super) fn play_shield_sound(&mut self, sound: HeldSound, volume: f32) {
        let position = self.movement.body.position;
        self.signal(Signal::ShieldSound(ShieldSound { sound, position, volume }));
    }

    pub(super) fn on_blocked(&mut self, sound: Option<HeldSound>) {
        if let Some(sound) = sound {
            self.play_shield_sound(sound, BLOCK_VOLUME);
        }
    }
}
