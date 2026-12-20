use calcite_data::BlockState;
use calcite_items::{EquipmentSlot, ItemStack, Patch};
use calcite_plugins::{Change, Location, Plugins, smp_events::{self as events, Field, Field::*, Outcome}};
use calcite_protocol::play::{self, UseItemRequest};
use crate::game::{Game, play::PlayListener, send};
use crate::game::entities::{Effect, mob, vehicle};
use crate::game::play::{DamageSource, Relatives};
use crate::world::portal_kind::{END, NETHER, PortalKind, portal_kind};
use crate::world::portal_exit::{Exit as PortalExit, Traveler};
use crate::world::blocks::{UPDATE_ALL, UPDATE_LIMIT};
use events::Portal;

use crate::game::dimensions::PortalTravel;
use crate::messages::ConnectionId;
use crate::world::{Level, blocks::Pos};
use super::worlds::describe_block;
use crate::world::{CartPull, InventoryKind, Move, TransferInventory};

pub(crate) type PlayerAction = Box<dyn FnOnce(&mut Game, ConnectionId, usize) + Send + Sync>;
pub(crate) type EntityAction = Box<dyn FnOnce(&mut Game, usize, i32) + Send + Sync>;
type PortalBlocks = Vec<(Pos, BlockState, u32)>;

pub(in crate::game) struct EnchantOffer {
    pub pos: Pos,
    pub button: i32,
    pub cost: i32,
    pub item: ItemStack,
    pub chosen: Vec<(u32, i32)>,
    pub clue: i32,
    pub hint: i32,
}

fn portal_cause(kind: PortalKind) -> &'static str {
    match kind { PortalKind::Nether => "NETHER_PORTAL", PortalKind::End => "END_PORTAL", PortalKind::Gateway => "END_GATEWAY" }
}

fn portal_type(kind: PortalKind) -> &'static str {
    match kind { PortalKind::Nether => "NETHER", PortalKind::End => "ENDER", PortalKind::Gateway => "END_GATEWAY" }
}

fn absolute_rotation(base: [f32; 2], rotation: [f32; 2], relatives: Relatives) -> [f32; 2] {
    let relative = [relatives.has_y_rot(), relatives.has_x_rot()];
    std::array::from_fn(|i| rotation[i] + if relative[i] { base[i] } else { 0.0 })
}

macro_rules! hooks {
    ($($name:ident: $event:ident),*) => {
        #[derive(Default)]
        pub(crate) struct Hooks { $(pub $name: bool,)* }

        impl Hooks {
            pub(super) fn watch(&mut self, vm: &Plugins) {
                $(self.$name = vm.listens(events::$event);)*
            }
        }
    };
}

hooks!(
    moves: MOVE, spread: SPREAD, grow: GROW, form: FORM, tree: TREE, harvest: HARVEST,
    prime: PRIME, interact: INTERACT, create: CREATE, enter: PORTAL_ENTER, portal: ENTITY_PORTAL,
    damage: DAMAGE, destroy: DESTROY, board: ENTER, exit: EXIT,
    wear: WEAR, prepare: PREPARE, extract: EXTRACT, done: DONE, xp: XP, level: LEVEL,
    glide: GLIDE, bed_enter: BED_ENTER, bed_leave: BED_LEAVE, tame: TAME, breed: BREED
);

impl Level {
    fn change_event(&mut self, class: &'static str, source: Option<Pos>, pos: Pos, state: BlockState, apply: impl FnOnce(&mut Level, BlockState) + Send + Sync + 'static) {
        let old = self.block(pos);
        self.plugin_events.pending.push_back(Box::new(move |game, level| {
            if game.shared.world.levels[level].block(pos) != old { return; }
            let proposed = State(level, pos, describe_block(state));
            let out = if let Some(source) = source { game.smp(class, &[proposed, Block("source", level, source)]) }
                else { game.smp(class, &[proposed]) };
            let world = &mut game.shared.world.levels[level];
            if !out.cancelled && world.block(pos) == old { apply(world, out.state.and_then(BlockState::from_id).unwrap_or(state)); }
        }));
    }

    pub(crate) fn spread_with(&mut self, from: Pos, pos: Pos, state: BlockState, apply: impl FnOnce(&mut Level, BlockState) + Send + Sync + 'static) {
        if !self.plugin_events.smp.spread { return apply(self, state); }
        self.change_event(events::SPREAD, Some(from), pos, state, apply);
    }

    pub(crate) fn harvest_with(&mut self, actor: u128, pos: Pos, state: BlockState, main: bool, drops: Vec<ItemStack>, apply: impl FnOnce(&mut Level, Vec<ItemStack>) + Send + Sync + 'static) {
        self.plugin_events.pending.push_back(Box::new(move |game, level| {
            if let Some(drops) = game.harvest_event(actor, level, pos, state, main, drops) {
                apply(&mut game.shared.world.levels[level], drops);
            }
        }));
    }

    pub(crate) fn spread_block(&mut self, from: Pos, pos: Pos, state: BlockState, flags: u32) {
        self.spread_with(from, pos, state, move |level, next| { level.set_block(pos, next, flags); });
    }

    pub(crate) fn grow_with(&mut self, pos: Pos, state: BlockState, apply: impl FnOnce(&mut Level, BlockState) + Send + Sync + 'static) {
        if !self.plugin_events.smp.grow { return apply(self, state); }
        self.change_event(events::GROW, None, pos, state, apply);
    }

    pub(crate) fn grow_block(&mut self, pos: Pos, state: BlockState, flags: u32) {
        self.grow_with(pos, state, move |level, next| { level.set_block(pos, next, flags); });
    }

    pub(crate) fn form_with(&mut self, pos: Pos, state: BlockState, apply: impl FnOnce(&mut Level, BlockState) + Send + Sync + 'static) {
        if !self.plugin_events.smp.form { return apply(self, state); }
        self.change_event(events::FORM, None, pos, state, apply);
    }

    pub(crate) fn form_block(&mut self, pos: Pos, state: BlockState, flags: u32) {
        self.form_with(pos, state, move |level, next| { level.set_block(pos, next, flags); });
    }

    pub(crate) fn with_prime(&mut self, pos: Pos, cause: &'static str, from: Option<Pos>, entity: Option<u128>, apply: impl FnOnce(&mut Level) + Send + Sync + 'static) {
        if !self.plugin_events.smp.prime || !self.fire.tnt_explodes { return apply(self); }
        let old = self.block(pos);
        self.plugin_events.pending.push_back(Box::new(move |game, level| {
            if cause != "BLOCK_BREAK" && game.shared.world.levels[level].block(pos) != old { return; }
            if game.cancel_prime(level, pos, cause, from, entity) { return; }
            let world = &mut game.shared.world.levels[level];
            if world.block(pos) == old || cause == "BLOCK_BREAK" { apply(world); }
        }));
    }
}
impl Level {
    pub(crate) fn structure_event(&mut self, species: &'static str, origin: Pos, blocks: Vec<(Pos, BlockState, u32)>, finish: impl FnOnce(&mut Level) + Send + Sync + 'static) {
        let before: Vec<_> = blocks.iter().map(|(pos, _, _)| (*pos, self.block(*pos))).collect();
        let cause = self.plugin_events.bonemeal;
        self.plugin_events.pending.push_back(Box::new(move |game, level| {
            let unchanged = |game: &Game| before.iter().all(|&(pos, old)| game.shared.world.levels[level].block(pos) == old);
            if !unchanged(game) { return; }
            let proposed: Vec<_> = blocks.iter().map(|&(pos, state, _)| (pos, describe_block(state))).collect();
            let loc = Location { world: level, position: origin.map(f64::from), rotation: [0.0; 2] };
            let mut fields = vec![World(level), At("location", loc), Enum("species", "org/bukkit/TreeType", species), Flag("bonemeal", cause.is_some()), Blocks(level, &proposed)];
            if let Some(id) = cause.flatten() { fields.push(Player(id)); }
            let out = game.smp(events::TREE, &fields);
            if out.cancelled || !unchanged(game) { return; }
            let world = &mut game.shared.world.levels[level];
            if let Some(changes) = out.blocks {
                let flags: std::collections::HashMap<_, _> = blocks.into_iter().map(|(pos, _, flags)| (pos, flags)).collect();
                for (pos, id) in changes {
                    if let Some(state) = BlockState::from_id(id) { world.set_block(pos, state, flags.get(&pos).copied().unwrap_or(crate::world::blocks::UPDATE_ALL)); }
                }
            } else {
                for (pos, state, flags) in blocks { world.set_block(pos, state, flags); }
            }
            finish(world);
        }));
    }
}
impl Level {
    pub(crate) fn fire_portal_event(&mut self, blocks: PortalBlocks) {
        let before: Vec<_> = blocks.iter().map(|&(pos, _, _)| (pos, self.block(pos))).collect();
        self.plugin_events.pending.push_back(Box::new(move |game, level| {
            if before.iter().all(|&(pos, state)| game.shared.world.levels[level].block(pos) == state) {
                game.create_portal_event(level, None, "FIRE", &blocks);
            }
        }));
    }
}
pub(crate) struct Extraction {
    pub pos: Pos,
    pub item: u32,
    pub amount: i32,
    pub position: [f64; 3],
    pub rewards: Vec<(i32, f32)>,
}
impl Effect {
    pub(in crate::game) fn tame(owner: u128, apply: fn(&mut crate::game::entities::Entity, u128)) -> Self {
        Self::Smp(Box::new(move |game, level, id| {
            let Some(uuid) = game.entities[level].get(id).map(|e| e.uuid) else { return };
            let decision = game.smp(events::TAME, &[Entity("entity", uuid), Entity("owner", owner)]);
            if decision.cancelled {
                game.send_to_entity_trackers(level, id, &play::entity_event(id, 6));
                return;
            }
            let Some(entity) = game.entities[level].get_mut(id).filter(|e| e.uuid == uuid && e.is_alive()) else { return };
            apply(entity, owner);
            game.trigger_tame_animal(level, id, owner);
            game.send_to_entity_trackers(level, id, &play::entity_event(id, 7));
        }))
    }
}
impl Game {
    fn move_inventory(&self, level: usize, key: &'static str, inv: TransferInventory) -> Option<Field<'static>> {
        let vehicle = if let InventoryKind::Entity(id) = inv.kind {
            let entity = self.entities[level].get(id).filter(|e| !e.removed)?;
            Some((entity.uuid, self.shared.world.levels[level].entity_chest(id)?.items.len()))
        } else { None };
        Some(Container(key, level, inv.first, vehicle))
    }

    fn move_items_event(&mut self, level: usize, movement: Move) -> bool {
        for &slot in self.shared.world.levels[level].move_slots(movement) {
            let Some(stack) = self.shared.world.levels[level].move_candidate(movement, slot) else { continue };
            let Some(source) = self.move_inventory(level, "source", movement.source) else { return false };
            let Some(target) = self.move_inventory(level, "destination", movement.destination) else { return false };
            let item = stack.copy_with_count(1);
            let out = self.smp(events::MOVE, &[source, target, Flag("push", movement.face.is_some()), Stack("item", &item)]);
            if out.cancelled { return false; }
            let item = match out.item { Some(i) => { let Some(s) = i.stack() else { return false }; s }, None => item };
            if self.shared.world.levels[level].commit_move(movement, slot, stack, item) { return true; }
        }
        false
    }

    pub(in crate::game) fn monitored_hopper(&mut self, level: usize, pos: Pos, state: BlockState, loose: Option<&ItemStack>) -> Option<ItemStack> {
        let world = &mut self.shared.world.levels[level];
        let own = world.active_hopper(pos, state)?;
        let push = world.hopper_push(own, state);
        let mut changed = push.is_some_and(|movement| self.move_items_event(level, movement));
        let world = &mut self.shared.world.levels[level];
        let mut left = None;
        if world.active_hopper(pos, state) == Some(own) && !world.hopper_full(own) {
            changed |= if let Some(stack) = loose {
                let rest = world.catch_stack(own, stack);
                let taken = rest.is_empty();
                left = Some(rest);
                taken
            } else if let Some(movement) = world.hopper_pull(own) {
                self.move_items_event(level, movement)
            } else { world.suck_loose_items(own) };
        }
        if changed { self.shared.world.levels[level].complete_hopper(pos); }
        left
    }

    pub(in crate::game) fn pull_cart_items(&mut self, level: usize, id: i32, position: [f64; 3]) -> CartPull {
        let world = &mut self.shared.world.levels[level];
        if !world.plugin_events.smp.moves { return world.hopper_cart_pull(id, position); }
        let Some(movement) = world.cart_move(id, position) else { return CartPull::NoContainer };
        if self.move_items_event(level, movement) { CartPull::Taken } else { CartPull::Refused }
    }
    pub(in crate::game) fn cancel_prime(&mut self, level: usize, pos: Pos, cause: &str, from: Option<Pos>, entity: Option<u128>) -> bool {
        if !self.listens_for(events::PRIME) { return false; }
        let mut fields = vec![Block("block", level, pos), Enum("cause", "org/bukkit/event/block/TNTPrimeEvent$PrimeCause", cause)];
        if let Some(id) = entity { fields.push(Entity("primingEntity", id)); }
        if let Some(from) = from { fields.push(Block("primingBlock", level, from)); }
        let state = self.shared.world.levels[level].block(pos);
        self.smp(events::PRIME, &fields).cancelled || self.shared.world.levels[level].block(pos) != state
    }
    pub(in crate::game) fn review_dispense(&mut self, level: usize, request: &mut crate::world::dispensing::DispenseRequest) -> Option<(bool, Option<[f64; 3]>)> {
        use crate::world::dispensing::behaviors_of;
        if !self.listens_for(events::DISPENSE) { return Some((false, None)); }
        let source = request.source;
        let world = &mut self.shared.world.levels[level];
        let state = world.block(source.pos);
        let drop = matches!(request.behaviors.first(), Some(calcite_data::DispenseBehavior::DropItem));
        let velocity = if drop { world.dispense_velocity(source.facing) } else { source.facing.offset().map(f64::from) };
        let item = request.stack.copy_with_count(1);
        let out = self.smp(events::DISPENSE, &[Block("block", level, source.pos), Stack("item", &item), Vector(velocity)]);
        let world = &self.shared.world.levels[level];
        if out.cancelled || world.block(source.pos) != state || world.container_items(source.pos)?.get(source.slot)?.as_ref()? != &request.stack { return None; }
        let mut replaced = false;
        if let Some(changed) = out.item {
            let stack = changed.stack()?;
            if stack != item {
                request.behaviors = behaviors_of(&stack, state.block().name() == "minecraft:dropper");
                request.stack = stack;
                replaced = true;
            }
        }
        Some((replaced, out.velocity.or(Some(velocity)).filter(|v| drop || *v != velocity)))
    }
    pub(in crate::game) fn prime_by_player(&mut self, id: ConnectionId, level: usize, pos: Pos, slot: EquipmentSlot, mut stack: ItemStack) {
        let Some(uuid) = self.player(id).map(|p| p.uuid()) else { return };
        if !crate::world::tnt::is_tnt(self.shared.world.levels[level].block(pos).block()) || self.cancel_prime(level, pos, "PLAYER", None, Some(uuid))
            || self.player(id).is_none_or(|p| p.level_index() != level || p.held_in(i32::from(slot == EquipmentSlot::OffHand)) != stack) {
            self.resync_action(id, level, &[pos]);
            return;
        }
        let mut packets = Vec::new();
        self.with_scored_player(id, &mut packets, |player, commands, shared, scores| {
            player.finish_tnt(&mut stack, pos, slot, commands, shared, scores);
        });
        self.broadcast_from(id, &packets);
    }

    pub(in crate::game) fn cancel_entity_interact(&mut self, level: usize, uuid: u128, pos: Pos) -> bool {
        if !self.shared.world.levels[level].plugin_events.smp.interact || self.player_by_uuid(uuid).is_some() { return false; }
        let state = self.shared.world.levels[level].block(pos);
        self.smp(events::INTERACT, &[Entity("entity", uuid), Block("block", level, pos)]).cancelled || self.shared.world.levels[level].block(pos) != state
    }
    pub(in crate::game) fn vehicle_damage(&mut self, level: usize, id: i32, source: &DamageSource, amount: f32) -> Option<f32> {
        let hooks = &self.shared.world.levels[level].plugin_events.smp;
        if !hooks.damage && !hooks.destroy { return Some(amount); }
        let Some(target) = self.entities[level].get(id).filter(|e| vehicle::is_vehicle(e.kind) && !e.invulnerable_to_base(source)) else { return Some(amount) };
        let uuid = target.uuid;
        let mut fields = vec![Entity("vehicle", uuid)];
        if let Some(attacker) = source.direct.as_ref().or(source.causing.as_ref()) { fields.push(Entity("attacker", attacker.uuid)); }
        fields.push(Number(f64::from(amount)));
        let out = self.smp(events::DAMAGE, &fields);
        if out.cancelled { return None; }
        let amount = out.damage.map_or(amount, |d| d.clamp(0.0, f64::from(f32::MAX)) as f32);
        let target = self.entities[level].get(id).filter(|e| e.uuid == uuid && !e.removed)?;
        if vehicle::breaks(target, source, amount) && self.smp(events::DESTROY, &fields).cancelled { return None; }
        self.entities[level].get(id).filter(|e| e.uuid == uuid && !e.removed).map(|_| amount)
    }

    pub(in crate::game) fn cancel_vehicle_ride(&mut self, level: usize, id: i32, rider: u128, enter: bool, cancellable: bool) -> bool {
        let class = if enter { events::ENTER } else { events::EXIT };
        if !self.listens_for(class) { return false; }
        let Some(carrier) = self.entities[level].get(id).filter(|e| vehicle::is_vehicle(e.kind)) else { return false };
        let uuid = carrier.uuid;
        let out = self.smp(class, &[Entity("vehicle", uuid), Entity(if enter { "entered" } else { "exited" }, rider), Flag("cancellable", cancellable)]);
        if out.cancelled && cancellable {
            if let Some(player) = self.player_by_uuid(rider) && let Some(carrier) = self.entities[level].get(id) {
                send(&self.peers[&player].commands, play::set_passengers(id, &carrier.passengers));
            }
            return true;
        }
        false
    }

    pub(in crate::game) fn cancel_mob_ride(&mut self, level: usize, rider: i32, vehicle: i32, enter: bool) -> bool {
        let hooks = &self.shared.world.levels[level].plugin_events.smp;
        if !(if enter { hooks.board } else { hooks.exit }) { return false; }
        let Some(entity) = self.entities[level].get(rider) else { return false };
        let (uuid, old) = (entity.uuid, entity.vehicle);
        self.cancel_vehicle_ride(level, vehicle, uuid, enter, true)
            || self.entities[level].get(rider).is_none_or(|e| e.uuid != uuid || e.vehicle != old)
            || self.entities[level].get(vehicle).is_none_or(|e| enter && !crate::game::entities::can_add_passenger(e))
    }
    pub(in crate::game) fn cancel_shear(&mut self, level: usize, origin: ConnectionId, id: i32, actor: &mob::Interactor<'_>) -> bool {
        if !self.listens_for(events::SHEAR) { return false; }
        let Some(entity) = self.entities[level].get(id).filter(|e| mob::can_shear(e, actor)) else { return false };
        let uuid = entity.uuid;
        if self.smp(events::SHEAR, &[Player(actor.uuid), Entity("entity", uuid), Hand(!actor.main_hand), Stack("item", actor.held)]).cancelled
            || self.player(origin).is_none_or(|p| p.level_index() != level || p.held_in(i32::from(!actor.main_hand)) != *actor.held)
            || self.entities[level].get(id).is_none_or(|e| e.removed || e.uuid != uuid) {
            self.resync_action(origin, level, &[]);
            return true;
        }
        false
    }

    pub(in crate::game) fn cancel_leash(&mut self, level: usize, actor: i32, target: i32, holder: Option<i32>, off: bool) -> bool {
        let class = if holder.is_some() { events::LEASH } else { events::UNLEASH };
        if !self.listens_for(class) { return false; }
        let Some(id) = self.entities[level].player_connection(actor) else { return false };
        let Some(player) = self.player(id) else { return true };
        let Some(entity) = self.entities[level].get(target) else { return true };
        let (uuid, old) = (entity.uuid, entity.leash.and_then(|l| l.holder()));
        let mut fields = vec![Player(player.uuid()), Entity("entity", uuid), Hand(off)];
        if let Some(holder) = holder {
            let uuid = if holder == actor { player.uuid() } else if let Some(e) = self.entities[level].get(holder) { e.uuid } else { return true };
            fields.push(Entity("holder", uuid));
        } else { fields.push(Enum("reason", "org/bukkit/event/entity/EntityUnleashEvent$UnleashReason", "PLAYER_UNLEASH")); }
        let held = player.held_in(i32::from(off));
        let cancelled = self.smp(class, &fields).cancelled;
        let Some(entity) = self.entities[level].get(target).filter(|e| !e.removed && e.uuid == uuid) else { return true };
        let current = entity.leash.and_then(|l| l.holder());
        if cancelled || current != old || self.player(id).is_none_or(|p| p.level_index() != level || p.held_in(i32::from(off)) != held) {
            if let Some(peer) = self.peers.get(&id) { send(&peer.commands, play::set_entity_link(target, current.unwrap_or(0))); }
            self.resync_action(id, level, &[]);
            return true;
        }
        false
    }

    pub(in crate::game) fn cancel_menu_button(&mut self, id: ConnectionId, menu: i32, button: i32) -> bool {
        if self.listens_for(events::ENCHANT) && self.cancel_enchant(id, menu, button) { return true; }
        if self.listens_for(events::LECTERN) && let Some((uuid, level, pos, book)) = self.with_player(id, |p, _, shared| {
            p.lectern_take(menu, button, shared).map(|(pos, book)| (p.uuid(), p.level_index(), pos, book))
        }).flatten() {
            let result = self.smp(events::LECTERN, &[Player(uuid), Block("block", level, pos), Stack("book", &book)]);
            if result.cancelled || self.shared.world.levels[level].lectern(pos).and_then(|l| l.book.as_ref()) != Some(&book) {
                self.resync_action(id, level, &[pos]);
                return true;
            }
        }
        false
    }
    pub(in crate::game) fn cancel_portal_enter(&mut self, level: usize, uuid: u128, kind: PortalKind, pos: Pos) -> bool {
        let world = &self.shared.world.levels[level];
        if portal_kind(world.block(pos)) != Some(kind) || kind == PortalKind::Gateway && !world.gateway_open(pos) { return true; }
        let loc = Location { world: level, position: pos.map(f64::from), rotation: [0.0; 2] };
        self.smp(events::PORTAL_ENTER, &[Entity("entity", uuid), At("location", loc), Enum("portalType", "org/bukkit/PortalType", portal_type(kind))]).cancelled
            || portal_kind(self.shared.world.levels[level].block(pos)) != Some(kind)
    }

    fn create_portal_event(&mut self, level: usize, actor: Option<u128>, reason: &str, changes: &[(Pos, BlockState, u32)]) -> bool {
        let mut proposed = Vec::with_capacity(changes.len());
        let mut previous = std::collections::HashMap::new();
        for &(pos, state, flags) in changes {
            let entry = previous.entry(pos).or_insert_with(|| (self.shared.world.levels[level].block(pos), flags, proposed.len()));
            entry.1 = flags;
            if entry.2 == proposed.len() { proposed.push((pos, describe_block(state))); }
            else { proposed[entry.2].1 = describe_block(state); }
        }
        let mut fields = vec![World(level), Blocks(level, &proposed), Enum("reason", "org/bukkit/event/world/PortalCreateEvent$CreateReason", reason)];
        if let Some(uuid) = actor { fields.push(Entity("entity", uuid)); }
        let out = self.smp(events::CREATE, &fields);
        let world = &mut self.shared.world.levels[level];
        if out.cancelled || previous.iter().any(|(&pos, &(state, _, _))| world.block(pos) != state) { return false; }
        let apply = |world: &mut Level, pos, state, flags| {
            if reason == "END_PLATFORM" { world.destroy_block(pos, true, UPDATE_LIMIT); }
            world.set_block(pos, state, flags);
        };
        if let Some(blocks) = out.blocks {
            if blocks.is_empty() && !changes.is_empty() { return false; }
            for (pos, id) in blocks {
                if let Some(state) = BlockState::from_id(id) { apply(world, pos, state, previous.get(&pos).map_or(UPDATE_ALL, |v| v.1)); }
            }
        } else {
            for &(pos, state, flags) in changes { apply(world, pos, state, flags); }
        }
        true
    }

    fn make_end_platform(&mut self, actor: u128, level: usize, mut origin: Pos) -> bool {
        origin[1] -= 1;
        if !self.listens_for(events::CREATE) {
            self.shared.world.create_end_platform(level, origin);
            return true;
        }
        let mut changes = Vec::new();
        self.shared.world.end_platform_blocks(level, origin, |_, pos, state| changes.push((pos, state, UPDATE_ALL)));
        self.create_portal_event(level, Some(actor), "END_PLATFORM", &changes)
    }

    fn portal_event(&mut self, uuid: u128, player: bool, kind: PortalKind, trip: Portal) -> Option<Portal> {
        if !self.listens_for(if player { events::PLAYER_PORTAL } else { events::ENTITY_PORTAL }) { return Some(trip); }
        let result = self.with_plugins(|vm, game| vm.portal_event(game, uuid, player, portal_cause(kind), trip));
        let trip = match result { Change::Cancel => return None, Change::Keep => trip, Change::Replace(new) => new };
        let world = self.shared.world.levels.get(trip.to.world)?;
        if world.name == NETHER && !self.shared.world.rules.boolean(calcite_data::game_rule_ids::ALLOW_ENTERING_NETHER_USING_PORTALS) { return None; }
        Some(trip)
    }

    pub(in crate::game) fn resolve_nether(&mut self, uuid: u128, player: bool, from: Location, traveler: &Traveler) -> Option<(PortalExit, Option<[f32; 2]>)> {
        let trip = self.shared.world.nether_target(from, traveler.spectator)?;
        let target = self.portal_event(uuid, player, PortalKind::Nether, trip)?;
        let capture = self.listens_for(events::CREATE);
        let site = self.shared.world.portal_site(from.world, traveler, &target, capture)?;
        if !site.changes.is_empty() && !self.create_portal_event(site.level, Some(uuid), "NETHER_PAIR", &site.changes) { return None; }
        let exit = self.shared.world.finish_portal_exit(from.world, traveler, site);
        let rotation = (target.to.rotation != from.rotation).then_some(target.to.rotation);
        Some((exit, rotation))
    }

    pub(in crate::game) fn review_player_exit(&mut self, id: ConnectionId, kind: PortalKind, mut travel: PortalTravel) -> Option<PortalTravel> {
        let player = self.player(id)?;
        let uuid = player.uuid();
        let from = Location { world: player.level_index(), position: player.position(), rotation: player.rotation() };
        let transition = &mut travel.transition;
        let rotation = absolute_rotation(from.rotation, transition.rotation, transition.relatives);
        let to = Location { world: transition.level, position: transition.position, rotation };
        let create = kind == PortalKind::End && !player.is_spectator() && self.shared.world.levels[to.world].name == END;
        let target = self.portal_event(uuid, true, kind, Portal { from, to, search: 0, creation: 0, create })?;
        if self.player(id)?.level_index() != from.world { return None; }
        transition.level = target.to.world;
        transition.position = target.to.position;
        if target.to.rotation != rotation { transition.rotation = target.to.rotation; transition.relatives = Relatives::DELTA; }
        if let Some(ticket) = &mut travel.ticket { ticket.level = target.to.world; }
        if target.create && kind == PortalKind::End && self.shared.world.levels[target.to.world].name == END {
            let mut origin = target.to.position.map(|v| v.floor() as i32);
            origin[1] += 1;
            if !self.make_end_platform(uuid, target.to.world, origin) { return None; }
            self.send_level_events(target.to.world);
        }
        Some(travel)
    }

    pub(in crate::game) fn review_entity_exit(&mut self, level: usize, id: i32, used: crate::game::play::PortalUse) -> bool {
        use crate::game::entity_portals::{destination, nether_destination};
        let Some(entity) = self.entities[level].get(id).filter(|e| !e.removed) else { return false };
        let (traveler, pearl) = entity.portal_traveler(used);
        let uuid = entity.uuid;
        let from = Location { world: level, position: traveler.position, rotation: entity.body.rotation };
        let target = if used.kind == PortalKind::Nether {
            let Some((exit, rotation)) = self.resolve_nether(uuid, false, from, &traveler) else { return false };
            let mut target = nether_destination(exit);
            if let Some(rotation) = rotation { target.crossing.rotation = rotation; target.crossing.relatives = Relatives::DELTA; }
            target
        } else {
            let Some(mut target) = destination(&mut self.shared.world, level, &traveler, used, pearl) else { return false };
            let crossing = &mut target.crossing;
            let rotation = absolute_rotation(from.rotation, crossing.rotation, crossing.relatives);
            let to = Location { world: crossing.level, position: crossing.position, rotation };
            let trip = Portal { from, to, search: 0, creation: 0, create: target.built_platform };
            let Some(trip) = self.portal_event(uuid, false, used.kind, trip) else { return false };
            crossing.level = trip.to.world;
            crossing.position = trip.to.position;
            if rotation != trip.to.rotation { crossing.rotation = trip.to.rotation; crossing.relatives = Relatives::DELTA; }
            target.built_platform = trip.create && used.kind == PortalKind::End && self.shared.world.levels[crossing.level].name == END;
            if target.built_platform && !self.make_end_platform(uuid, crossing.level, crossing.position.map(|v| v.floor() as i32)) { return false; }
            target
        };
        let Some(entity) = self.entities[level].get_mut(id).filter(|e| !e.removed && e.uuid == uuid) else { return false };
        let mut effects = Vec::new();
        entity.complete_portal(&self.shared.world, level, target, &mut effects);
        self.apply_entity_effects(level, id, from.position, effects)
    }
    pub(in crate::game) fn craft_event(&mut self, id: ConnectionId, click: Option<calcite_plugins::InventoryClick>) -> Option<bool> {
        let (uuid, level, (menu, recipe, slots)) = self.with_player(id, |p, _, shared| {
            p.craft_snapshot(click.map(|c| c.id), shared).map(|snapshot| (p.uuid(), p.level_index(), snapshot))
        })??;
        let mut fields = vec![Player(uuid), Grid(&slots)];
        if let Some(recipe) = recipe { fields.push(Recipe(recipe)); }
        if let Some(click) = click { fields.push(Click(click)); }
        let result = self.smp(if click.is_some() { events::CRAFT } else { events::PREPARE }, &fields);
        if result.cancelled {
            self.resync_action(id, level, &[]);
            return Some(true);
        }
        if let Some(after) = result.slots {
            let ok = self.with_player(id, |p, commands, shared| p.apply_crafting(menu, &slots, after, commands, shared));
            if click.is_some() && ok != Some(true) { return Some(true); }
        }
        Some(false)
    }

    fn cancel_enchant(&mut self, id: ConnectionId, menu: i32, button: i32) -> bool {
        let Some((uuid, level, (mut offer, grid))) = self.with_player(id, |p, _, shared| {
            p.menu_enchantment(menu, button, shared).map(|offer| (p.uuid(), p.level_index(), offer))
        }).flatten() else { return false };
        let out = self.smp(events::ENCHANT, &[Player(uuid), Block("block", level, offer.pos), Stack("item", &offer.item), Grid(&grid),
            Int("amount", offer.cost), Int("button", button), Enchantments(&offer.chosen, offer.clue, offer.hint)]);
        if let Some(value) = out.amount { offer.cost = value.max(0); }
        if let Some(chosen) = out.enchants { offer.chosen = chosen; }
        if let Some(item) = out.item.and_then(|i| i.stack()) { offer.item = item; }
        if out.cancelled || self.player_mut(id).is_none_or(|p| p.level_index() != level || !p.approve_enchantment(menu, offer, &grid)) {
            self.resync_action(id, level, &[]);
            return true;
        }
        false
    }
    pub(in crate::game) fn extract_furnace(&mut self, id: ConnectionId, taken: Extraction) {
        let Some((uuid, level)) = self.player(id).map(|p| (p.uuid(), p.level_index())) else { return };
        let xp = taken.rewards.into_iter().map(|(count, rate)| self.recipe_reward(level, count, rate)).sum();
        let out = self.smp(events::EXTRACT, &[Player(uuid), Block("block", level, taken.pos), Material("itemType", taken.item), Int("count", taken.amount), Int("amount", xp)]);
        let reward = out.amount.unwrap_or(xp);
        if reward > 0 { self.award_experience(level, (taken.position, [0.0; 3]), reward); }
    }

    fn harvest_event(&mut self, uuid: u128, level: usize, pos: Pos, state: BlockState, main: bool, drops: Vec<ItemStack>) -> Option<Vec<ItemStack>> {
        let id = self.player_by_profile(uuid)?;
        let decision = self.smp(events::HARVEST, &[Player(uuid), Block("block", level, pos), Hand(!main), Drops(&drops)]);
        if decision.cancelled || self.shared.world.levels[level].block(pos) != state {
            self.resync_action(id, level, &[pos]);
            return None;
        }
        Some(decision.slots.map_or(drops, |items| items.into_iter().filter_map(|i| i.stack()).collect()))
    }
    pub(in crate::game) fn review_birth(&mut self, level: usize, parents: [i32; 2], mut child: crate::game::entities::Entity, breeder: Option<u128>, xp: Option<i32>) -> Option<Option<i32>> {
        let (id, uuid) = (child.id, child.uuid);
        self.settle_admitted(level, &mut child);
        self.entities[level].insert(child);
        let [Some(mother), Some(father)] = parents.map(|id| self.entities[level].get(id)) else { self.entities[level].forget(id); return None };
        let food = [mother, father].into_iter().filter_map(mob::state).filter_map(|m| m.kind.animal())
            .find(|a| a.love_cause == breeder).and_then(|a| a.bred_with.clone());
        let mut fields = vec![Entity("entity", uuid), Entity("mother", mother.uuid), Entity("father", father.uuid), Int("amount", xp.unwrap_or_default())];
        if let Some(owner) = breeder { fields.push(Entity("breeder", owner)); }
        if let Some(food) = &food { fields.push(Stack("bredWith", food)); }
        let out = self.smp(events::BREED, &fields);
        if out.cancelled || parents.into_iter().chain([id]).any(|id| self.entities[level].get(id).is_none_or(|e| !e.is_alive())) {
            self.entities[level].forget(id);
            return None;
        }
        Some(out.amount.or(xp).filter(|&value| value > 0))
    }

    pub(in crate::game) fn admit_birth(&mut self, level: usize, id: i32) -> bool {
        let Some(child) = self.entities[level].get(id) else { return false };
        if self.finish_admission(level, id, child.definition().name, Some("BREEDING")).is_none() { return false; }
        self.start_admitted(level, id, None);
        true
    }
    pub(in crate::game) fn experience_event(&mut self, id: ConnectionId, amount: i32) -> i32 {
        let Some(p) = self.player(id) else { return amount };
        if amount == 0 || !self.shared.world.levels[p.level_index()].plugin_events.smp.xp { return amount; }
        self.smp(events::XP, &[Player(p.uuid()), Int("amount", amount)]).amount.unwrap_or(amount)
    }

    pub(in crate::game) fn give_orb_experience(&mut self, id: ConnectionId, amount: i32) {
        let points = self.experience_event(id, amount);
        if let Some(player) = self.player_mut(id) && let Some(volume) = player.give_experience_points(points) {
            let (level, pos) = (player.level_index(), player.position());
            self.play_sound(level, &crate::game::sounds::LEVEL_UP, pos, volume, crate::game::sounds::LEVEL_UP_PITCH);
        }
        self.level_event(id);
    }

    pub(in crate::game) fn level_event(&mut self, id: ConnectionId) {
        let Some(player) = self.player_mut(id) else { return };
        let new = player.experience_level();
        let old = std::mem::replace(&mut player.reported_level, new);
        if old == new { return; }
        let (uuid, level) = (player.uuid(), player.level_index());
        if self.shared.world.levels[level].plugin_events.smp.level {
            self.smp(events::LEVEL, &[Player(uuid), Int("old", old), Int("new", new)]);
        }
    }

    pub(in crate::game) fn advancement_events(&mut self, id: ConnectionId, reward: &mut crate::game::play::PendingReward) {
        if let Some(announcement) = &reward.announcement && let Some(p) = self.player(id) {
            let message = announcement.as_ref().map(calcite_plugins::Message::from_tag);
            let out = self.smp(events::DONE, &[Player(p.uuid()), Advancement(&reward.definition().name), Announcement(message.as_ref())]);
            if let Some(changed) = out.announcement { reward.announcement = Some(changed.as_ref().map(super::component)); }
        }
        reward.experience = self.experience_event(id, reward.experience);
    }

    pub(in crate::game) fn toggle_glide(&mut self, id: ConnectionId, glide: bool) {
        let Some(player) = self.player(id).filter(|p| p.fall_flying() != glide) else { return };
        let cancelled = self.smp(events::GLIDE, &[Entity("entity", player.uuid()), Flag("gliding", glide)]).cancelled;
        if let Some(p) = self.player_mut(id) {
            if cancelled {
                p.commit_glide(glide);
                p.commit_glide(!glide);
            } else { p.commit_glide(glide); }
        }
    }
    pub(in crate::game) fn item_damage_event(&mut self, uuid: u128, stack: &ItemStack, original: i32, amount: i32) -> Option<i32> {
        let out = self.smp(events::WEAR, &[Player(uuid), Stack("item", stack), Int("amount", amount), Int("originalDamage", original)]);
        (!out.cancelled).then_some(out.amount.unwrap_or(amount))
    }

    pub(in crate::game) fn wear_equipment(&mut self, id: ConnectionId, level: usize, slot: EquipmentSlot, stack: ItemStack, original: i32, amount: i32) {
        let Some(uuid) = self.player(id).map(PlayListener::uuid) else { return };
        let changed = self.item_damage_event(uuid, &stack, original, amount);
        if let Some(value) = changed.filter(|&n| n != 0) {
            let mut others = Vec::new();
            self.with_scored_player(id, &mut others, |p, commands, shared, scores| {
                p.commit_wear(slot, &stack, value, &mut crate::game::play::Arena { commands, shared, scores });
            });
            self.broadcast_from(id, &others);
        }
        if changed != Some(amount) { self.resync_action(id, level, &[]); }
    }
    pub(in crate::game) fn change_weather(&mut self, level: usize, cause: &str, mut next: calcite_plugins::Weather) {
        let sky = &self.shared.world.weather;
        let (rain, thunder) = (sky.raining(), sky.thundering());
        if rain != next.raining && self.listens_for(events::WEATHER)
            && self.with_plugins(|vm, game| vm.cancel_weather(game, level, false, next.raining, cause)) {
            next.raining = rain;
            next.rain_ticks = 0;
            next.clear_ticks = 0;
        }
        if thunder != next.thundering && self.listens_for(events::THUNDER)
            && self.with_plugins(|vm, game| vm.cancel_weather(game, level, true, next.thundering, cause)) {
            next.thundering = thunder;
            next.thunder_ticks = 0;
            next.clear_ticks = 0;
        }
        self.shared.world.weather.set(next.clear_ticks, next.rain_ticks, next.thunder_ticks, next.raining, next.thundering);
    }

    pub(in crate::game) fn capacity_event(&mut self, uuid: u128, name: &str, full: bool) -> Option<calcite_protocol::Component> {
        const KEY: &str = "multiplayer.disconnect.server_full";
        if self.listens_for(events::FULL) {
            let message = crate::game::text::Text::translatable(KEY, Vec::new()).into_tag();
            let default = calcite_plugins::Message::from_tag(&message);
            match self.with_plugins(|vm, game| vm.full_check(game, uuid, name, full, default)) {
                Change::Cancel => return None,
                Change::Replace(message) => return Some(calcite_protocol::Component::Tag(super::component(&message))),
                Change::Keep => {}
            }
        }
        full.then(|| crate::game::translatable(KEY))
    }
    pub(in crate::game) fn bed_enter(&mut self, id: ConnectionId, level: usize, bed: &crate::game::play::BedRest) -> bool {
        let Some(uuid) = self.player(id).map(PlayListener::uuid) else { return false };
        let rules = [bed.behavior.can_sleep, bed.behavior.can_set_spawn].map(|rule| {
            if rule.holds(bed.dark) { "ALLOWED" } else if rule == calcite_data::BedTime::Never { "NEVER" } else { "TOO_MUCH_LIGHT" }
        });
        let message = bed.message.as_ref().map(calcite_plugins::Message::from_tag);
        let decision = self.with_plugins(|vm, game| vm.enter_bed(game, uuid, level, bed.pos, bed.result, rules, message));
        let accepted = self.with_player(id, |p, commands, shared| p.level_index() == level && p.apply_bed(bed, decision, commands, shared)).unwrap_or(false);
        if !accepted { self.resync_action(id, level, &[bed.pos]); }
        accepted
    }

    pub(in crate::game) fn cancel_bed_leave(&mut self, id: ConnectionId, forceful: bool) -> bool {
        let Some(p) = self.player(id) else { return false };
        let level = p.level_index();
        if !self.shared.world.levels[level].plugin_events.smp.bed_leave { return false; }
        let Some(pos) = p.sleeping_block() else { return false };
        let out = self.smp(events::BED_LEAVE, &[Player(p.uuid()), Block("block", level, pos), Flag("spawn", false)]);
        if !forceful && out.cancelled {
            self.resync_action(id, level, &[pos]);
            return true;
        }
        false
    }
    pub(in crate::game) fn smp(&mut self, class: &str, fields: &[Field<'_>]) -> Outcome {
        if !self.listens_for(class) { return Outcome::default(); }
        self.with_plugins(|vm, game| vm.smp_event(game, class, fields))
    }

    pub(in crate::game) fn resync_action(&mut self, id: ConnectionId, level: usize, blocks: &[Pos]) {
        self.with_player(id, |player, commands, shared| {
            if player.level_index() != level { return; }
            for &pos in blocks { player.resend_block(commands, &shared.world.levels[level], pos); }
            player.resync_menu(commands, shared);
        });
    }

    pub(in crate::game) fn review_bucket(&mut self, id: ConnectionId, request: &UseItemRequest) -> Option<Option<ItemStack>> {
        if !self.listens_for(events::EMPTY) && !self.listens_for(events::FILL) { return Some(None); }
        let player = self.player(id)?;
        let stack = player.held_in(request.hand);
        let Some((hit, pos, item)) = player.bucket_intent(&self.shared, request, &stack) else { return Some(None) };
        let (uuid, level) = (player.uuid(), player.level_index());
        let fill = stack.item == calcite_data::empty_bucket();
        let class = if fill { events::FILL } else { events::EMPTY };
        if !self.listens_for(class) { return Some(None); }
        let before = self.shared.world.levels[level].block(pos);
        let clicked = self.shared.world.levels[level].block(hit.pos);
        let result = ItemStack::new(item, 1, Patch::default());
        let out = self.smp(class, &[
            Player(uuid), Block("block", level, pos), Block("clicked", level, hit.pos), Face(hit.direction.offset()),
            Material("bucket", stack.item), Stack("item", &result), Hand(request.hand != 0),
        ]);
        if out.cancelled || self.player(id).is_none_or(|p| p.level_index() != level || p.held_in(request.hand) != stack)
            || self.shared.world.levels[level].block(pos) != before || self.shared.world.levels[level].block(hit.pos) != clicked {
            self.resync_action(id, level, &[hit.pos, pos, hit.direction.relative(hit.pos)]);
            return None;
        }
        Some(out.item.and_then(|item| item.stack()).filter(|s| s != &result))
    }

    pub(in crate::game) fn review_mob_bucket(&mut self, level: usize, id: i32, actor: &mob::Interactor<'_>, result: &mut mob::Interacted) -> bool {
        let Some(Effect::Bucketed(_, _, item)) = result.effects.iter_mut().find(|e| matches!(e, Effect::Bucketed(..))) else { return true };
        let Some(entity) = self.entities[level].get(id) else { return false };
        let uuid = entity.uuid;
        let out = self.smp(events::BUCKET_ENTITY, &[
            Player(actor.uuid), Entity("entity", uuid), Stack("original", actor.held), Stack("item", item), Hand(!actor.main_hand),
        ]);
        let Some(player) = self.player_by_uuid(actor.uuid) else { return false };
        let Some(entity) = self.entities[level].get(id).filter(|e| !e.removed && e.uuid == uuid) else { return false };
        if out.cancelled || self.player(player).is_none_or(|p| p.level_index() != level || p.held_in(i32::from(!actor.main_hand)) != *actor.held) {
            for packet in crate::game::tracking::entity_pairing(entity, None) { send(&self.peers[&player].commands, packet); }
            self.resync_action(player, level, &[]);
            return false;
        }
        if let Some(changed) = out.item.and_then(|i| i.stack()) { **item = changed; }
        true
    }
}
