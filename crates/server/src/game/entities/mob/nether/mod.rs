pub mod blaze;
mod brute;
mod brute_brain;
mod brute_view;
mod fireball;
mod ghast;
mod hoglin;
mod hoglin_brain;
mod hoglin_view;
mod piglin;
mod piglin_brain;
mod piglin_items;
mod piglin_view;
mod strider;
mod strider_spawn;

use calcite_items::EquipmentSlot;

use super::ageable::Animal;
use super::view::MobCtx;
use super::voice::Voice;
use super::{MobKind, MobState};
use crate::game::entities::Entities;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;
use crate::game::play::body::{Physique, Place};
use crate::game::play::body::StepSound;
use crate::game::entities::data::SynchedData;
use crate::game::play::attributes::Attributes;
use crate::game::spawning::SpawnView;
use crate::physics::Dimensions;
use crate::world::World;
pub use blaze::Blaze;
pub use brute::{
    Brute, finalize as finalize_brute, is_brute, wants_to_pick_up as brute_wants_to_pick_up,
};
pub use brute_brain::make_brute_brain;
pub use brute_view::{after_brute_brain, seeing as brute_seeing};
pub use fireball::Fireball;
pub use ghast::Ghast;
pub use hoglin::{throw_push, throw_power, is_hoglin, pacified as pacified_hoglin, Hoglin, Tusks, Zoglin, finalize as finalize_boar, follow_age as follow_boar_age};
pub use hoglin_brain::{make_hoglin_brain, make_zoglin_brain};
pub use hoglin_view::{after_hoglin_brain, after_zoglin_brain, ambient_voice, hurt_target};
pub use piglin::{BARTERING_TABLE, Piglin, can_replace as piglin_can_replace, is_safe_armor as piglin_safe_armor, seat as piglin_seat};
pub use piglin_brain::make_piglin_brain;
pub use piglin_items::{
    pickup_count as piglin_pickup_count,
    drop_inventory as drop_piglin_inventory, finalize as finalize_piglin,
    interact as piglin_interact, is_piglin, pick_up as piglin_pick_up,
    wants_to_pick_up as piglin_wants_to_pick_up,
};
pub use piglin_view::{
    after_piglin_brain, holds_non_melee_weapon as piglin_holds_non_melee_weapon, swing_off_hand as piglin_swing_off_hand, throw_leftover as piglin_throw_leftover, ranged_range as piglin_ranged_range,
    seeing as piglin_seeing, wants_item as piglin_wants_item,
};
pub use strider::{BOOST_SLOT, Strider, accepts_passenger, eat_sound, float, is_ghast, is_strider};
pub use strider_spawn::{dismount_location as strider_dismount_location, finalize as finalize_strider};

const NEUTRAL: i32 = 6;

pub enum Nether {
    Strider(Strider),
    Blaze(Blaze),
    Ghast(Ghast),
    Hoglin(Hoglin),
    Zoglin(Zoglin),
    Piglin(Piglin),
    Brute(Brute),
}

pub enum NetherCtx<'a> {
    Blaze(&'a mut Blaze),
    Ghast(&'a mut Ghast),
    ZombifiedPiglin(&'a mut super::zombified_piglin::Alarm),
    Boar { tusks: &'a mut Tusks, overworld: Option<&'a mut i32> },
    Piglin(&'a mut Piglin),
    Brute(&'a mut Brute),
}

impl Nether {
    pub fn create(name: &str) -> Option<Nether> {
        match name {
            strider::STRIDER => Some(Nether::Strider(Strider::default())),
            blaze::BLAZE => Some(Nether::Blaze(Blaze::default())),
            ghast::GHAST => Some(Nether::Ghast(Ghast::default())),
            hoglin::HOGLIN => Some(Nether::Hoglin(Hoglin::default())),
            hoglin::ZOGLIN => Some(Nether::Zoglin(Zoglin::default())),
            piglin::PIGLIN => Some(Nether::Piglin(Piglin::default())),
            brute::PIGLIN_BRUTE => Some(Nether::Brute(Brute::default())),
            _ => None,
        }
    }

    pub fn class_name(&self) -> &'static str {
        match self {
            Nether::Strider(_) => strider::CLASS_NAME,
            Nether::Blaze(_) => blaze::CLASS_NAME,
            Nether::Ghast(_) => ghast::CLASS_NAME,
            Nether::Hoglin(_) => hoglin::HOGLIN_CLASS,
            Nether::Zoglin(_) => hoglin::ZOGLIN_CLASS,
            Nether::Piglin(_) => piglin::CLASS_NAME,
            Nether::Brute(_) => brute::CLASS_NAME,
        }
    }

    pub fn animal(&self) -> Option<&Animal> {
        match self {
            Nether::Strider(strider) => Some(&strider.animal),
            Nether::Hoglin(hoglin) => Some(&hoglin.animal),
            Nether::Blaze(_) | Nether::Ghast(_) | Nether::Zoglin(_) | Nether::Piglin(_) | Nether::Brute(_) => None,
        }
    }

    pub fn animal_mut(&mut self) -> Option<&mut Animal> {
        self.split().0
    }

    pub fn split(&mut self) -> (Option<&mut Animal>, Option<NetherCtx<'_>>) {
        match self {
            Nether::Strider(strider) => (Some(&mut strider.animal), None),
            Nether::Blaze(blaze) => (None, Some(NetherCtx::Blaze(blaze))),
            Nether::Ghast(ghast) => (None, Some(NetherCtx::Ghast(ghast))),
            Nether::Hoglin(Hoglin { animal, tusks, time_in_overworld, .. }) => (Some(animal), Some(NetherCtx::Boar { tusks, overworld: Some(time_in_overworld) })),
            Nether::Zoglin(Zoglin { tusks, .. }) => (None, Some(NetherCtx::Boar { tusks, overworld: None })),
            Nether::Piglin(piglin) => (None, Some(NetherCtx::Piglin(piglin))),
            Nether::Brute(brute) => (None, Some(NetherCtx::Brute(brute))),
        }
    }

    pub fn experience(&self) -> Option<i32> {
        match self {
            Nether::Strider(_) | Nether::Hoglin(_) | Nether::Piglin(_) => None,
            Nether::Brute(_) => Some(brute::EXPERIENCE),
            Nether::Blaze(_) => Some(blaze::EXPERIENCE),
            Nether::Ghast(_) => Some(ghast::EXPERIENCE),
            Nether::Zoglin(_) => Some(hoglin::EXPERIENCE),
        }
    }

    pub fn fixed_experience(&self) -> Option<i32> {
        match self {
            Nether::Hoglin(hoglin) => Some(hoglin.experience()),
            Nether::Piglin(_) => Some(piglin::EXPERIENCE),
            _ => None,
        }
    }

    pub fn always_drops_experience(&self) -> bool {
        matches!(self, Nether::Hoglin(_))
    }

    pub fn monster(&self) -> bool {
        match self {
            Nether::Strider(_) | Nether::Ghast(_) | Nether::Hoglin(_) => false,
            Nether::Blaze(_) | Nether::Zoglin(_) | Nether::Piglin(_) | Nether::Brute(_) => true,
        }
    }

    pub fn enemy(&self) -> bool {
        !matches!(self, Nether::Strider(_))
    }

    pub fn baby(&self) -> Option<bool> {
        match self {
            Nether::Zoglin(zoglin) => Some(zoglin.baby),
            Nether::Piglin(piglin) => Some(piglin.baby),
            _ => None,
        }
    }

    pub fn removed_when_far_away(&self) -> bool {
        self.enemy()
    }

    pub fn always_bright(&self) -> bool {
        matches!(self, Nether::Blaze(_))
    }

    pub fn ambient_interval(&self) -> i32 {
        match self {
            Nether::Strider(_) | Nether::Hoglin(_) => super::ANIMAL_AMBIENT_INTERVAL,
            Nether::Blaze(_) | Nether::Ghast(_) | Nether::Zoglin(_) | Nether::Piglin(_) | Nether::Brute(_) => super::MOB_AMBIENT_INTERVAL,
        }
    }

    pub fn sound_source(&self) -> i32 {
        if self.enemy() { super::monster::HOSTILE } else { NEUTRAL }
    }

    pub fn sound_volume(&self) -> Option<f32> {
        match self {
            Nether::Ghast(_) => Some(ghast::VOLUME),
            Nether::Strider(_) | Nether::Blaze(_) | Nether::Hoglin(_) | Nether::Zoglin(_) | Nether::Piglin(_) | Nether::Brute(_) => None,
        }
    }

    pub fn baby_vehicle_attachment(&self, adult: [f64; 3]) -> [f64; 3] {
        match self {
            Nether::Piglin(_) => piglin::BABY_VEHICLE_ATTACHMENT,
            _ => adult,
        }
    }

    pub fn baby_dimensions(&self, adult: Dimensions) -> Dimensions {
        match self {
            Nether::Strider(_) => strider::BABY_DIMENSIONS,
            Nether::Hoglin(_) | Nether::Zoglin(_) => hoglin::BABY_DIMENSIONS,
            Nether::Piglin(_) => piglin::BABY_DIMENSIONS,
            Nether::Blaze(_) | Nether::Ghast(_) | Nether::Brute(_) => adult,
        }
    }

    pub fn is_food(&self, item: u32) -> bool {
        match self {
            Nether::Strider(_) => strider::is_food(item),
            Nether::Hoglin(_) => hoglin::is_food(item),
            Nether::Blaze(_) | Nether::Ghast(_) | Nether::Zoglin(_) | Nether::Piglin(_) | Nether::Brute(_) => false,
        }
    }

    pub fn saddles(&self) -> bool {
        matches!(self, Nether::Strider(_))
    }

    pub fn equip_sound(&self, slot: EquipmentSlot) -> Option<u32> {
        match self {
            Nether::Strider(_) => strider::equip_sound(slot),
            Nether::Blaze(_) | Nether::Ghast(_) | Nether::Hoglin(_) | Nether::Zoglin(_) | Nether::Piglin(_) | Nether::Brute(_) => None,
        }
    }

    pub fn walk_target(&self) -> fn(&dyn SpawnView, [i32; 3]) -> f32 {
        match self {
            Nether::Strider(strider) if strider.in_lava => strider::walk_target_value_in_lava,
            Nether::Strider(_) => strider::walk_target_value,
            Nether::Blaze(_) | Nether::Zoglin(_) | Nether::Piglin(_) | Nether::Brute(_) => super::monster::walk_target_value,
            Nether::Ghast(_) => ghast::walk_target_value,
            Nether::Hoglin(_) => hoglin::walk_target_value,
        }
    }

    pub fn stride(&self) -> Option<f32> {
        match self {
            Nether::Strider(_) => Some(strider::STRIDE),
            Nether::Blaze(_) | Nether::Ghast(_) | Nether::Hoglin(_) | Nether::Zoglin(_) | Nether::Piglin(_) | Nether::Brute(_) => None,
        }
    }

    pub fn sensitive_to_water(&self) -> bool {
        match self {
            Nether::Strider(_) | Nether::Blaze(_) => true,
            Nether::Ghast(_) | Nether::Hoglin(_) | Nether::Zoglin(_) | Nether::Piglin(_) | Nether::Brute(_) => false,
        }
    }

    pub fn stands_on_lava(&self) -> bool {
        matches!(self, Nether::Strider(_))
    }

    pub fn max_cluster_size(&self) -> Option<i32> {
        match self {
            Nether::Ghast(_) => Some(ghast::MAX_CLUSTER_SIZE),
            Nether::Strider(_) | Nether::Blaze(_) | Nether::Hoglin(_) | Nether::Zoglin(_) | Nether::Piglin(_) | Nether::Brute(_) => None,
        }
    }

    pub fn ignores_falls(&self) -> bool {
        matches!(self, Nether::Ghast(_))
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, calcite_nbt::Tag)) {
        match self {
            Nether::Ghast(ghast) => ghast.save(put),
            Nether::Hoglin(hoglin) => hoglin.save(data, put),
            Nether::Zoglin(zoglin) => zoglin.save(put),
            Nether::Piglin(piglin) => piglin.save(data, put),
            Nether::Brute(brute) => brute.save(data, put),
            Nether::Strider(_) | Nether::Blaze(_) => {}
        }
    }

    pub fn load(&mut self, tag: &calcite_nbt::Compound, data: &mut SynchedData, attributes: &mut Attributes) {
        match self {
            Nether::Ghast(ghast) => ghast.load(tag),
            Nether::Hoglin(hoglin) => hoglin.load(tag, data, attributes),
            Nether::Zoglin(zoglin) => zoglin.load(tag, data, attributes),
            Nether::Piglin(piglin) => piglin.load(tag, data, attributes),
            Nether::Brute(brute) => brute.load(tag, data),
            Nether::Strider(_) | Nether::Blaze(_) => {}
        }
    }
}

pub fn converted(from: &Entity, to: &mut Entity, effects: &mut Vec<Effect>) {
    hoglin::converted(from, to, effects);
    piglin_items::converted(from, to, effects);
}

pub fn stride(kind: &MobKind) -> Option<f32> {
    match kind {
        MobKind::Nether(nether) => nether.stride(),
        _ => None,
    }
}

pub fn voice(mob: &MobState, nether: &Nether, voice: Voice) -> Option<u32> {
    match nether {
        Nether::Strider(_) => strider::voice(mob, voice),
        Nether::Blaze(_) => blaze::voice(voice),
        Nether::Ghast(_) => ghast::voice(voice),
        Nether::Hoglin(_) => hoglin::hoglin_voice(voice),
        Nether::Zoglin(_) => hoglin::zoglin_voice(voice),
        Nether::Piglin(_) => piglin::voice(voice),
        Nether::Brute(_) => brute::voice(voice),
    }
}

pub fn step_sound(nether: &Nether, in_lava: bool) -> StepSound {
    match nether {
        Nether::Strider(_) => strider::step_sound(in_lava),
        Nether::Hoglin(_) => hoglin::step_sound(false),
        Nether::Zoglin(_) => hoglin::step_sound(true),
        Nether::Piglin(_) => piglin::step_sound(),
        Nether::Brute(_) => brute::step_sound(),
        Nether::Blaze(_) | Nether::Ghast(_) => StepSound::Block,
    }
}

pub fn constructed(mob: &mut MobState) {
    let MobKind::Nether(nether) = &mob.kind else {
        return;
    };
    match nether {
        Nether::Strider(_) => strider::constructed(mob),
        Nether::Blaze(_) => blaze::constructed(mob),
        Nether::Ghast(_) => ghast::constructed(mob),
        Nether::Piglin(_) | Nether::Brute(_) => piglin_items::constructed(mob),
        Nether::Hoglin(_) | Nether::Zoglin(_) => {}
    }
}

pub fn nether(entity: &Entity) -> Option<&Nether> {
    match &super::state(entity)?.kind {
        MobKind::Nether(nether) => Some(nether),
        _ => None,
    }
}

pub fn nether_mut(entity: &mut Entity) -> Option<&mut Nether> {
    match &mut super::state_mut(entity)?.kind {
        MobKind::Nether(nether) => Some(nether),
        _ => None,
    }
}

pub fn tick_start(entity: &mut Entity, store: &Entities, (world, level): (&World, usize), effects: &mut Vec<Effect>) {
    if is_strider(entity) {
        strider::tick_start(entity, store, world, level, effects);
    }
}

pub fn ai_step_start(entity: &mut Entity) {
    let in_lava = entity.in_lava();
    match nether_mut(entity) {
        Some(Nether::Strider(strider)) => strider.in_lava = in_lava,
        Some(Nether::Blaze(_)) => blaze::slow_fall(entity),
        Some(Nether::Hoglin(hoglin)) => hoglin.tusks.ai_step(),
        Some(Nether::Zoglin(zoglin)) => zoglin.tusks.ai_step(),
        Some(Nether::Ghast(_) | Nether::Piglin(_) | Nether::Brute(_)) | None => {}
    }
}

pub fn custom_server_ai_step(ctx: &mut MobCtx<'_>) {
    blaze::custom_server_ai_step(ctx);
    super::zombified_piglin::custom_server_ai_step(ctx);
}

pub fn brain_hurt_by(ctx: &mut MobCtx<'_>, attacker: i32) {
    if matches!(ctx.nether, Some(NetherCtx::Piglin(_))) {
        calcite_ai::brain::mobs::piglin::was_hurt_by(ctx, attacker);
    }
    hoglin_view::hurt_by(ctx, attacker);
    brute_view::hurt_by(ctx, attacker);
}

pub fn hurt_in_brain(entity: &Entity) -> bool {
    matches!(nether(entity), Some(Nether::Piglin(_) | Nether::Brute(_) | Nether::Hoglin(_) | Nether::Zoglin(_)))
}

pub fn reflected_fireball(entity: &Entity, source: &DamageSource) -> bool {
    matches!(nether(entity), Some(Nether::Ghast(_))) && ghast::reflected_fireball(source)
}

pub fn reflected_damage(entity: &Entity, source: &DamageSource, amount: f32) -> f32 {
    if reflected_fireball(entity, source) { ghast::REFLECTED_DAMAGE } else { amount }
}

pub fn travel(entity: &mut Entity, place: &Place, physique: &Physique, input: [f32; 3]) -> bool {
    if !matches!(nether(entity), Some(Nether::Ghast(_))) {
        return false;
    }
    ghast::travel(entity, place, physique, input);
    true
}

pub fn tick_controls(ctx: &mut MobCtx<'_>) {
    if matches!(ctx.nether, Some(NetherCtx::Ghast(_))) {
        calcite_ai::ghast_flight(ctx);
    }
}
