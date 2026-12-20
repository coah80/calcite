use calcite_data::entity_type_id;
use calcite_loot::loot_table;
use calcite_items::{EquipmentSlot, ItemStack, item_tag};
use calcite_loot::{EntityFacts, EntityParams};
use calcite_protocol::play;
use calcite_random::RandomSource;

use super::block_drops::item_entity;
use super::entities::fishing::{self, HOOKED_EVENT, Reeled};
use super::entities::{Behavior, orb};
use super::commands::Target;
use super::play::item_use::{Reel, UseContext};
use super::play::{Hooked, Scores};
use super::{Game, Listener};
use crate::game::entities::Member;
use crate::messages::ConnectionId;

const FISHING_TABLE: &str = "minecraft:gameplay/fishing";
const FISHES: &str = "minecraft:fishes";
const ITEM_PULL: f64 = 0.1;
const ITEM_LIFT: f64 = 0.08;
const ORB_LIFT: f64 = 0.5;
const ORB_VALUES: i32 = 6;
const MAX_OWNER_DISTANCE_SQR: f64 = 1024.0;
const FISHING_ROD: &str = "minecraft:fishing_rod";
const EXPERIENCE_ORB: &str = "minecraft:experience_orb";
const MAIN_HAND: i32 = 0;
const OFF_HAND: i32 = 1;

struct Owner {
    level: usize,
    position: [f64; 3],
    luck: f32,
    holds_rod: bool,
    alive: bool,
    rod: ItemStack,
}

impl Game {
    pub(super) fn forget_lost_hook(&mut self, id: ConnectionId) {
        let Some(player) = self.player(id) else {
            return;
        };
        let (level, hook) = (player.level_index(), player.fishing);
        let alive = hook.is_some_and(|hook| {
            self.entities[level].get(hook).is_some_and(|entity| !entity.removed && matches!(entity.behavior, Behavior::Hook(_)))
        });
        if !alive && let Some(Listener::Play(player)) = self.peers.get_mut(&id).map(|peer| &mut peer.listener) {
            player.fishing = None;
        }
    }

    fn owner(&self, id: ConnectionId, slot: EquipmentSlot) -> Option<Owner> {
        let player = self.player(id)?;
        let rod = calcite_data::registry("minecraft:item").and_then(|items| items.id_of(FISHING_ROD))? as u32;
        Some(Owner {
            level: player.level_index(),
            position: player.position(),
            luck: player.luck(),
            holds_rod: player.hand_items().contains(&rod),
            alive: player.is_alive() && !player.is_spectator(),
            rod: player.held_in(if slot == EquipmentSlot::OffHand { OFF_HAND } else { MAIN_HAND }),
        })
    }

    pub(super) fn reel(&mut self, id: ConnectionId, hook: i32, slot: EquipmentSlot) {
        let Some(owner) = self.owner(id, slot) else {
            return;
        };
        let level = owner.level;
        let Some(entity) = self.entities[level].get(hook) else {
            return;
        };
        let [x, y, z] = entity.body.position;
        let distance = [x - owner.position[0], y - owner.position[1], z - owner.position[2]].iter().map(|axis| axis * axis).sum::<f64>();
        let stops = !owner.alive || !owner.holds_rod || distance > MAX_OWNER_DISTANCE_SQR;
        let hooked_item = fishing::state(entity).and_then(|state| state.hooked).and_then(|member| match member {
            Member::Entity(target) => self.entities[level].get(target).and_then(|target| match &target.behavior {
                Behavior::Item(item) => Some(item.stack.clone()),
                _ => None,
            }),
            Member::Player(_) => None,
        });
        let open_water = fishing::state(entity).is_some_and(|state| state.open_water);
        let hook_luck = fishing::state(entity).map_or(0, |state| state.luck);
        let kind = entity.kind as u32;
        let mut fishes = 0;
        let damage = if stops {
            0
        } else {
            let Some(entity) = self.entities[level].get_mut(hook) else {
                return;
            };
            let (reeled, damage) = fishing::retrieve(entity, owner.position, hooked_item.is_some());
            match reeled {
                Reeled::Entity { hooked, pull } => {
                    let caught = self.member_uuid(level, hooked);
                    if self.fish_event(level, hook, caught, "CAUGHT_ENTITY", 0).is_none() { return; }
                    if let Member::Entity(target) = hooked
                        && let Some(target) = self.entities[level].get_mut(target)
                    {
                        target.body.delta = [0, 1, 2].map(|axis| target.body.delta[axis] + pull[axis]);
                    }
                    let target = match hooked {
                        Member::Entity(target) => Target::Entity(level, target),
                        Member::Player(connection) => Target::Player(connection),
                    };
                    let facts = self.loot_facts(target);
                    self.hooked_by_rod(id, Hooked { rod: &owner.rod, entity: facts.as_ref(), item: hooked_item.as_ref(), caught: &[] });
                    self.send_to_entity_trackers(level, hook, &play::entity_event(hook, HOOKED_EVENT));
                }
                Reeled::Catch => {
                    let hook_facts = self.loot_facts(Target::Entity(level, hook));
                    let facts = EntityFacts { kind, open_water: Some(open_water), ..EntityFacts::default() };
                    let params = EntityParams { this: facts, luck: hook_luck as f32 + owner.luck, ..EntityParams::default() };
                    let table = loot_table(FISHING_TABLE).expect("the fishing table is ported");
                    let items = crate::uncaught::uncaught(self.roll_entity_table(level, &table, 0, [x, y, z], Some(&owner.rod), &params));
                    let fish = item_tag(FISHES).unwrap_or_default();
                    self.hooked_by_rod(id, Hooked { rod: &owner.rod, entity: hook_facts.as_ref(), item: None, caught: &items });
                    for stack in items {
                        if fish.contains(&stack.item) {
                            fishes += 1;
                        }
                        if !self.land_catch(level, hook, &owner, [x, y, z], stack) { return; }
                    }
                }
                Reeled::Nothing => {
                    let state = if entity.body.on_ground { "IN_GROUND" } else { "REEL_IN" };
                    if self.fish_event(level, hook, None, state, 0).is_none() { return; }
                }
            }
            damage
        };
        self.discard_entity(level, hook);
        let roll = self.shared.world.levels[level].random.next_float();
        let reel = Reel { pitch_roll: roll, fishes, damage, slot };
        let mut others = Vec::new();
        let mut announcements = Vec::new();
        if let Some(peer) = self.peers.get_mut(&id)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            let mut context = UseContext { commands: &peer.commands, shared: &mut self.shared, scores: &mut scores, announcements: &mut announcements, hearing: None, entities: None };
            player.finish_reel(&reel, &mut context);
        }
        self.broadcast_from(id, &others);
        self.announce(id, &announcements);
    }

    fn hooked_by_rod(&mut self, id: ConnectionId, hooked: Hooked<'_>) {
        self.player_suffers(id, |player, arena| player.trigger_fishing_rod_hooked(&hooked, arena));
    }

    fn land_catch(&mut self, level: usize, hook: i32, owner: &Owner, at: [f64; 3], stack: ItemStack) -> bool {
        let [dx, dy, dz] = [0, 1, 2].map(|axis| owner.position[axis] - at[axis]);
        let lift = (dx * dx + dy * dy + dz * dz).sqrt().sqrt() * ITEM_LIFT;
        let delta = [dx * ITEM_PULL, dy * ITEM_PULL + lift, dz * ITEM_PULL];
        let Some(item) = item_entity(&self.shared, at, Some(delta), stack, 0) else { return false };
        let caught = item.uuid;
        let Some(id) = self.admit_entity(level, item, None) else { return false };
        let value = self.entities[level].get_mut(hook).map_or(1, |entity| entity.random.next_int_bounded(ORB_VALUES) + 1);
        let Some(value) = self.fish_event(level, hook, Some(caught), "CAUGHT_FISH", value) else {
            self.entities[level].forget(id);
            return false;
        };
        self.start_admitted(level, id, None);
        if value <= 0 { return true; }
        let kind = entity_type_id(EXPERIENCE_ORB).expect("vanilla has experience orbs");
        let [x, y, z] = owner.position;
        let mut orb = orb::awarded(self.shared.next_entity_id(), kind, [x, y + ORB_LIFT, z + ORB_LIFT], [0.0; 3], value);
        orb::unstick_orb(&mut orb, &self.shared.world.levels[level], &self.entities[level]);
        self.spawn_entity(level, orb);
        true
    }
}
