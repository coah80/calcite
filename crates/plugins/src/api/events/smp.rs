use super::{Change, Execution, Member, Plugins, Result, Sender, Server, Value, arg};
use crate::{BlockState, Item, Location, Message};

use calcite_items::ItemStack;

type Pos = [i32; 3];
pub const EMPTY: &str = "org/bukkit/event/player/PlayerBucketEmptyEvent";
pub const FILL: &str = "org/bukkit/event/player/PlayerBucketFillEvent";
pub const BUCKET_ENTITY: &str = "org/bukkit/event/player/PlayerBucketEntityEvent";
pub const MOVE: &str = "org/bukkit/event/inventory/InventoryMoveItemEvent";
pub const SPREAD: &str = "org/bukkit/event/block/BlockSpreadEvent";
pub const DISPENSE: &str = "org/bukkit/event/block/BlockDispenseEvent";
pub const TREE: &str = "org/bukkit/event/world/StructureGrowEvent";
pub const MULTI: &str = "org/bukkit/event/block/BlockMultiPlaceEvent";
pub const FORM: &str = "org/bukkit/event/block/BlockFormEvent";
pub const INTERACT: &str = "org/bukkit/event/entity/EntityInteractEvent";
pub const PRIME: &str = "org/bukkit/event/block/TNTPrimeEvent";
pub const DESTROY: &str = "org/bukkit/event/vehicle/VehicleDestroyEvent";
pub const DAMAGE: &str = "org/bukkit/event/vehicle/VehicleDamageEvent";
pub const ENTER: &str = "org/bukkit/event/vehicle/VehicleEnterEvent";
pub const EXIT: &str = "org/bukkit/event/vehicle/VehicleExitEvent";
pub const SHEAR: &str = "org/bukkit/event/player/PlayerShearEntityEvent";
pub const LEASH: &str = "org/bukkit/event/entity/PlayerLeashEntityEvent";
pub const UNLEASH: &str = "org/bukkit/event/player/PlayerUnleashEntityEvent";
pub const LECTERN: &str = "org/bukkit/event/player/PlayerTakeLecternBookEvent";
pub const PLAYER_PORTAL: &str = "org/bukkit/event/player/PlayerPortalEvent";
pub const ENTITY_PORTAL: &str = "org/bukkit/event/entity/EntityPortalEvent";
pub const PORTAL_ENTER: &str = "org/bukkit/event/entity/EntityPortalEnterEvent";
pub const CREATE: &str = "org/bukkit/event/world/PortalCreateEvent";
pub const CRAFT: &str = "org/bukkit/event/inventory/CraftItemEvent";
pub const PREPARE: &str = "org/bukkit/event/inventory/PrepareItemCraftEvent";
pub const ENCHANT: &str = "org/bukkit/event/enchantment/EnchantItemEvent";
pub const EXTRACT: &str = "org/bukkit/event/inventory/FurnaceExtractEvent";
pub const GROW: &str = "org/bukkit/event/block/BlockGrowEvent";
pub const HARVEST: &str = "org/bukkit/event/player/PlayerHarvestBlockEvent";
pub const TAME: &str = "org/bukkit/event/entity/EntityTameEvent";
pub const BREED: &str = "org/bukkit/event/entity/EntityBreedEvent";
pub const XP: &str = "org/bukkit/event/player/PlayerExpChangeEvent";
pub const LEVEL: &str = "org/bukkit/event/player/PlayerLevelChangeEvent";
pub const DONE: &str = "org/bukkit/event/player/PlayerAdvancementDoneEvent";
pub const WEAR: &str = "org/bukkit/event/player/PlayerItemDamageEvent";
pub const GLIDE: &str = "org/bukkit/event/entity/EntityToggleGlideEvent";
pub const WEATHER: &str = "org/bukkit/event/weather/WeatherChangeEvent";
pub const THUNDER: &str = "org/bukkit/event/weather/ThunderChangeEvent";
pub const FULL: &str = "io/papermc/paper/event/player/PlayerServerFullCheckEvent";
pub const BED_ENTER: &str = "org/bukkit/event/player/PlayerBedEnterEvent";
pub const BED_LEAVE: &str = "org/bukkit/event/player/PlayerBedLeaveEvent";

pub(super) const CLICK: &str = "org/bukkit/event/inventory/InventoryClickEvent";
const BUCKET: &str = "org/bukkit/event/player/PlayerBucketEvent";
const VEHICLE: &str = "org/bukkit/event/vehicle/VehicleEvent";
const WEATHER_EVENT: &str = "org/bukkit/event/weather/WeatherEvent";
const INVENTORY: &str = "org/bukkit/event/inventory/InventoryEvent";
const ENTITY_TELEPORT: &str = "org/bukkit/event/entity/EntityTeleportEvent";

pub(crate) fn native(class: &str) -> bool {
    matches!(class, BED_ACTION | BED_RULE | BED_PROBLEM | BUCKET | VEHICLE | WEATHER_EVENT | INVENTORY | ENTITY_TELEPORT | EMPTY | FILL | BUCKET_ENTITY | MOVE | SPREAD | DISPENSE | TREE | MULTI | FORM | INTERACT | PRIME | DESTROY | DAMAGE | ENTER | EXIT | SHEAR | LEASH | UNLEASH | LECTERN | PLAYER_PORTAL | ENTITY_PORTAL | PORTAL_ENTER | CREATE | CRAFT | PREPARE | ENCHANT | EXTRACT | GROW | HARVEST | TAME | BREED | XP | LEVEL | DONE | WEAR | GLIDE | WEATHER | THUNDER | FULL | BED_ENTER | BED_LEAVE)
}

pub(super) fn inherits(name: &str, target: &str) -> bool {
    match target {
        "org/bukkit/event/Cancellable" => native(name) && !matches!(name, PREPARE | XP | LEVEL | DONE | EXTRACT | FULL | VEHICLE | WEATHER_EVENT | INVENTORY),
        "org/bukkit/event/entity/EntityUnleashEvent" => name == UNLEASH,
        super::super::block_events::PLACE => name == MULTI,
        super::super::block_events::EXP | "org/bukkit/event/block/BlockEvent" if name == EXTRACT => true,
        super::movement::TELEPORT | super::movement::MOVE => name == PLAYER_PORTAL,
        ENTITY_TELEPORT => name == ENTITY_PORTAL,
        BUCKET => matches!(name, EMPTY | FILL),
        VEHICLE => matches!(name, ENTER | EXIT | DAMAGE | DESTROY),
        WEATHER_EVENT => matches!(name, WEATHER | THUNDER),
        CLICK | "org/bukkit/event/inventory/InventoryInteractEvent" => name == CRAFT,
        INVENTORY => matches!(name, CRAFT | PREPARE | ENCHANT),
        GROW => matches!(name, SPREAD | FORM),
        FORM => name == SPREAD,
        _ => false,
    }
}

fn weather_fields(index: usize, thunder: bool, next: bool, cause: &str) -> (&'static str, [Field<'_>; 3]) {
    let (event, ty) = if thunder { (THUNDER, "org/bukkit/event/weather/ThunderChangeEvent$Cause") } else { (WEATHER, "org/bukkit/event/weather/WeatherChangeEvent$Cause") };
    (event, [Field::World(index), Field::Flag("state", next), Field::Enum("cause", ty, cause)])
}

const BED_ACTION: &str = "io/papermc/paper/block/bed/BedEnterAction";
const BED_RULE: &str = "io/papermc/paper/block/bed/BedRuleResult";
const BED_PROBLEM: &str = "io/papermc/paper/block/bed/BedEnterProblem";

pub enum Field<'a> {
    Player(u128),
    Entity(&'static str, u128),
    World(usize),
    Block(&'static str, usize, Pos),
    State(usize, Pos, BlockState),
    Blocks(usize, &'a [(Pos, BlockState)]),
    Stack(&'static str, &'a ItemStack),
    Material(&'static str, u32),
    Hand(bool),
    Face(Pos),
    Vector([f64; 3]),
    At(&'static str, Location),
    Enum(&'static str, &'static str, &'a str),
    Int(&'static str, i32),
    Number(f64),
    Flag(&'static str, bool),
    Container(&'static str, usize, Pos, Option<(u128, usize)>),
    Advancement(&'a str),
    Announcement(Option<&'a Message>),
    Recipe(u16),
    Grid(&'a [Option<ItemStack>]),
    Click(crate::InventoryClick),
    Enchantments(&'a [(u32, i32)], i32, i32),
    Drops(&'a [ItemStack]),
}

#[derive(Default)]
pub struct Outcome {
    pub cancelled: bool,
    pub amount: Option<i32>,
    pub damage: Option<f64>,
    pub item: Option<Item>,
    pub velocity: Option<[f64; 3]>,
    pub state: Option<u16>,
    pub blocks: Option<Vec<(Pos, u16)>>,
    pub slots: Option<Vec<Item>>,
    pub enchants: Option<Vec<(u32, i32)>>,
    pub announcement: Option<Option<Message>>,
}

#[derive(Clone, Copy)]
pub struct Portal {
    pub from: Location,
    pub to: Location,
    pub search: i32,
    pub creation: i32,
    pub create: bool,
}

impl Plugins {
    pub fn cancel_weather(&mut self, server: &mut dyn Server, level: usize, thunder: bool, next: bool, cause: &str) -> bool {
        let (class, fields) = weather_fields(level, thunder, next, cause);
        self.smp_event(server, class, &fields).cancelled
    }

    pub fn smp_event(&mut self, server: &mut dyn Server, class: &str, fields: &[Field<'_>]) -> Outcome {
        self.event(server, class, |exec, event| {
            exec.smp_fields(event, fields)?;
            if class == MOVE {
                let key = if exec.field(event, "push").truth() { "source" } else { "destination" };
                exec.put(event, "initiator", exec.field(event, key))?;
            }
            if class == LECTERN {
                let state = exec.snapshot(exec.field(event, "block"), crate::api::worlds::SNAPSHOT)?;
                exec.put(event, "lectern", state)?;
            }
            if matches!(class, CRAFT | PREPARE | ENCHANT | LECTERN) { exec.smp_inventory(event, class, fields)?; }
            let announcement = exec.field(event, "announcement");
            let mut out = Outcome::default();
            if !exec.fire_checked(event)? || exec.cancelled(event) {
                out.cancelled = true;
                return Ok(out);
            }
            out.amount = exec.field(event, "amount").int().ok();
            if class == DONE && exec.field(event, "announcement") != announcement {
                let current = exec.field(event, "announcement");
                out.announcement = Some((current != Value::Null).then(|| exec.message(current)).transpose()?);
            }
            if matches!(class, CRAFT | PREPARE | ENCHANT | HARVEST) {
                let values = exec.field(event, if class == HARVEST { "drops" } else { "inventory" });
                out.slots = Some(exec.vm.heap.values(values)?.iter().map(|&v| exec.optional_item(v)).collect::<Result<Vec<_>>>()?);
            }
            if class == ENCHANT {
                let mut changed = Vec::new();
                for (key, number) in exec.pairs(exec.field(event, "enchants"))?.to_vec() {
                    let level = exec.adapt(number, "I")?.int()?;
                    if level > 0 { changed.push((exec.enchantment_id(key)?, level.min(255))); }
                }
                out.enchants = Some(changed);
                out.item = exec.optional_item(exec.field(event, "item")).ok();
            }
            if class == DAMAGE { out.damage = exec.field(event, "damage").number().ok().filter(|d| d.is_finite()); }
            if matches!(class, MOVE | DISPENSE | EMPTY | FILL | BUCKET_ENTITY) {
                out.item = exec.item_data(exec.field(event, "item")).ok().cloned();
            }
            if class == DISPENSE {
                out.velocity = exec.coordinates(exec.field(event, "velocity")).ok().filter(|v| v.iter().all(|n| n.is_finite()));
            }
            if matches!(class, TREE | CREATE) {
                let list = exec.field(event, "blocks");
                let snapshots = exec.vm.heap.values(list)?;
                let mut blocks = Vec::with_capacity(snapshots.len());
                for &snapshot in snapshots.iter() {
                    let pos = exec.position_from(&[snapshot])?;
                    let state = exec.state_id(exec.field(snapshot, "snapshot"))?;
                    blocks.push((pos, state));
                }
                out.blocks = Some(blocks);
            }
            if matches!(class, GROW | SPREAD | FORM) {
                out.state = exec.state_id(exec.field(exec.field(event, "newState"), "snapshot")).ok();
            }
            Ok(out)
        })
    }

    pub fn portal_event(&mut self, server: &mut dyn Server, id: u128, player: bool, cause: &str, trip: Portal) -> Change<Portal> {
        self.event(server, if player { PLAYER_PORTAL } else { ENTITY_PORTAL }, |exec, event| {
            use Field::*;
            exec.smp_fields(event, &[
                if player { Player(id) } else { Entity("entity", id) },
                At("from", trip.from), At("to", trip.to),
                Enum("cause", "org/bukkit/event/player/PlayerTeleportEvent$TeleportCause", cause),
                Enum("portalType", "org/bukkit/PortalType", match cause { "NETHER_PORTAL" => "NETHER", "END_PORTAL" => "ENDER", _ => "END_GATEWAY" }),
                Int("search", trip.search), Int("creation", trip.creation), Flag("create", trip.create),
            ])?;
            if !exec.fire_checked(event)? || exec.cancelled(event) { return Ok(Change::Cancel); }
            let Ok(to) = exec.event_location(exec.field(event, "to")) else { return Ok(Change::Cancel) };
            Ok(Change::Replace(Portal {
                from: exec.event_location(exec.field(event, "from")).unwrap_or(trip.from), to,
                search: exec.field(event, "search").int()?.clamp(0, 512),
                creation: exec.field(event, "creation").int()?.clamp(0, 128),
                create: exec.field(event, "create").truth(),
            }))
        })
    }

    pub fn enter_bed(&mut self, server: &mut dyn Server, player: u128, level: usize, pos: Pos, result: &str, rules: [&str; 2], message: Option<Message>) -> crate::Use {
        self.event(server, BED_ENTER, |exec, event| {
            exec.smp_fields(event, &[Field::Player(player), Field::Block("block", level, pos), Field::Enum("result", "org/bukkit/event/player/PlayerBedEnterEvent$BedEnterResult", result), Field::Enum("useBed", super::RESULT, "DEFAULT")])?;
            let action = exec.new_object(BED_ACTION)?;
            for (key, rule) in ["canSleep", "canSetSpawn"].into_iter().zip(rules) {
                let field = exec.enum_value(BED_RULE, rule)?;
                exec.put(action, key, field)?;
            }
            let problem = match result {
                "OTHER_PROBLEM" => Some("OTHER"),
                "TOO_FAR_AWAY" | "NOT_SAFE" | "OBSTRUCTED" | "EXPLOSION" => Some(result),
                _ => None,
            };
            if let Some(name) = problem {
                let value = exec.enum_value(BED_PROBLEM, name)?;
                exec.put(action, "problem", value)?;
            }
            if let Some(message) = message {
                let value = exec.component(message)?;
                exec.put(action, "errorMessage", value)?;
                if problem.is_some_and(|p| p != "EXPLOSION") { exec.put(exec.field(action, "problem"), "errorMessage", value)?; }
            }
            exec.put(event, "enterAction", action)?;
            exec.put(event, "cancelled", (rules[0] != "ALLOWED").into())?;
            if !exec.fire_checked(event)? { return Ok(crate::Use::Deny); }
            exec.event_use(event, "useBed")
        })
    }

    pub fn full_check(&mut self, server: &mut dyn Server, id: u128, name: &str, full: bool, message: Message) -> Change<Message> {
        self.event(server, FULL, |exec, event| {
            let uuid = exec.uuid(id)?;
            let name = exec.string(name.to_owned())?;
            let profile = exec.new_profile(uuid, name)?;
            let kick = exec.component(message)?;
            exec.put(event, "profile", profile)?;
            exec.put(event, "kick", kick)?;
            exec.put(event, "allow", (!full).into())?;
            exec.fire(event)?;
            if exec.field(event, "allow").truth() { return Ok(Change::Cancel); }
            Ok(Change::Replace(exec.message(exec.field(event, "kick"))?))
        })
    }
}

impl Execution<'_> {
    pub(in crate::api) fn multi_states(&mut self, event: Value, block: Value, first: Value, pos: Pos) -> Result<()> {
        let other = self.block_object(self.field(block, "world"), pos)?;
        let second = self.snapshot(other, crate::api::worlds::SNAPSHOT)?;
        let blocks = self.list(vec![first, second])?;
        self.put(event, "blocks", blocks)
    }

    fn smp_enchantment(&mut self, id: u32) -> Result<Value> {
        let Some(name) = calcite_data::registry("minecraft:enchantment").and_then(|r| r.name_of(id as usize)) else { return Ok(Value::Null) };
        self.registry_entry(crate::api::enchantments::ENCHANTMENT, name)
    }

    fn smp_inventory(&mut self, event: Value, class: &str, fields: &[Field<'_>]) -> Result<()> {
        let player = self.field(event, "player");
        let mut slots = Vec::new();
        let mut input = None;
        for field in fields {
            match field {
                Field::Grid(grid) => {
                    for stack in *grid {
                        slots.push(match stack.as_ref().and_then(Item::from_stack) { Some(item) => self.item_value(item)?, None => Value::Null });
                    }
                }
                Field::Click(click) => input = Some(*click),
                _ => {}
            }
        }
        let (kind, holder) = match class {
            LECTERN => {
                slots.push(self.field(event, "book"));
                ("LECTERN", self.field(event, "lectern"))
            }
            ENCHANT => ("ENCHANTING", player),
            _ if slots.len() == 10 => ("WORKBENCH", player),
            _ => ("CRAFTING", player),
        };
        let data = crate::vm::Data::Values(slots);
        let top = if matches!(class, CRAFT | PREPARE) {
            let top = self.allocate(crate::api::inventory::CRAFT_GRID, data)?;
            let ty = self.enum_value("org/bukkit/event/inventory/InventoryType", kind)?;
            self.put(top, "type", ty)?;
            self.put(top, "recipe", self.field(event, "recipe"))?;
            self.put(top, "holder", holder)?;
            top
        } else { self.block_inventory_object(holder, kind, false, data)? };
        let title = self.string(match class { LECTERN => "Lectern", ENCHANT => "Enchant", _ => "Crafting" })?;
        let view = self.build_view(player, top, title)?;
        self.inventory_event(event, view)?;
        if let Some(click) = input {
            let id = self.id(player)?;
            let cursor = self.server()?.item(id, 499).unwrap_or_else(Item::empty);
            let stack = self.optional_item(self.vm.heap.values(top)?[0])?;
            self.populate_click(event, click, &stack, &cursor, top, 0, "RESULT")?;
        }
        Ok(())
    }
    pub(in crate::api) fn cancel_plugin_weather(&mut self, index: usize, old: crate::Weather, new: crate::Weather) -> Result<bool> {
        for (thunder, before, after) in [(false, old.raining, new.raining), (true, old.thundering, new.thundering)] {
            if before == after { continue; }
            let (class, fields) = weather_fields(index, thunder, after, "PLUGIN");
            if !self.vm.listens(class) { continue; }
            let event = self.new_object(class)?;
            self.smp_fields(event, &fields)?;
            if !self.fire_checked(event)? || self.cancelled(event) { return Ok(true); }
        }
        Ok(false)
    }
    fn smp_fields(&mut self, event: Value, fields: &[Field<'_>]) -> Result<()> {
        use Field::*;
        for field in fields {
            let (key, value) = match *field {
                Player(id) => ("player", self.sender(Sender::Player(id))?),
                Entity(key, id) => (key, self.entity_value(id)?),
                World(index) => ("world", self.world_value(index)?),
                Block(key, index, pos) => {
                    let world = self.world_value(index)?;
                    (key, self.block_object(world, pos)?)
                }
                State(index, pos, ref state) => {
                    let world = self.world_value(index)?;
                    let block = self.block_object(world, pos)?;
                    self.put(event, "block", block)?;
                    ("newState", self.state_snapshot(block, state.clone())?)
                }
                Blocks(index, blocks) => {
                    let world = self.world_value(index)?;
                    let mut states = Vec::with_capacity(blocks.len());
                    for (pos, state) in blocks {
                        let block = self.block_object(world, *pos)?;
                        states.push(self.state_snapshot(block, state.clone())?);
                    }
                    ("blocks", self.list(states)?)
                }
                Stack(key, stack) => {
                    let Some(item) = Item::from_stack(stack) else { continue };
                    (key, self.item_value(item)?)
                }
                Material(key, id) => {
                    let Some(name) = calcite_data::registry("minecraft:item").and_then(|r| r.name_of(id as usize)) else { continue };
                    (key, self.material(name)?)
                }
                Hand(off) => ("hand", self.enum_value("org/bukkit/inventory/EquipmentSlot", if off { "OFF_HAND" } else { "HAND" })?),
                Face(delta) => ("face", self.face(delta)?),
                Vector(v) => ("velocity", self.vector(v)?),
                At(key, loc) => (key, self.location_object(loc, None)?),
                Enum(key, class, name) => (key, self.enum_value(class, name)?),
                Int(key, n) => (key, Value::Int(n)),
                Number(n) => ("damage", Value::Double(n)),
                Flag(key, on) => (key, on.into()),
                Container(key, index, pos, entity) => {
                    let inventory = if let Some((id, slots)) = entity {
                        let holder = self.entity_value(id)?;
                        let kind = if slots == 5 { "HOPPER" } else { "CHEST" };
                        let data = crate::BlockInventory { world: index, block: kind, first: pos, second: None, slots, vehicle: Some(id) };
                        self.block_inventory_object(holder, kind, false, crate::vm::Data::Container(Box::new(data)))?
                    } else {
                        let world = self.world_value(index)?;
                        let block = self.block_object(world, pos)?;
                        let holder = self.snapshot(block, crate::api::worlds::SNAPSHOT)?;
                        self.block_inventory(holder, "getInventory")?
                    };
                    (key, inventory)
                }
                Advancement(name) => ("advancement", self.advancement_value(name)?),
                Grid(_) | Click(_) => continue,
                Announcement(message) => ("announcement", match message { Some(message) => self.component(message.clone())?, None => Value::Null }),
                Drops(stacks) => {
                    let mut items = Vec::with_capacity(stacks.len());
                    for stack in stacks { if let Some(item) = Item::from_stack(stack) { items.push(self.item_value(item)?); } }
                    ("drops", self.list(items)?)
                }
                Enchantments(entries, clue, hint) => {
                    let mut values = Vec::new();
                    for &(id, level) in entries {
                        let key = self.smp_enchantment(id)?;
                        let number = self.boxed("java/lang/Integer", Value::Int(level))?;
                        values.push((key, number));
                    }
                    if clue >= 0 {
                        let enchantment = self.smp_enchantment(clue as u32)?;
                        self.put(event, "hint", enchantment)?;
                    }
                    self.put(event, "hintLevel", Value::Int(hint))?;
                    ("enchants", self.allocate("java/util/LinkedHashMap", crate::vm::Data::Map(values))?)
                }
                Recipe(id) => {
                    let data = calcite_data::recipes();
                    self.put(event, "repair", matches!(data.rule(id), calcite_data::CraftingRule::Repair).into())?;
                    ("recipe", self.crafting_recipe(&data.recipe(id).name, data.rule(id), None)?)
                }
            };
            self.put(event, key, value)?;
        }
        Ok(())
    }

    pub(super) fn smp_event_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        if self.vm.heap.class(this).ok() == Some(BED_ENTER) && matches!(m.name, "setUseBed" | "setCancelled") {
            let choice = if m.name == "setUseBed" { arg(args, 0)? }
                else if arg(args, 0)?.truth() { self.enum_value(super::RESULT, "DENY")? }
                else if self.event_use(this, "useBed")? == crate::Use::Deny { self.enum_value(super::RESULT, "DEFAULT")? }
                else { self.field(this, "useBed") };
            self.put(this, "useBed", choice)?;
            let allowed = self.text(self.field(self.field(this, "enterAction"), "canSleep"))? == "ALLOWED";
            let cancelled = match self.event_use(this, "useBed")? { crate::Use::Deny => true, crate::Use::Allow => false, crate::Use::Default => !allowed };
            self.put(this, "cancelled", cancelled.into())?;
            return Ok(Some(Value::Null));
        }
        let key = match m.name {
            "getItemStack" | "getItem" | "getEntityBucket" => "item",
            "getOriginalBucket" => "original",
            "getBucket" => "bucket",
            "getBlockClicked" => "clicked",
            "getBlockFace" => "face",
            "getHand" => "hand",
            "getSource" => "source",
            "getDestination" => "destination",
            "getInitiator" => "initiator",
            "getVelocity" => "velocity",
            "getNewState" => "newState",
            "getLocation" => "location",
            "getBlocks" | "getReplacedBlockStates" => "blocks",
            "getSpecies" => "species",
            "isFromBonemeal" => "bonemeal",
            "getPrimingEntity" => "primingEntity",
            "getPrimingBlock" => "primingBlock",
            "getVehicle" => "vehicle",
            "getEntered" => "entered",
            "getExited" => "exited",
            "getAttacker" => "attacker",
            "isCancellable" => "cancellable",
            "getDamage" if m.class == DAMAGE => "damage",
            "getDamage" | "getAmount" | "getExperience" | "getExpToDrop" | "getExpLevelCost" => "amount",
            "getOriginalDamage" => "originalDamage",
            "getLeashHolder" => "holder",
            "getLectern" => "lectern",
            "getBook" => "book",
            "getFrom" => "from",
            "getTo" => "to",
            "getCause" => "cause",
            "getPortalType" => "portalType",
            "getReason" => "reason",
            "getSearchRadius" => "search",
            "getCreationRadius" => "creation",
            "getCanCreatePortal" | "canCreatePortal" => "create",
            "getRecipe" => "recipe",
            "getInventory" => "inventory",
            "getWhoClicked" | "getEnchanter" => "player",
            "getView" => "view",

            "getEnchantBlock" => "block",
            "whichButton" => "button",
            "getEnchantsToAdd" => "enchants",
            "getEnchantmentHint" => "hint",
            "getLevelHint" => "hintLevel",
            "getItemsHarvested" | "getDrops" => "drops",
            "getHarvestedBlock" => "block",
            "isRepair" => "repair",
            "getItemType" => "itemType",
            "getItemAmount" => "count",
            "getOwner" => "owner",
            "getMother" => "mother",
            "getFather" => "father",
            "getBreeder" => "breeder",
            "getBredWith" => "bredWith",
            "getOldLevel" => "old",
            "getNewLevel" => "new",
            "getAdvancement" => "advancement",
            "message" if args.is_empty() => "announcement",
            "message" => { self.put(this, "announcement", arg(args, 0)?)?; return Ok(Some(Value::Null)); }
            "isGliding" => "gliding",
            "toWeatherState" | "toThunderState" => "state",
            "getBed" => "block",
            "enterAction" | "canSleep" | "canSetSpawn" | "problem" | "errorMessage" | "useBed" => m.name,
            "success" if m.class == BED_RULE => return Ok(Some((self.text(this)? == "ALLOWED").into())),
            "getBedEnterResult" => "result",
            "shouldSetSpawnLocation" => "spawn",
            "getPlayerProfile" => "profile",
            "kickMessage" => "kick",
            "isAllowed" => "allow",
            "deny" => {
                self.put(this, "kick", arg(args, 0)?)?;
                self.put(this, "allow", false.into())?;
                return Ok(Some(Value::Null));
            }
            _ => {
                let key = match m.name {
                    "setItem" | "setItemStack" | "setEntityBucket" => "item",
                    "setVelocity" => "velocity",
                    "setDamage" if m.class == DAMAGE => "damage",
                    "setDamage" | "setAmount" | "setExperience" | "setExpToDrop" | "setExpLevelCost" => "amount",
                    "setFrom" => "from",
                    "setTo" => "to",
                    "setSearchRadius" => "search",
                    "setCreationRadius" => "creation",
                    "setCanCreatePortal" => "create",
                    "setSpawnLocation" => "spawn",
                    "allow" => "allow",
                    _ => return Ok(None),
                };
                self.put(this, key, arg(args, 0)?)?;
                return Ok(Some(Value::Null));
            }
        };
        Ok(Some(self.field(this, key)))
    }
}
