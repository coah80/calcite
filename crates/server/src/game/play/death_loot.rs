use crate::outbox::Outbox;
use calcite_data::game_rule_ids::{KEEP_INVENTORY, MOB_DROPS};
use calcite_data::{Checks, GameEvent, draw_from, entity_type_id};
use calcite_loot::loot_table;
use calcite_items::ItemStack;
use calcite_java::mth;
use calcite_random::RandomSource;

use tokio::sync::oneshot;

use super::{PlayListener, SPECTATOR};
use super::combat::{Arena, DamageSource};
use super::damage::{catalyst_blow, catalyst_killer, living_killer};
use super::join::chunk_of;
use super::sight::Signal;
use crate::game::enchanted::{MOB_EXPERIENCE, mob_experience};
use crate::game::enchanted_conditions::entity_holds;
use crate::game::entities::{Behavior, ENTITY_DIE, Entity, create_entity, shot_owner_id};
use crate::game::send;
use crate::game::tracking::entity_pairing;
use crate::messages::Command;
use crate::world::game_events::{Context, Dying};

const ITEM_ENTITY: &str = "minecraft:item";
const PLAYER: &str = "minecraft:player";
const PLAYER_LOOT: &str = "minecraft:entities/player";
const HAND_DROP: f32 = 0.3;
const PICKUP_DELAY: i32 = 40;
const SCATTER: f32 = 0.5;
const LIFT: f32 = 0.2;
const FULL_TURN: f32 = (std::f64::consts::PI * 2.0) as f32;
const EXPERIENCE_PER_LEVEL: i32 = 7;
const MAX_EXPERIENCE_DROP: i32 = 100;

pub struct DeathOrbs {
    pub position: [f64; 3],
    pub amount: i32,
    pub packets: oneshot::Sender<Vec<Vec<u8>>>,
}

impl PlayListener {
    pub(super) fn signal_death(&mut self, source: &DamageSource, arena: &Arena) -> bool {
        let position = self.position();
        if self.combat.experience_consumed {
            let context = Context::of(Some(self.vibration_source()), None);
            self.signal_between_moves(Signal::GameEvent(GameEvent::named(ENTITY_DIE), position, context));
            return true;
        }
        let consumed = arena.shared.world.levels[self.level].catalyst_hears_death(position);
        let context = Context::dying(self.vibration_source(), self.catalyst_dying(source, consumed, arena));
        self.signal_between_moves(Signal::GameEvent(GameEvent::named(ENTITY_DIE), position, context));
        consumed
    }

    fn catalyst_dying(&mut self, lethal: &DamageSource, heard: bool, arena: &Arena) -> Dying {
        let killer = self.combat.last_hurt_by_mob.map(|(uuid, _)| uuid);
        let game_time = arena.shared.world.levels[self.level].game_time();
        let blow = catalyst_blow(self.combat.last_blow, game_time, killer);
        if !heard {
            return Dying { experience: 0, killer, blow };
        }
        let worn = catalyst_killer((self.combat.last_blow, self.combat.last_blow_worn.as_deref()), game_time, Some(lethal)).map(<[_]>::to_vec);
        self.combat.experience_consumed = true;
        Dying { experience: self.experience_reward(worn.as_deref(), arena), killer, blow }
    }

    pub(super) fn death_reward(&mut self,source:&DamageSource,arena:&Arena)->i32{
        if self.combat.experience_consumed{return 0;}
        self.experience_reward(living_killer(source),arena)
    }

    fn experience_reward(&mut self, killer: Option<&[(u32, i32)]>, arena: &Arena) -> i32 {
        let base = if arena.shared.world.rules.boolean(KEEP_INVENTORY) || self.game_mode == SPECTATOR {
            0
        } else {
            self.vitals.experience_level().wrapping_mul(EXPERIENCE_PER_LEVEL).min(MAX_EXPERIENCE_DROP)
        };
        let Some(killer) = killer else {
            return base;
        };
        let facts = calcite_data::reads_loot(killer, MOB_EXPERIENCE).then(|| self.loot_facts(arena.shared));
        let position = self.position();
        let level = &arena.shared.world.levels[self.level];
        let random = &mut self.random;
        let mut filter = Checks {
            loot: |json: &'static str, enchantment_level: i32| facts.as_ref().is_some_and(|facts| entity_holds(level, json, (facts, position), enchantment_level)),
            draw: |draw| draw_from(random, draw),
        };
        mob_experience(killer, entity_type_id(PLAYER).expect("vanilla has players"), &mut filter, base)
    }

    pub(super) fn drop_all_death_loot(&mut self,consumed:bool,source:&DamageSource,death:Option<&calcite_plugins::Death>,arena:&mut Arena){
        let world = &arena.shared.world;
        if world.rules.boolean(MOB_DROPS)
            && let Some(sequence) = loot_table(PLAYER_LOOT).and_then(|table| table.random_sequence.clone())
        {
            world.random_sequences.lock().get(&sequence, world.seed);
        }
        let (drops,amount)=if let Some(death)=death&&let Some(player)=&death.player{
            let mut state=player.respawn;
            if !state.keep_inventory{
                self.inventory.retain_death_items(&player.retain);
                state.keep_inventory=!player.retain.is_empty();
            }
            self.combat.respawn_state=Some(state);
            let drops=death.drops.iter().filter_map(calcite_plugins::Item::stack).collect();
            let amount=if consumed||!player.drop_experience{0}else{death.experience};
            (drops,amount)
        }else{
            let drops=if arena.shared.world.rules.boolean(KEEP_INVENTORY){Vec::new()}else{self.inventory.take_death_drops()};
            let amount=if consumed{0}else{self.death_reward(source,arena)};
            (drops,amount)
        };
        for stack in drops{
            let drop=self.scattered_drop(stack,arena);
            self.spawn_dropped(drop,arena.commands);
        }
        if amount>0{
            let (packets, reserved) = oneshot::channel();
            let _ = arena.commands.send(Command::Reserved(reserved));
            let position = self.movement.body.position;
            self.signal(Signal::DeathOrbs(Box::new(DeathOrbs { position, amount, packets })));
        }
    }

    fn scattered_drop(&mut self, stack: ItemStack, arena: &Arena) -> Entity {
        let kind = entity_type_id(ITEM_ENTITY).expect("vanilla has item entities");
        let mut entity = create_entity(kind, arena.shared.next_entity_id()).expect("items can be created");
        let [x, y, z] = self.movement.body.position;
        let eye = y + self.eye_height(arena.shared);
        entity.body.position = [x, eye - f64::from(HAND_DROP), z];
        let power = self.random.next_float() * SCATTER;
        let direction = f64::from(self.random.next_float() * FULL_TURN);
        entity.body.delta = [
            f64::from(-mth::sin(direction) * power),
            f64::from(LIFT),
            f64::from(mth::cos(direction) * power),
        ];
        if let Behavior::Item(item) = &mut entity.behavior {
            item.set_stack(&mut entity.data, stack);
            item.pickup_delay = PICKUP_DELAY;
        }
        entity
    }

    pub(super) fn spawn_dropped(&mut self, entity: Entity, commands: &Outbox) {
        let sees = self.pair_own_spawn(&entity, commands);
        self.signal(Signal::Spawned(Box::new(entity), sees));
    }

    pub(super) fn spawn_launched(&mut self, entity: Entity, item: &ItemStack, shared: &crate::game::Shared, commands: &Outbox) {
        let events = &shared.world.levels[self.level].plugin_events;
        let sees = !events.launch && !events.fish && self.pair_own_spawn(&entity, commands);
        self.signal(Signal::Launched(Box::new(entity), sees, Box::new(item.clone())));
    }

    fn pair_own_spawn(&self, entity: &Entity, commands: &Outbox) -> bool {
        let sees = self.tracks_chunk(chunk_of(entity.body.position));
        if sees {
            let shot_owner = shot_owner_id(&[], std::iter::once(self), entity);
            for packet in entity_pairing(entity, shot_owner) {
                send(commands, packet);
            }
        }
        sees
    }
}
