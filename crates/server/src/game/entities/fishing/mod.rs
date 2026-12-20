mod bobbing;
mod reeling;

use calcite_math::JavaFloat;
use calcite_data::entity_data_ids::{FISHING_HOOK_DATA_BITING, FISHING_HOOK_DATA_HOOKED_ENTITY};
use calcite_java::mth;
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource};

use super::data::SynchedData;
use super::entity::{Behavior, Entity};
use super::members::Member;
use super::projectile::heading;

pub use bobbing::{finish_hit, physique, tick};
pub use reeling::{Reeled, retrieve};

pub const HOOKED_EVENT: u8 = 31;

const SPAWN_OFFSET: f64 = 0.3;
const MAX_VERTICAL: f32 = 5.0;
const SPEED: f64 = 0.6;
const SPREAD_MEAN: f64 = 0.5;
const SPREAD: f64 = 0.010_336_5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Flying,
    HookedInEntity,
    Bobbing,
}

pub struct HookState {
    pub owner: u128,
    pub owner_id: i32,
    pub luck: i32,
    pub lure: i32,
    pub hooked: Option<Member>,
    pub last_deflected_by: Option<Member>,
    pub phase: Phase,
    pub life: i32,
    pub nibble: i32,
    pub time_until_lured: i32,
    pub time_until_hooked: i32,
    pub fish_angle: f32,
    pub open_water: bool,
    pub out_of_water_time: i32,
    pub biting: bool,
    pub left_owner: bool,
    pub has_been_shot: bool,
    pub synchronized: LegacyRandom,
}

impl HookState {
    pub fn new(kind: usize) -> Option<(HookState, SynchedData)> {
        let data = SynchedData::of_type(kind)?;
        let state = HookState {
            owner: 0,
            owner_id: 0,
            luck: 0,
            lure: 0,
            hooked: None,
            last_deflected_by: None,
            phase: Phase::Flying,
            life: 0,
            nibble: 0,
            time_until_lured: 0,
            time_until_hooked: 0,
            fish_angle: 0.0,
            open_water: true,
            out_of_water_time: 0,
            biting: false,
            left_owner: false,
            has_been_shot: false,
            synchronized: LegacyRandom::new(SYNCHRONIZED_SEED),
        };
        Some((state, data))
    }
}

pub fn state(entity: &Entity) -> Option<&HookState> {
    match &entity.behavior {
        Behavior::Hook(hook) => Some(hook),
        _ => None,
    }
}

fn state_mut(entity: &mut Entity) -> &mut HookState {
    match &mut entity.behavior {
        Behavior::Hook(hook) => hook,
        _ => unreachable!("only hooks fish"),
    }
}

pub struct Caster {
    pub uuid: u128,
    pub entity_id: i32,
    pub position: [f64; 3],
    pub eye_y: f64,
    pub rotation: [f32; 2],
}

pub fn cast(entity: &mut Entity, caster: &Caster, luck: i32, lure: i32) {
    let hook = state_mut(entity);
    hook.owner = caster.uuid;
    hook.owner_id = caster.entity_id;
    hook.luck = luck.max(0);
    hook.lure = lure.max(0);
    let [y_rot, x_rot] = caster.rotation;
    let radians = mth::DEG_TO_RAD;
    let half_turn = std::f64::consts::PI as f32;
    let y_cos = mth::cos(f64::from(-y_rot * radians - half_turn));
    let y_sin = mth::sin(f64::from(-y_rot * radians - half_turn));
    let x_cos = -mth::cos(f64::from(-x_rot * radians));
    let x_sin = mth::sin(f64::from(-x_rot * radians));
    let [x, _, z] = caster.position;
    entity.body.position = [x - f64::from(y_sin) * SPAWN_OFFSET, caster.eye_y, z - f64::from(y_cos) * SPAWN_OFFSET];
    entity.body.rotation = [y_rot, x_rot];
    let movement = [f64::from(-y_sin), f64::from((-(x_sin / x_cos)).java_clamp(-MAX_VERTICAL, MAX_VERTICAL)), f64::from(-y_cos)];
    let length = movement.iter().map(|axis| axis * axis).sum::<f64>().sqrt();
    let random = &mut entity.random;
    let scale = [0, 1, 2].map(|_| SPEED / length + random.triangle(SPREAD_MEAN, SPREAD));
    let delta = [0, 1, 2].map(|axis| movement[axis] * scale[axis]);
    entity.body.delta = delta;
    entity.body.rotation = heading(delta);
}

fn set_hooked(entity: &mut Entity, hooked: Option<(Member, i32)>) {
    state_mut(entity).hooked = hooked.map(|(member, _)| member);
    let value = hooked.map_or(0, |(_, id)| id + 1);
    entity.data.set(FISHING_HOOK_DATA_HOOKED_ENTITY, EntityValue::Int(value));
}

const BITE_DIP: f32 = -0.4;
const SYNCHRONIZED_SEED: i64 = 0;
const BITE_MIN: f32 = 0.6;
const BITE_MAX: f32 = 1.0;

pub(super) fn cancel_bite(entity: &mut Entity) {
    let hook = state_mut(entity);
    hook.nibble = 0;
    hook.time_until_hooked = 0;
    set_biting(entity, false);
}

fn set_biting(entity: &mut Entity, biting: bool) {
    entity.data.set(FISHING_HOOK_DATA_BITING, EntityValue::Bool(biting));
    let hook = state_mut(entity);
    let changed = hook.biting != biting;
    hook.biting = biting;
    if changed && biting {
        let dip = BITE_DIP * (hook.synchronized.next_float() * (BITE_MAX - BITE_MIN) + BITE_MIN);
        entity.body.delta[1] = f64::from(dip);
    }
}
