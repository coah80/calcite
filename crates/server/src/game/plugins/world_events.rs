use std::collections::VecDeque;
use calcite_data::BlockState;
use calcite_plugins::{Change, Plugins, world_events::{self as events, BlockAction}};
use crate::game::Game;
use crate::game::entities::{Behavior, Member};
use crate::world::{Level, blocks::Pos};
use super::worlds::describe_block;

type Action = Box<dyn FnOnce(&mut Game, usize) + Send + Sync>;

#[derive(Default)]
pub(crate) struct WorldEvents {
    pub smp: super::smp_events::Hooks,
    revision: Option<u64>,
    pub bonemeal: Option<Option<u128>>,
    pub burn: bool,
    pub ignite: bool,
    pub fade: bool,
    pub flow: bool,
    pub decay: bool,
    pub change: bool,
    pub hit: bool,
    pub target: bool,
    pub launch: bool,
    pub shoot: bool,
    pub fish: bool,
    pub load: bool,
    pub unloaded: bool,
    pub(super) exploded: Option<([f64; 3], BlockState)>,
    pub(super) pending: VecDeque<Action>,
    loads: VecDeque<((i32, i32), bool)>,
}

impl WorldEvents {
    pub fn watch(&mut self, vm: &Plugins) {
        let revision = vm.listener_revision();
        if self.revision == Some(revision) { return; }
        self.revision = Some(revision);
        self.smp.watch(vm);
        self.burn = vm.listens(events::BURN);
        self.ignite = vm.listens(events::IGNITE);
        self.fade = vm.listens(events::FADE);
        self.flow = vm.listens(events::FLOW);
        self.decay = vm.listens(events::DECAY);
        self.change = vm.listens(events::CHANGE);
        self.hit = vm.listens(events::HIT);
        self.target = vm.listens(events::TARGET);
        self.launch = vm.listens(events::LAUNCH);
        self.shoot = vm.listens(events::SHOOT);
        self.fish = vm.listens(events::FISH);
        self.load = vm.listens("org/bukkit/event/world/ChunkLoadEvent");
    }

    pub(super) fn unwatch(&mut self) {
        self.revision = None;
        self.smp = Default::default();
    }

    pub fn loaded(&mut self, pos: (i32, i32), new: bool) {
        if self.load { self.loads.push_back((pos, new)); }
    }

    pub fn pending(&self) -> bool { !self.pending.is_empty() }
}

impl Level {
    pub(crate) fn protected_change(&mut self, pos: Pos, action: BlockAction<'static>, apply: impl FnOnce(&mut Level) + Send + Sync + 'static) {
        let old = self.block(pos);
        self.plugin_events.pending.push_back(Box::new(move |game, level| {
            if game.shared.world.levels[level].block(pos) != old { return; }
            let change = game.with_plugins(|vm, game| vm.block_action(game, level, pos, action));
            let place = &mut game.shared.world.levels[level];
            if change != Change::Cancel && place.block(pos) == old { apply(place); }
        }));
    }

    pub(crate) fn fade_block(&mut self, pos: Pos, state: BlockState, apply: impl FnOnce(&mut Level, BlockState) + Send + Sync + 'static) {
        if !self.plugin_events.fade { return apply(self, state); }
        let old = self.block(pos);
        self.plugin_events.pending.push_back(Box::new(move |game, level| {
            if game.shared.world.levels[level].block(pos) != old { return; }
            let change = game.with_plugins(|vm, game| vm.block_action(game, level, pos, BlockAction::Fade(describe_block(state))));
            let next = match change {
                Change::Cancel => return,
                Change::Keep => state,
                Change::Replace(id) => BlockState::from_id(id).unwrap_or(state),
            };
            let place = &mut game.shared.world.levels[level];
            if place.block(pos) == old { apply(place, next); }
        }));
    }

    pub(crate) fn ignite_block_from(&mut self, pos: Pos, state: BlockState, cause: &'static str, from: Option<Pos>, entity: Option<u128>) {
        let place = move |level: &mut Level| {
            if cause == "SPREAD" && let Some(from) = from { level.spread_block(from, pos, state, crate::world::blocks::UPDATE_ALL); }
            else { level.set_block(pos, state, crate::world::blocks::UPDATE_ALL); }
        };
        if self.plugin_events.ignite {
            self.protected_change(pos, BlockAction::Ignite(cause, from, entity), place);
        } else { place(self); }
    }
}

impl Game {
    pub(in crate::game) fn fire_block_events(&mut self, index: usize) -> Vec<crate::world::block_events::Fired> {
        let mut rescheduled = Vec::new();
        let mut fired = Vec::new();
        let watch = self.listens_for(events::EXTEND) || self.listens_for(events::RETRACT);
        while let Some(event) = self.shared.world.levels[index].pop_block_event() {
            let level = &self.shared.world.levels[index];
            let [x, _, z] = event.pos;
            if !level.chunk_map.in_block_ticking_range((x >> 4, z >> 4)) {
                rescheduled.push(event);
                continue;
            }
            let state = level.block(event.pos);
            if state.block() != event.block { continue; }
            if watch && state.block().redstone_rule() == calcite_data::RedstoneRule::Piston
                && let Some((extending, sticky, direction, blocks)) = level.piston_move(state, event)
                && (self.cancel_block_action(index, event.pos, BlockAction::Piston { extending, sticky, direction: direction.offset(), blocks: &blocks })
                    || self.shared.world.levels[index].block(event.pos) != state) { continue; }
            self.shared.world.levels[index].fire_block_event(state, event, &mut fired);
        }
        for event in rescheduled { self.shared.world.levels[index].block_event(event.pos, event.block, event.b0, event.b1); }
        fired
    }

    pub(crate) fn listens_for(&self, class: &str) -> bool {
        self.plugins.as_ref().is_some_and(|vm| vm.listens(class))
    }

    pub(in crate::game) fn flush_world_actions(&mut self, level: usize) {
        while let Some(action) = self.shared.world.levels[level].plugin_events.pending.pop_front() {
            action(self, level);
        }
    }

    pub(in crate::game) fn flush_chunk_loads(&mut self, level: usize) {
        if self.shared.world.levels[level].plugin_events.loads.is_empty() { return; }
        self.with_plugins(|vm, game| {
            while let Some((pos, new)) = game.shared.world.levels[level].plugin_events.loads.pop_front() {
                vm.chunk_event(game, level, pos, Some(new));
            }
        });
    }

    pub(in crate::game) fn unload_chunks(&mut self, level: usize) -> Vec<(i32, i32)> {
        self.flush_chunk_loads(level);
        let drops = self.shared.world.levels[level].chunk_map.take_drops();
        let notify = self.listens_for("org/bukkit/event/world/ChunkUnloadEvent");
        for &pos in &drops {
            let skip = notify && self.shared.world.levels[level].loaded_chunk(pos.0, pos.1).is_some()
                && self.with_plugins(|vm, game| vm.chunk_event(game, level, pos, None));
            self.shared.world.process_unload(level, pos, !skip);
        }
        drops
    }

    pub(crate) fn cancel_block_action(&mut self, level: usize, pos: Pos, action: BlockAction<'_>) -> bool {
        self.listens_for(action.class()) && self.with_plugins(|vm, game| vm.block_action(game, level, pos, action)) == Change::Cancel
    }

    pub(in crate::game) fn cancel_entity_change(&mut self, level: usize, id: i32, pos: Pos, state: BlockState) -> bool {
        if !self.shared.world.levels[level].plugin_events.change { return false; }
        let Some(uuid) = self.entities[level].get(id).map(|e| e.uuid) else { return true };
        self.cancel_block_action(level, pos, BlockAction::Change(uuid, describe_block(state)))
    }

    pub(in crate::game) fn cancel_projectile_hit(&mut self, level: usize, id: i32, target: Option<Member>, block: Option<&calcite_physics::BlockHitResult>) -> bool {
        if !self.shared.world.levels[level].plugin_events.hit { return false; }
        let Some(uuid) = self.entities[level].get(id).map(|e| e.uuid) else { return true };
        let hit = target.and_then(|member| self.member_uuid(level, member));
        let block = block.map(|b| (b.pos, b.direction.offset()));
        self.with_plugins(|vm, game| vm.cancel_hit(game, uuid, level, hit, block)) || self.entities[level].get(id).is_none()
    }

    pub(in crate::game) fn fish_event(&mut self, level: usize, id: i32, caught: Option<u128>, state: &str, exp: i32) -> Option<i32> {
        if !self.shared.world.levels[level].plugin_events.fish { return Some(exp); }
        let entity = self.entities[level].get(id)?;
        let Behavior::Hook(hook) = &entity.behavior else { return None };
        let (player, hook) = (hook.owner, entity.uuid);
        match self.with_plugins(|vm, game| vm.fish_event(game, player, hook, caught, state, exp)) {
            Change::Keep => Some(exp),
            Change::Cancel => None,
            Change::Replace(value) => Some(value),
        }
    }
}
