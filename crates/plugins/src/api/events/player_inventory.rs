use super::{Change, FOOD};
use crate::api::{enums::SLOT, interact, inventory::{CRAFT_INVENTORY, Window, click::local_slot, view::{OPEN, CLOSE, CLICK, TYPE}}};
use crate::java::arg;
use crate::vm::{Data, Execution, Member, Result, Value};
use crate::{Item, Message, Plugins, Sender, Server, Use};
use Value::{Int, Null};

pub const DRAG: &str = "org/bukkit/event/inventory/InventoryDragEvent";
pub const ANVIL: &str = "org/bukkit/event/inventory/PrepareAnvilEvent";
pub const DROP: &str = "org/bukkit/event/player/PlayerDropItemEvent";
pub const PICKUP: &str = "org/bukkit/event/entity/EntityPickupItemEvent";
pub const PLAYER_PICKUP: &str = "org/bukkit/event/player/PlayerPickupItemEvent";
pub const ARROW: &str = "org/bukkit/event/player/PlayerPickupArrowEvent";
pub const SWAP: &str = "org/bukkit/event/player/PlayerSwapHandItemsEvent";
pub const CONSUME: &str = "org/bukkit/event/player/PlayerItemConsumeEvent";
pub const BREAK: &str = "org/bukkit/event/player/PlayerItemBreakEvent";
pub const DAMAGE: &str = "org/bukkit/event/block/BlockDamageEvent";

pub(super) fn cancellable(name: &str) -> bool {
    matches!(name, DROP | PICKUP | PLAYER_PICKUP | ARROW | SWAP | CONSUME | DAMAGE | DRAG)
}

#[derive(Default)]
pub struct Hooks {
    pub menus: bool,
    pub drag: bool,
    pub anvil: bool,
    pub drop: bool,
    pub pickup: bool,
    pub mob_pickup: bool,
    pub swap: bool,
    pub consume: bool,
    pub broken: bool,
    pub food: bool,
    pub damage: bool,
}

const MENUS: [&str; 5] = [OPEN, CLOSE, CLICK, DRAG, ANVIL];

impl Plugins {
    pub fn inventory_hooks(&self) -> Hooks {
        let mob_pickup = self.listens(PICKUP);
        Hooks {
            menus: MENUS.iter().any(|class| self.listens(class)),
            drag: self.listens(DRAG),
            anvil: self.listens(ANVIL),
            drop: self.listens(DROP),
            pickup: mob_pickup || self.listens(PLAYER_PICKUP) || self.listens(ARROW),
            mob_pickup,
            swap: self.listens(SWAP),
            consume: self.listens(CONSUME),
            broken: self.listens(BREAK),
            food: self.listens(FOOD),
            damage: self.listens(DAMAGE),
        }
    }

    pub fn open_container(&mut self, server: &mut dyn Server, uuid: u128, id: i32, kind: &str, size: i32, title: Message) -> bool {
        let Some(owner) = MENUS.iter().find_map(|class| self.bindings.events.handlers.get(*class)?.first().map(|h| h.owner)) else { return true };
        self.attempt(Some(server), owner, OPEN, |exec| {
            let player = exec.sender(Sender::Player(uuid))?;
            let top = exec.menu_inventory(uuid, id, kind, size)?;
            let title = exec.component(title)?;
            let view = exec.build_view(player, top, title)?;
            let event = exec.new_object(OPEN)?;
            exec.inventory_event(event, view)?;
            if !exec.fire_checked(event)? || exec.cancelled(event) || exec.vm.bindings.windows.contains_key(&uuid) {
                return Ok(false);
            }
            exec.vm.bindings.windows.insert(uuid, Window { owner, id, view, top, handle: Null, size });
            exec.put(player, "opened", view)?;
            Ok(true)
        }).unwrap_or(false)
    }

    pub fn close_container(&mut self, server: &mut dyn Server, uuid: u128, id: i32, reason: &str) {
        if self.bindings.windows.get(&uuid).is_some_and(|window| window.id == id) {
            self.inventory_closed(server, uuid, reason);
        } else if id == 0 && !self.bindings.windows.contains_key(&uuid) {
            self.event(server, CLOSE, |exec, event| {
                exec.player_view(event, uuid)?;
                let cause = exec.enum_value("org/bukkit/event/inventory/InventoryCloseEvent$Reason", reason)?;
                exec.put(event, "reason", cause)?;
                exec.fire(event)
            });
        }
    }

    pub fn drag_items(&mut self, server: &mut dyn Server, uuid: u128, single: bool, old: Item, cursor: Item, slots: &[(i32, Item)]) -> Change<Item> {
        let window = self.bindings.windows.get(&uuid).copied();
        let size = window.map_or(5, |w| w.size);
        self.event(server, DRAG, |exec, event| {
            exec.player_view(event, uuid)?;
            let mut raw = Vec::with_capacity(slots.len());
            let mut local = Vec::with_capacity(slots.len());
            let mut entries = Vec::with_capacity(slots.len());
            for (index, item) in slots {
                let key = exec.boxed("java/lang/Integer", Int(*index))?;
                raw.push(key);
                let slot = local_slot(*index, size, window.is_none());
                if !local.contains(&slot) { local.push(slot); }
                entries.push((key, exec.item_value(item.clone())?));
            }
            let raw = exec.set(raw)?;
            let local = local.into_iter().map(|n| exec.boxed("java/lang/Integer", Int(n))).collect::<Result<_>>()?;
            let local = exec.set(local)?;
            let items = exec.allocate("java/util/LinkedHashMap", Data::Map(entries))?;
            let kind = exec.enum_value("org/bukkit/event/inventory/DragType", if single { "SINGLE" } else { "EVEN" })?;
            exec.put(event, "raw", raw)?;
            exec.put(event, "local", local)?;
            exec.put(event, "items", items)?;
            exec.put(event, "type", kind)?;
            exec.event_stack(event, "old", old)?;
            exec.event_stack(event, "cursor", cursor)?;
            if !exec.fire_checked(event)? || exec.cancelled(event)
                || exec.vm.bindings.windows.get(&uuid).map(|w| w.view) != window.map(|w| w.view)
            {
                return Ok(Change::Cancel);
            }
            Ok(Change::Replace(exec.optional_item(exec.field(event, "cursor"))?))
        })
    }

    pub fn prepare_anvil(&mut self, server: &mut dyn Server, uuid: u128, result: Item) -> Change<Item> {
        self.event(server, ANVIL, |exec, event| {
            exec.player_view(event, uuid)?;
            exec.event_stack(event, "result", result)?;
            exec.fire(event)?;
            Ok(Change::Replace(exec.optional_item(exec.field(event, "result"))?))
        })
    }

    pub fn cancel_physical(&mut self, server: &mut dyn Server, uuid: u128, level: usize, pos: [i32; 3]) -> bool {
        self.event(server, interact::EVENT, |exec, event| {
            let player = exec.sender(Sender::Player(uuid))?;
            let world = exec.world_value(level)?;
            let block = exec.block_object(world, pos)?;
            let action = exec.enum_value(interact::ACTION, "PHYSICAL")?;
            let face = exec.face([0; 3])?;
            exec.prepare_interact(event, &[player, action, Null, block, face, Null, Null])?;
            Ok(!exec.fire_checked(event)? || exec.event_use(event, "blockUse")? == Use::Deny)
        })
    }

    pub fn cancel_drop(&mut self, server: &mut dyn Server, uuid: u128, item: u128) -> bool {
        self.event(server, DROP, |exec, event| {
            exec.player_field(event, uuid)?;
            let item = exec.entity_value(item)?;
            exec.put(event, "item", item)?;
            Ok(!exec.fire_checked(event)? || exec.cancelled(event))
        })
    }

    pub fn cancel_pickup(&mut self, server: &mut dyn Server, collector: u128, player: bool, item: u128, remaining: i32, arrow: Option<u128>) -> bool {
        let legacy = if arrow.is_some() { ARROW } else { PLAYER_PICKUP };
        let classes = if player { &[legacy, PICKUP][..] } else { &[PICKUP][..] };
        classes.iter().any(|class| self.event(server, class, |exec, event| {
            if *class == PICKUP {
                let entity = exec.entity_value(collector)?;
                exec.put(event, "entity", entity)?;
            } else {
                exec.player_field(event, collector)?;
            }
            let item = exec.entity_value(item)?;
            exec.put(event, "item", item)?;
            exec.put(event, "remaining", Int(remaining))?;
            if let Some(id) = arrow {
                let value = exec.entity_value(id)?;
                exec.put(event, "arrow", value)?;
            }
            Ok(!exec.fire_checked(event)? || exec.cancelled(event))
        }))
    }

    pub fn swap_hands(&mut self, server: &mut dyn Server, uuid: u128) -> Change<(Item, Item)> {
        self.event(server, SWAP, |exec, event| {
            exec.player_field(event, uuid)?;
            let main = exec.server()?.selected_slot(uuid);
            for (key, slot) in [("main", 40), ("off", main)] {
                let item = exec.server()?.item(uuid, slot).unwrap_or_else(Item::empty);
                let stack = exec.item_value(item)?;
                exec.put(event, key, stack)?;
            }
            if !exec.fire_checked(event)? || exec.cancelled(event) { return Ok(Change::Cancel); }
            Ok(Change::Replace((exec.optional_item(exec.field(event, "main"))?, exec.optional_item(exec.field(event, "off"))?)))
        })
    }

    pub fn consume_item(&mut self, server: &mut dyn Server, uuid: u128, item: Item, offhand: bool) -> Change<(Item, Option<Item>)> {
        self.event(server, CONSUME, |exec, event| {
            exec.player_field(event, uuid)?;
            exec.event_stack(event, "item", item)?;
            let hand = exec.enum_value(SLOT, if offhand { "OFF_HAND" } else { "HAND" })?;
            exec.put(event, "hand", hand)?;
            if !exec.fire_checked(event)? || exec.cancelled(event) { return Ok(Change::Cancel); }
            let replacement = exec.field(event, "replacement");
            let replacement = (replacement != Null).then(|| exec.optional_item(replacement)).transpose()?;
            Ok(Change::Replace((exec.optional_item(exec.field(event, "item"))?, replacement)))
        })
    }

    pub fn item_broken(&mut self, server: &mut dyn Server, uuid: u128, item: Item) {
        self.event(server, BREAK, |exec, event| {
            exec.player_field(event, uuid)?;
            exec.event_stack(event, "item", item)?;
            exec.fire(event)
        });
    }

    pub fn food_change(&mut self, server: &mut dyn Server, uuid: u128, food: i32, item: Option<Item>) -> Change<i32> {
        self.event(server, FOOD, |exec, event| {
            let player = exec.sender(Sender::Player(uuid))?;
            exec.put(event, "entity", player)?;
            exec.put(event, "food", Int(food))?;
            if let Some(item) = item { exec.event_stack(event, "item", item)?; }
            if !exec.fire_checked(event)? || exec.cancelled(event) { return Ok(Change::Cancel); }
            Ok(Change::Replace(exec.field(event, "food").int()?.clamp(0, 20)))
        })
    }

    pub fn block_damage(&mut self, server: &mut dyn Server, uuid: u128, level: usize, pos: [i32; 3], face: [i32; 3], instant: bool) -> Change<bool> {
        self.event(server, DAMAGE, |exec, event| {
            exec.set_block_event(event, uuid, level, pos)?;
            let (_, item) = exec.held_item(uuid, false)?;
            let face = exec.face(face)?;
            exec.put(event, "face", face)?;
            exec.put(event, "item", item)?;
            exec.put(event, "instant", instant.into())?;
            if !exec.fire_checked(event)? || exec.cancelled(event) { return Ok(Change::Cancel); }
            Ok(Change::Replace(exec.field(event, "instant").truth()))
        })
    }
}

impl Execution<'_> {
    fn player_field(&mut self, event: Value, uuid: u128) -> Result<()> {
        let player = self.sender(Sender::Player(uuid))?;
        self.put(event, "player", player)
    }

    fn player_view(&mut self, event: Value, uuid: u128) -> Result<()> {
        let player = self.sender(Sender::Player(uuid))?;
        let view = self.current_view(player)?;
        self.inventory_event(event, view)
    }

    pub(in crate::api) fn menu_inventory(&mut self, uuid: u128, menu: i32, kind: &str, size: i32) -> Result<Value> {
        let top = self.allocate(CRAFT_INVENTORY, Data::Id(uuid))?;
        let ty = self.enum_value(TYPE, kind)?;
        self.put(top, "menuId", Int(menu))?;
        self.put(top, "size", Int(size))?;
        self.put(top, "type", ty)?;
        Ok(top)
    }

    fn event_stack(&mut self, event: Value, key: &str, item: Item) -> Result<()> {
        let value = if item.is_empty() { Null } else { self.item_value(item)? };
        self.put(event, key, value)
    }

    pub(super) fn player_inventory_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        let class = self.vm.heap.class(this).unwrap_or(m.class);
        let key = match (class, m.name) {
            (DRAG, "getRawSlots") => "raw",
            (DRAG, "getInventorySlots") => "local",
            (DRAG, "getNewItems") => "items",
            (DRAG, "getOldCursor") => return self.item_value(self.optional_item(self.field(this, "old"))?).map(Some),
            (DRAG, "getCursor" | "setCursor") => "cursor",
            (DRAG | ANVIL, "getView") => "view",
            (DRAG | ANVIL, "getInventory") => "inventory",
            (DRAG, "getWhoClicked") => "player",
            (DROP, "getItemDrop") | (BREAK, "getBrokenItem") | (PICKUP | PLAYER_PICKUP | ARROW, "getItem") | (DAMAGE, "getItemInHand") => "item",
            (ARROW, "getArrow") => "arrow",
            (PICKUP | PLAYER_PICKUP | ARROW, "getRemaining") => "remaining",
            (SWAP, "getMainHandItem" | "setMainHandItem") => "main",
            (SWAP, "getOffHandItem" | "setOffHandItem") => "off",
            (CONSUME, "getHand") => "hand",
            (CONSUME, "getItem") => return self.item_value(self.optional_item(self.field(this, "item"))?).map(Some),
            (CONSUME, "setItem") => "item",
            (CONSUME, "getReplacement" | "setReplacement") => "replacement",
            (DAMAGE, "getInstaBreak" | "setInstaBreak") => "instant",
            (DAMAGE, "getBlockFace") => "face",
            (ANVIL, "getResult" | "setResult") => "result",
            _ => return Ok(None),
        };
        if m.name.starts_with("set") {
            self.put(this, key, arg(args, 0)?)?;
            return Ok(Some(Null));
        }
        Ok(Some(self.field(this, key)))
    }
}
