use super::{Change, Data, Execution, Member, Plugins, Result, Sender, Server, Value, CHUNK_LOAD, CHUNK_UNLOAD};
use crate::{BlockState, Item, Location, java::arg};

type Pos = [i32; 3];
pub const HANGING_PLACE: &str = "org/bukkit/event/hanging/HangingPlaceEvent";
pub const HANGING_BREAK: &str = "org/bukkit/event/hanging/HangingBreakEvent";
pub const HANGING_REMOVER: &str = "org/bukkit/event/hanging/HangingBreakByEntityEvent";
pub const ENTITIES_LOAD: &str = "org/bukkit/event/world/EntitiesLoadEvent";
pub const ENTITY_EXPLODE: &str = "org/bukkit/event/entity/EntityExplodeEvent";
pub const BLOCK_EXPLODE: &str = "org/bukkit/event/block/BlockExplodeEvent";
pub const EXTEND: &str = "org/bukkit/event/block/BlockPistonExtendEvent";
pub const RETRACT: &str = "org/bukkit/event/block/BlockPistonRetractEvent";
pub const CHANGE: &str = "org/bukkit/event/entity/EntityChangeBlockEvent";
pub const BURN: &str = "org/bukkit/event/block/BlockBurnEvent";
pub const IGNITE: &str = "org/bukkit/event/block/BlockIgniteEvent";
pub const FLOW: &str = "org/bukkit/event/block/BlockFromToEvent";
pub const FADE: &str = "org/bukkit/event/block/BlockFadeEvent";
pub const DECAY: &str = "org/bukkit/event/block/LeavesDecayEvent";
pub const SPAWN: &str = "org/bukkit/event/entity/CreatureSpawnEvent";
pub const TARGET: &str = "org/bukkit/event/entity/EntityTargetEvent";
pub const LIVING_TARGET: &str = "org/bukkit/event/entity/EntityTargetLivingEntityEvent";
pub const LAUNCH: &str = "org/bukkit/event/entity/ProjectileLaunchEvent";
pub const HIT: &str = "org/bukkit/event/entity/ProjectileHitEvent";
pub const SHOOT: &str = "org/bukkit/event/entity/EntityShootBowEvent";
pub const SPLASH: &str = "org/bukkit/event/entity/PotionSplashEvent";
pub const FISH: &str = "org/bukkit/event/player/PlayerFishEvent";
pub const UNLOAD: &str = "org/bukkit/event/world/WorldUnloadEvent";
pub const REGISTER: &str = "com/destroystokyo/paper/event/brigadier/CommandRegisteredEvent";
pub const ENTITY_SPAWN: &str = "org/bukkit/event/entity/EntitySpawnEvent";
pub const PISTON: &str = "org/bukkit/event/block/BlockPistonEvent";

pub(crate) fn cancellable(class: &str) -> bool {
    matches!(class, HANGING_PLACE | HANGING_BREAK | HANGING_REMOVER | ENTITY_EXPLODE | BLOCK_EXPLODE | EXTEND | RETRACT | PISTON | CHANGE | BURN | IGNITE | FLOW | FADE | DECAY | SPAWN | ENTITY_SPAWN | TARGET | LIVING_TARGET | LAUNCH | HIT | SHOOT | SPLASH | FISH | UNLOAD | REGISTER)
}

pub enum BlockAction<'a> {
    Piston { extending: bool, sticky: bool, direction: Pos, blocks: &'a [Pos] },
    Change(u128, BlockState),
    Burn(Pos),
    Ignite(&'static str, Option<Pos>, Option<u128>),
    Flow(Pos),
    Fade(BlockState),
    Decay,
}

impl BlockAction<'_> {
    pub fn class(&self) -> &'static str {
        match self {
            Self::Piston { extending: true, .. } => EXTEND,
            Self::Piston { .. } => RETRACT,
            Self::Change(..) => CHANGE,
            Self::Burn(_) => BURN,
            Self::Ignite(..) => IGNITE,
            Self::Flow(_) => FLOW,
            Self::Fade(_) => FADE,
            Self::Decay => DECAY,
        }
    }
}

pub struct Shot<'a> {
    pub shooter: u128,
    pub projectile: u128,
    pub bow: &'a calcite_items::ItemStack,
    pub ammo: &'a calcite_items::ItemStack,
    pub offhand: bool,
    pub force: f32,
    pub consume: bool,
}

impl Plugins {
    pub fn explosion_event(&mut self, server: &mut dyn Server, location: Location, source: Option<u128>, original: Option<BlockState>, result: &str, yield_: f32, blocks: &mut Vec<Pos>) -> Change<f32> {
        let class = if source.is_some() { ENTITY_EXPLODE } else { BLOCK_EXPLODE };
        self.event(server, class, |exec, event| {
            let world = exec.world_value(location.world)?;
            if let Some(id) = source {
                exec.event_entity(event, "entity", id)?;
                let at = exec.location_object(location, None)?;
                exec.put(event, "location", at)?;
            } else {
                let block = exec.block_object(world, location.position.map(|v| v.floor() as i32))?;
                exec.put(event, "block", block)?;
                let snapshot = if let Some(state) = original {
                    exec.state_snapshot(block, state)?
                } else { exec.snapshot(block, crate::api::worlds::SNAPSHOT)? };
                exec.put(event, "exploded", snapshot)?;
            }
            let list = exec.event_blocks(world, blocks)?;
            exec.put(event, "blocks", list)?;
            exec.put(event, "yield", Value::Float(yield_))?;
            exec.event_enum(event, "result", "org/bukkit/ExplosionResult", result)?;
            exec.fire(event)?;
            if exec.cancelled(event) { return Ok(Change::Cancel); }
            blocks.clear();
            for &block in exec.vm.heap.values(list)?.iter() {
                if exec.field(block, "world") == world && let Ok(pos) = exec.position_from(&[block]) {
                    blocks.push(pos);
                }
            }
            Ok(Change::Replace(exec.field(event, "yield").float()?))
        })
    }

    pub fn block_action(&mut self, server: &mut dyn Server, level: usize, pos: Pos, action: BlockAction<'_>) -> Change<u16> {
        self.event(server, action.class(), |exec, event| {
            let world = exec.world_value(level)?;
            let block = exec.block_object(world, pos)?;
            exec.put(event, "block", block)?;
            match action {
                BlockAction::Piston { extending, sticky, direction, blocks } => {
                    let list = exec.event_blocks(world, blocks)?;
                    exec.put(event, "blocks", list)?;
                    exec.put(event, "sticky", sticky.into())?;
                    let face = exec.face(direction)?;
                    exec.put(event, "direction", face)?;
                    if !extending {
                        let position = std::array::from_fn(|i| f64::from(pos[i] + 2 * direction[i]));
                        let at = exec.location_object(Location { world: level, position, rotation: [0.; 2] }, None)?;
                        exec.put(event, "retract", at)?;
                    }
                }
                BlockAction::Change(id, state) => {
                    exec.event_entity(event, "entity", id)?;
                    let material = exec.material(state.kind)?;
                    let data = exec.block_data(state)?;
                    exec.put(event, "to", material)?;
                    exec.put(event, "data", data)?;
                }
                BlockAction::Burn(from) => exec.source_block(event, world, from)?,
                BlockAction::Ignite(cause, from, id) => {
                    exec.event_enum(event, "cause", "org/bukkit/event/block/BlockIgniteEvent$IgniteCause", cause)?;
                    if let Some(from) = from { exec.source_block(event, world, from)?; }
                    if let Some(id) = id {
                        exec.event_entity(event, "igniter", id)?;
                        if exec.server()?.entity(id).is_some_and(|e| e.kind == "minecraft:player") {
                            exec.put(event, "player", exec.field(event, "igniter"))?;
                        }
                    }
                }
                BlockAction::Flow(to) => {
                    let target = exec.block_object(world, to)?;
                    exec.put(event, "toBlock", target)?;
                    let delta = std::array::from_fn(|i| to[i] - pos[i]);
                    let face = exec.face(if delta.iter().map(|n| n.abs()).sum::<i32>() == 1 { delta } else { [0; 3] })?;
                    exec.put(event, "direction", face)?;
                }
                BlockAction::Fade(state) => {
                    let snapshot = exec.state_snapshot(block, state)?;
                    exec.put(event, "newState", snapshot)?;
                }
                BlockAction::Decay => {}
            }
            exec.fire(event)?;
            if exec.cancelled(event) { return Ok(Change::Cancel); }
            let state = exec.field(event, "newState");
            if state != Value::Null { return Ok(Change::Replace(exec.state_id(exec.field(state, "snapshot"))?)); }
            Ok(Change::Keep)
        })
    }

    pub fn cancel_spawn(&mut self, server: &mut dyn Server, id: u128, reason: Option<&str>) -> bool {
        self.event(server, if reason.is_some() { SPAWN } else { LAUNCH }, |exec, event| {
            exec.spawn_event(event, id, reason)
        })
    }

    pub fn target_event(&mut self, server: &mut dyn Server, id: u128, target: Option<u128>, reason: &str) -> Change<Option<u128>> {
        self.event(server, LIVING_TARGET, |exec, event| {
            exec.event_entity(event, "entity", id)?;
            if let Some(target) = target { exec.event_entity(event, "target", target)?; }
            exec.event_enum(event, "reason", "org/bukkit/event/entity/EntityTargetEvent$TargetReason", reason)?;
            exec.fire(event)?;
            if exec.cancelled(event) { return Ok(Change::Cancel); }
            Ok(Change::Replace(exec.id(exec.field(event, "target")).ok()))
        })
    }

    pub fn cancel_hit(&mut self, server: &mut dyn Server, id: u128, level: usize, hit: Option<u128>, block: Option<(Pos, Pos)>) -> bool {
        self.event(server, HIT, |exec, event| {
            exec.event_entity(event, "entity", id)?;
            exec.hit_fields(event, level, hit, block)?;
            exec.fire(event)?;
            Ok(exec.cancelled(event))
        })
    }

    pub fn shoot_event(&mut self, server: &mut dyn Server, shot: Shot<'_>) -> Change<(u128, bool)> {
        self.event(server, SHOOT, |exec, event| {
            exec.event_entity(event, "entity", shot.shooter)?;
            exec.event_entity(event, "projectile", shot.projectile)?;
            for (key, stack) in [("bow", shot.bow), ("ammo", shot.ammo)] {
                if let Some(item) = Item::from_stack(stack) {
                    let value = exec.item_value(item)?;
                    exec.put(event, key, value)?;
                }
            }
            exec.event_enum(event, "hand", "org/bukkit/inventory/EquipmentSlot", if shot.offhand { "OFF_HAND" } else { "HAND" })?;
            exec.put(event, "force", Value::Float(shot.force))?;
            exec.put(event, "consume", shot.consume.into())?;
            exec.fire(event)?;
            if exec.cancelled(event) { return Ok(Change::Cancel); }
            Ok(Change::Replace((exec.id(exec.field(event, "projectile"))?, exec.field(event, "consume").truth())))
        })
    }

    pub fn splash_event(&mut self, server: &mut dyn Server, id: u128, level: usize, hit: Option<u128>, block: Option<(Pos, Pos)>, targets: &mut Vec<(u128, f64)>) -> bool {
        self.event(server, SPLASH, |exec, event| {
            exec.event_entity(event, "entity", id)?;
            exec.hit_fields(event, level, hit, block)?;
            let mut values = Vec::with_capacity(targets.len() * 2);
            for &(uuid, scale) in targets.iter() {
                values.extend([exec.entity_value(uuid)?, Value::Double(scale)]);
            }
            let affected = exec.list(values)?;
            exec.put(event, "affected", affected)?;
            exec.fire(event)?;
            if exec.cancelled(event) { return Ok(true); }
            targets.clear();
            for pair in exec.vm.heap.values(affected)?.chunks_exact(2) {
                if let Ok(id) = exec.id(pair[0]) { targets.push((id, pair[1].number()?)); }
            }
            Ok(false)
        })
    }

    pub fn fish_event(&mut self, server: &mut dyn Server, player: u128, hook: u128, caught: Option<u128>, state: &str, exp: i32) -> Change<i32> {
        self.event(server, FISH, |exec, event| {
            let sender = exec.sender(Sender::Player(player))?;
            exec.put(event, "player", sender)?;
            exec.event_entity(event, "hook", hook)?;
            if let Some(id) = caught { exec.event_entity(event, "caught", id)?; }
            exec.event_enum(event, "state", "org/bukkit/event/player/PlayerFishEvent$State", state)?;
            exec.put(event, "experience", Value::Int(exp))?;
            exec.fire(event)?;
            if exec.cancelled(event) { return Ok(Change::Cancel); }
            Ok(Change::Replace(exec.field(event, "experience").int()?))
        })
    }

    pub fn hanging_place(&mut self, server: &mut dyn Server, id: u128, player: u128, hit: crate::BlockHit, offhand: bool, stack: &calcite_items::ItemStack) -> bool {
        self.event(server, HANGING_PLACE, |exec, event| {
            exec.event_entity(event, "entity", id)?;
            exec.event_entity(event, "player", player)?;
            let world = exec.world_value(hit.world)?;
            let block = exec.block_object(world, hit.block)?;
            let face = exec.face(hit.face)?;
            exec.put(event, "block", block)?;
            exec.put(event, "face", face)?;
            exec.event_enum(event, "hand", crate::api::enums::SLOT, if offhand { "OFF_HAND" } else { "HAND" })?;
            if let Some(item) = Item::from_stack(stack) {
                let value = exec.item_value(item)?;
                exec.put(event, "item", value)?;
            }
            exec.fire(event)?;
            Ok(exec.cancelled(event))
        })
    }

    pub fn hanging_break(&mut self, server: &mut dyn Server, id: u128, cause: &str, remover: Option<u128>) -> bool {
        let class = if remover.is_some() { HANGING_REMOVER } else { HANGING_BREAK };
        self.event(server, class, |exec, event| {
            exec.event_entity(event, "entity", id)?;
            if let Some(remover) = remover { exec.event_entity(event, "remover", remover)?; }
            exec.event_enum(event, "cause", "org/bukkit/event/hanging/HangingBreakEvent$RemoveCause", cause)?;
            exec.fire(event)?;
            Ok(exec.cancelled(event))
        })
    }

    pub fn entities_loaded(&mut self, server: &mut dyn Server, level: usize, (x, z): (i32, i32), ids: &[u128]) {
        self.event(server, ENTITIES_LOAD, |exec, event| {
            let world = exec.world_value(level)?;
            let chunk = exec.chunk_object(world, x, z)?;
            let entities = ids.iter().map(|&id| exec.entity_value(id)).collect::<Result<Vec<_>>>()?;
            let entities = exec.list(entities)?;
            exec.put(event, "world", world)?;
            exec.put(event, "chunk", chunk)?;
            exec.put(event, "entities", entities)?;
            exec.fire(event)
        });
    }

    pub fn chunk_event(&mut self, server: &mut dyn Server, level: usize, chunk: (i32, i32), new: Option<bool>) -> bool {
        self.event(server, if new.is_some() { CHUNK_LOAD } else { CHUNK_UNLOAD }, |exec, event| {
            exec.allow_async_work();
            exec.chunk_fields(event, level, chunk, new, true)?;
            Ok(!exec.field(event, "saveChunk").truth())
        })
    }
}

impl Execution<'_> {
    pub(super) fn state_snapshot(&mut self, block: Value, state: BlockState) -> Result<Value> {
        let snapshot = self.copy_object(block, crate::api::worlds::SNAPSHOT)?;
        let data = self.block_data(state)?;
        self.put(snapshot, "snapshot", data)?;
        Ok(snapshot)
    }

    fn event_entity(&mut self, event: Value, key: &str, id: u128) -> Result<()> {
        let entity = self.entity_value(id)?;
        self.put(event, key, entity)
    }

    fn event_enum(&mut self, event: Value, key: &str, class: &str, name: &str) -> Result<()> {
        let value = self.enum_value(class, name)?;
        self.put(event, key, value)
    }

    fn event_blocks(&mut self, world: Value, positions: &[Pos]) -> Result<Value> {
        let blocks = positions.iter().map(|&pos| self.block_object(world, pos)).collect::<Result<_>>()?;
        self.list(blocks)
    }

    fn source_block(&mut self, event: Value, world: Value, pos: Pos) -> Result<()> {
        let block = self.block_object(world, pos)?;
        self.put(event, "source", block)
    }

    fn hit_fields(&mut self, event: Value, level: usize, hit: Option<u128>, block: Option<(Pos, Pos)>) -> Result<()> {
        if let Some(id) = hit { self.event_entity(event, "hitEntity", id)?; }
        if let Some((pos, face)) = block {
            let world = self.world_value(level)?;
            let block = self.block_object(world, pos)?;
            let face = self.face(face)?;
            self.put(event, "hitBlock", block)?;
            self.put(event, "hitFace", face)?;
        }
        Ok(())
    }

    pub(in crate::api) fn spawn_event(&mut self, event: Value, id: u128, reason: Option<&str>) -> Result<bool> {
        self.event_entity(event, "entity", id)?;
        if let Some(reason) = reason {
            self.event_enum(event, "reason", "org/bukkit/event/entity/CreatureSpawnEvent$SpawnReason", reason)?;
        }
        self.fire(event)?;
        Ok(self.cancelled(event))
    }

    fn chunk_fields(&mut self, event: Value, level: usize, (x,z): (i32,i32), new: Option<bool>, save: bool) -> Result<()> {
        let world = self.world_value(level)?;
        let chunk = self.chunk_object(world, x, z)?;
        self.put(event, "world", world)?;
        self.put(event, "chunk", chunk)?;
        self.put(event, "newChunk", new.unwrap_or_default().into())?;
        self.put(event, "saveChunk", save.into())?;
        self.fire(event)
    }

    pub(in crate::api) fn unload_world(&mut self, input: Value, save: bool) -> Result<bool> {
        let world = if self.vm.heap.class(input).ok() == Some("java/lang/String") { self.find_world(input)? } else { input };
        let Ok(level) = self.level_index(world) else { return Ok(false) };
        if !self.server()?.can_unload_world(level) || !self.vm.bindings.events.unloading.insert(level) { return Ok(false); }
        let result = self.finish_unload(world, level, save);
        self.vm.bindings.events.unloading.remove(&level);
        result
    }

    fn finish_unload(&mut self, world: Value, level: usize, save: bool) -> Result<bool> {
        let event = self.allocate(UNLOAD, Data::Empty)?;
        self.put(event, "world", world)?;
        self.fire(event)?;
        if self.cancelled(event) || !self.server()?.can_unload_world(level) { return Ok(false); }
        let mut skip = Vec::new();
        if self.vm.listens(CHUNK_UNLOAD) {
            for pos in self.server()?.loaded_chunks(level) {
                let event = self.allocate(CHUNK_UNLOAD, Data::Empty)?;
                self.chunk_fields(event, level, pos, None, save)?;
                if !self.field(event, "saveChunk").truth() { skip.push(pos); }
            }
        }
        Ok(self.server_mut()?.unload_world(level, save, &skip))
    }

    pub(super) fn world_event_api(&mut self, m: Member<'_>, event: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let key = match (m.class, m.name) {
            (ENTITY_EXPLODE | BLOCK_EXPLODE, "blockList") | (EXTEND | RETRACT, "getBlocks") => "blocks",
            (ENTITY_EXPLODE | BLOCK_EXPLODE, "getExplosionResult") => "result",
            (ENTITY_EXPLODE | BLOCK_EXPLODE, "getYield") => "yield",
            (BLOCK_EXPLODE, "getExplodedBlockState") => "exploded",
            (ENTITY_EXPLODE, "getLocation") => "location",
            (PISTON | EXTEND | RETRACT, "isSticky") => "sticky",
            (PISTON | EXTEND | RETRACT, "getDirection") | (FLOW, "getFace") => "direction",
            (RETRACT, "getRetractLocation") => "retract",
            (EXTEND, "getLength") => return Ok(Some(Value::Int(self.vm.heap.values(self.field(event, "blocks"))?.len() as i32))),
            (HANGING_PLACE, "getHand") => "hand",
            (HANGING_PLACE, "getBlockFace") => "face",
            (HANGING_PLACE, "getItemStack") => "item",
            (HANGING_BREAK | HANGING_REMOVER, "getCause") => "cause",
            (HANGING_REMOVER, "getRemover") => "remover",
            (CHANGE, "getTo") => "to",
            (CHANGE, "getBlockData") => "data",
            (BURN | IGNITE, "getIgnitingBlock") => "source",
            (IGNITE, "getIgnitingEntity") => "igniter",
            (IGNITE, "getCause") => "cause",
            (FLOW, "getToBlock") => "toBlock",
            (FADE, "getNewState") => "newState",
            (SPAWN, "getSpawnReason") | (TARGET | LIVING_TARGET, "getReason") => "reason",
            (SPAWN | ENTITY_SPAWN | LAUNCH, "getLocation") => {
                let loc = self.entity_location(self.field(event, "entity"))?;
                return self.location_object(loc, None).map(Some);
            }
            (TARGET | LIVING_TARGET, "getTarget") => "target",
            (HIT | SPLASH, "getHitEntity") => "hitEntity",
            (HIT | SPLASH, "getHitBlock") => "hitBlock",
            (HIT | SPLASH, "getHitBlockFace") => "hitFace",
            (SHOOT, "getProjectile") => "projectile",
            (SHOOT, "getForce") => "force",
            (SHOOT, "getBow") => "bow",
            (SHOOT, "getConsumable") => "ammo",
            (SHOOT | FISH, "getHand") => "hand",
            (SHOOT, "shouldConsumeItem") => "consume",
            (SPLASH, "getPotion") => "entity",
            (SPLASH, "getAffectedEntities" | "getIntensity" | "setIntensity") => return self.splash_method(event, m.name, args).map(Some),
            (FISH, "getCaught") => "caught",
            (FISH, "getHook") => "hook",
            (FISH, "getState") => "state",
            (FISH, "getExpToDrop") => "experience",
            (REGISTER, "getCommand") => "command",
            (REGISTER, "getBrigadierCommand") => "wrapper",
            (REGISTER, "getCommandLabel") => "label",
            (REGISTER, "getRoot") => "root",
            (REGISTER, "isRawCommand") => "raw",
            (REGISTER, "getLiteral") => "literal",
            (REGISTER, "getDefaultArgs") => "args",
            _ => {
                let key = match (m.class, m.name) {
                    (ENTITY_EXPLODE | BLOCK_EXPLODE, "setYield") => "yield",
                    (TARGET | LIVING_TARGET, "setTarget") => "target",
                    (SHOOT, "setConsumeItem") => "consume",
                    (SHOOT, "setProjectile") => "projectile",
                    (FISH, "setExpToDrop") => "experience",
                    (REGISTER, "setLiteral") => "literal",
                    (REGISTER, "setRawCommand") => "raw",
                    _ => return Ok(None),
                };
                self.put(event, key, arg(args, 0)?)?;
                return Ok(Some(Null));
            }
        };
        Ok(Some(self.field(event, key)))
    }

    fn splash_method(&mut self, event: Value, name: &str, args: &[Value]) -> Result<Value> {
        let affected = self.field(event, "affected");
        if name == "getAffectedEntities" {
            let entities = self.vm.heap.values(affected)?.iter().step_by(2).copied().collect();
            return self.list(entities);
        }
        let entity = arg(args, 0)?;
        let values = self.vm.heap.values_mut(affected)?;
        let index = values.chunks_exact(2).position(|pair| pair[0] == entity).map(|i| i * 2);
        if name == "getIntensity" { return Ok(index.map_or(Value::Double(0.), |i| values[i + 1])); }
        let scale = arg(args, 1)?.number()?.clamp(0., 1.);
        match index {
            Some(i) if scale <= 0. => { values.drain(i..i + 2); }
            Some(i) => values[i + 1] = Value::Double(scale),
            None if scale > 0. => values.extend([entity, Value::Double(scale)]),
            None => {}
        }
        Ok(Value::Null)
    }
}
