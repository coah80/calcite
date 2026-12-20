use super::{
    Window, invalid_slot,
    view::{CUSTOM, TYPE, inventory_type},
};
use crate::api::{BUKKIT, CRAFT_SERVER, PLAYER, SERVER, location::illegal};
use crate::{
    Item, MenuSpec,
    java::arg,
    vm::{Data, Execution, Member, Result, Value},
};
use calcite_items::{ItemCost, MerchantOffer};

pub(in crate::api) const MENU: &str = "org/bukkit/inventory/MenuType";
const TYPED: &str = "org/bukkit/inventory/MenuType$Typed";
const MERCHANT: &str = "org/bukkit/inventory/Merchant";
const ROWS: [&str; 6] = [
    "generic_9x1",
    "generic_9x2",
    "generic_9x3",
    "generic_9x4",
    "generic_9x5",
    "generic_9x6",
];
const STATIONS: [(&str, &str, &str); 8] = [
    ("openWorkbench", "WORKBENCH", "crafting_table"),
    ("openAnvil", "ANVIL", "anvil"),
    ("openCartographyTable", "CARTOGRAPHY", "cartography_table"),
    ("openGrindstone", "GRINDSTONE", "grindstone"),
    ("openLoom", "LOOM", "loom"),
    ("openSmithingTable", "SMITHING", "smithing_table"),
    ("openStonecutter", "STONECUTTER", "stonecutter"),
    ("openEnchanting", "ENCHANTING", "enchanting_table"),
];

const VIEW_CLASSES: &[(&str, &str)] = &[
    ("ANVIL", "org/bukkit/inventory/view/AnvilView"),
    ("BEACON", "org/bukkit/inventory/view/BeaconView"),
    ("BREWING", "org/bukkit/inventory/view/BrewingStandView"),
    ("CRAFTER", "org/bukkit/inventory/view/CrafterView"),
    ("ENCHANTING", "org/bukkit/inventory/view/EnchantmentView"),
    ("FURNACE", "org/bukkit/inventory/view/FurnaceView"),
    ("BLAST_FURNACE", "org/bukkit/inventory/view/FurnaceView"),
    ("SMOKER", "org/bukkit/inventory/view/FurnaceView"),
    ("LECTERN", "org/bukkit/inventory/view/LecternView"),
    ("LOOM", "org/bukkit/inventory/view/LoomView"),
    ("MERCHANT", "org/bukkit/inventory/view/MerchantView"),
    ("STONECUTTER", "org/bukkit/inventory/view/StonecutterView"),
];

pub(super) fn view_class(kind: &str) -> &'static str {
    VIEW_CLASSES
        .iter()
        .find(|&&(ty, _)| ty == kind)
        .map_or(super::view::CRAFT_VIEW, |&(_, class)| class)
}

pub(super) fn typed_view(class: &str) -> bool {
    class.starts_with("org/bukkit/inventory/view/") && VIEW_CLASSES.iter().any(|&(_, v)| v == class)
}

pub(super) fn native(name: &str) -> bool {
    matches!(name, MENU | TYPED | MERCHANT) || typed_view(name)
}
pub(super) fn assignable(name: &str, target: &str) -> bool {
    if typed_view(name) && matches!(target, super::view::VIEW | super::view::CRAFT_VIEW) {
        return true;
    }
    matches!(name, MENU | TYPED) && matches!(target, MENU | TYPED | "org/bukkit/Keyed")
}

impl Execution<'_> {
    pub(in crate::api) fn menu_constant(&mut self, name: &str) -> Result<Value> {
        self.named(MENU, &name.to_ascii_lowercase())
    }

    pub(super) fn create_typed_inventory(
        &mut self,
        holder: Value,
        kind: Value,
        title: Option<Value>,
    ) -> Result<Value> {
        let (ty, size, default) = match kind {
            Value::Int(n) if (9..=54).contains(&n) && n % 9 == 0 => {
                (self.enum_value(TYPE, "CHEST")?, n, "Chest")
            }
            Value::Int(_) => return Err(invalid_slot()),
            _ => {
                let (size, title, _, menu) = inventory_type(self.text(kind)?);
                if menu.is_none() {
                    return Err(illegal("inventory type is not creatable"));
                }
                (kind, size, title)
            }
        };
        let inv = self.allocate(CUSTOM, Data::Values(vec![Value::Null; size as usize]))?;
        let title = match title {
            Some(v) if v != Value::Null => v,
            _ => self.string(default)?,
        };
        self.put(inv, "title", title)?;
        self.put(inv, "type", ty)?;
        self.put(inv, "holder", holder)?;
        Ok(inv)
    }

    pub(super) fn window_type(&self, top: Value, size: i32) -> Result<&'static str> {
        let ty = self.text(self.field(top, "type")).unwrap_or("CHEST");
        if ty == "CHEST" && size % 9 == 0 && (9..=54).contains(&size) {
            return Ok(ROWS[size as usize / 9 - 1]);
        }
        let (expected, _, _, name) = inventory_type(ty);
        name.filter(|_| size == expected).ok_or_else(invalid_slot)
    }

    fn trade_cost(&self, value: Value) -> Result<ItemCost> {
        let item = self.item_data(value)?.stack().ok_or_else(invalid_slot)?;
        Ok(ItemCost {
            item: item.item,
            count: item.count,
            components: item.patch,
        })
    }

    fn merchant_offer(&self, recipe: Value) -> Result<MerchantOffer> {
        let inputs = self.vm.heap.values(self.field(recipe, "ingredients"))?;
        let cost_a = self.trade_cost(arg(&inputs, 0)?)?;
        let cost_b = inputs.get(1).map(|v| self.trade_cost(*v)).transpose()?;
        let result = self
            .item_data(self.field(recipe, "result"))?
            .stack()
            .ok_or_else(invalid_slot)?;
        let int = |key| self.field(recipe, key).int().unwrap_or_default();
        Ok(MerchantOffer {
            cost_a,
            cost_b,
            result,
            uses: int("uses"),
            max_uses: int("maxUses"),
            xp: int("villagerExperience"),
            demand: int("demand"),
            special_price: int("specialPrice"),
            reward_exp: self.field(recipe, "experienceReward").truth(),
            price_multiplier: self.field(recipe, "priceMultiplier").float().unwrap_or_default(),
        })
    }

    pub(super) fn window_spec(&self, window: Window) -> Result<MenuSpec> {
        let name = self.window_type(window.top, window.size)?;
        let pos = self.field(window.top, "station");
        if pos != Value::Null {
            return Ok(MenuSpec::Station(name, self.position_from(&[pos])?));
        }
        let merchant = self.field(window.top, "merchant");
        if merchant != Value::Null {
            let recipes = self.vm.heap.values(self.field(merchant, "recipes"))?;
            let offers = recipes
                .iter()
                .map(|&v| self.merchant_offer(v))
                .collect::<Result<_>>()?;
            return Ok(MenuSpec::Merchant(offers));
        }
        Ok(MenuSpec::Storage(name))
    }

    pub(super) fn sync_station(&mut self, uuid: u128, window: Window, items: &[Item]) -> Result<bool> {
        let merchant = self.field(window.top, "merchant");
        if merchant == Value::Null && self.field(window.top, "station") == Value::Null {
            return Ok(false);
        }
        let changed = self.field(window.top, "changedSlots").int().unwrap_or_default();
        if changed != 0 {
            self.put(window.top, "changedSlots", Value::Int(0))?;
        }
        let mut write = false;
        for (index, item) in items.iter().enumerate() {
            let value = self.vm.heap.values(window.top)?[index];
            if value == Value::Null && item.is_empty() || self.item_data(value).is_ok_and(|old| old == item) {
                continue;
            }
            if changed & (1 << index) != 0 {
                write = true;
                continue;
            }
            let stack = if item.is_empty() {
                Value::Null
            } else {
                self.item_value(item.clone())?
            };
            self.vm.heap.values_mut(window.top)?[index] = stack;
        }
        if write {
            let slots = self.window_slots(uuid, window, None)?;
            if !self
                .server_mut()?
                .update_inventory(uuid, window.id, &slots, false)
            {
                return Err(invalid_slot());
            }
        }
        if merchant != Value::Null
            && let Some(uses) = self.server()?.trade_uses(uuid, window.id)
        {
            let list = self.field(merchant, "recipes");
            for (index, count) in uses.into_iter().enumerate() {
                if let Some(recipe) = self.vm.heap.values(list)?.get(index).copied() {
                    self.put(recipe, "uses", Value::Int(count))?;
                }
            }
        }
        Ok(true)
    }

    fn create_merchant(&mut self, title: Option<Value>) -> Result<Value> {
        let merchant = self.new_object(MERCHANT)?;
        let recipes = self.list(Vec::new())?;
        self.put(merchant, "recipes", recipes)?;
        self.put(merchant, "title", title.unwrap_or(Value::Null))?;
        Ok(merchant)
    }

    fn trading_viewer(&self, merchant: Value) -> Option<u128> {
        self.vm
            .bindings
            .windows
            .iter()
            .find_map(|(&id, w)| (self.field(w.top, "merchant") == merchant).then_some(id))
    }

    fn station_top(
        &mut self,
        player: Value,
        kind: &str,
        location: Value,
        title: Option<Value>,
    ) -> Result<Value> {
        let ty = self.enum_value(TYPE, kind)?;
        let inv = self.create_typed_inventory(Value::Null, ty, title)?;
        if STATIONS.iter().any(|s| s.1 == kind) {
            let location = if location == Value::Null {
                let loc = self.entity_location(player)?;
                self.location_object(loc, None)?
            } else {
                location
            };
            self.put(inv, "station", location)?;
        }
        Ok(inv)
    }

    pub(super) fn station_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let class = self.vm.heap.class(this).unwrap_or(m.class);
        let first = || arg(args, 0);
        let result = match (class, m.name) {
            (BUKKIT | CRAFT_SERVER | SERVER, "createMerchant") => {
                self.create_merchant(args.first().copied())?
            }
            (MERCHANT, "getRecipes") => {
                let items = self.iterable_items(self.field(this, "recipes"))?;
                self.list(items)?
            }
            (MERCHANT, "getRecipeCount") => {
                Int(self.vm.heap.values(self.field(this, "recipes"))?.len() as i32)
            }
            (MERCHANT, "getRecipe" | "setRecipe") => {
                let list = self.field(this, "recipes");
                let index = first()?.int()? as usize;
                let slot = self
                    .vm
                    .heap
                    .values_mut(list)?
                    .get_mut(index)
                    .ok_or_else(invalid_slot)?;
                if m.name == "getRecipe" {
                    *slot
                } else {
                    *slot = arg(args, 1)?;
                    Null
                }
            }
            (MERCHANT, "setRecipes") => {
                let recipes = self.iterable_items(first()?)?;
                for &recipe in &recipes {
                    self.merchant_offer(recipe)?;
                }
                let list = self.list(recipes)?;
                self.put(this, "recipes", list)?;
                Null
            }
            (MERCHANT, "isTrading") => self.trading_viewer(this).is_some().into(),
            (MERCHANT, "getTrader") => match self.trading_viewer(this) {
                Some(id) => self.sender(crate::Sender::Player(id))?,
                None => Null,
            },
            ("org/bukkit/inventory/view/MerchantView", "getMerchant") => {
                self.field(self.field(this, "top"), "merchant")
            }
            (class, "open") if class == super::view::CRAFT_VIEW || typed_view(class) => {
                let player = self.field(this, "player");
                let top = self.field(this, "top");
                let opened =
                    self.open_view(self.id(player)?, player, this, top, self.field(this, "title"))?;
                if m.result() == "Z" {
                    (opened != Null).into()
                } else {
                    Null
                }
            }
            (CUSTOM, "getMerchant") => self.field(this, "merchant"),
            (PLAYER, "openMerchant") => {
                let merchant = first()?;
                let trader = self.trading_viewer(merchant).or_else(|| {
                    self.id(merchant)
                        .ok()
                        .and_then(|id| self.server().ok()?.trading_player(id))
                });
                if let Some(id) = trader {
                    if !arg(args, 1)?.truth() {
                        return Ok(Some(Null));
                    }
                    self.close_window(id, "OPEN_NEW", true)?;
                }
                let inv = self.station_top(this, "MERCHANT", Null, Some(self.field(merchant, "title")))?;
                self.put(inv, "merchant", merchant)?;
                self.open_window(this, inv)?
            }
            (PLAYER, "openInventory")
                if m.descriptor.starts_with("(Lorg/bukkit/inventory/InventoryView;") =>
            {
                let view = first()?;
                if self.field(view, "player") != this {
                    return Err(illegal("inventory view belongs to another player"));
                }
                let inv = self.top_inventory(view)?;
                self.open_view(self.id(this)?, this, view, inv, self.field(view, "title"))?;
                Null
            }
            (PLAYER, method) if method.starts_with("open") => {
                let Some(&(_, kind, block)) = STATIONS.iter().find(|s| s.0 == method) else {
                    return Ok(None);
                };
                let location = first()?;
                let here = self.entity_location(this)?;
                let loc = if location == Null {
                    here
                } else {
                    self.location(location)?
                };
                if loc.world != here.world {
                    return Ok(Some(Null));
                }
                if !arg(args, 1)?.truth() {
                    let pos = loc.position.map(|v| v.floor() as i32);
                    let Some(state) = self.server_mut()?.block(loc.world, pos) else {
                        return Ok(Some(Null));
                    };
                    if state.kind.strip_prefix("minecraft:") != Some(block)
                        && !(kind == "ANVIL" && state.kind.ends_with("_anvil"))
                    {
                        return Ok(Some(Null));
                    }
                }
                let inv = self.station_top(this, kind, location, None)?;
                self.open_window(this, inv)?
            }
            (MENU | TYPED, "typed") => this,
            (MENU | TYPED, "getKey" | "key") => self.key(&format!("minecraft:{}", self.text(this)?))?,
            (MENU | TYPED, "getInventoryViewClass") => {
                let name = self.text(this)?.to_ascii_uppercase();
                let class = view_class(match name.as_str() {
                    "BREWING_STAND" => "BREWING",
                    "ENCHANTMENT" => "ENCHANTING",
                    _ => &name,
                });
                self.vm.heap.class_object(
                    self.owner,
                    if class == super::view::CRAFT_VIEW {
                        super::view::VIEW
                    } else {
                        class
                    },
                )?
            }
            (MENU | TYPED, "create") => {
                let player = first()?;
                let title = args.get(1).copied();
                let name = self.text(this)?.to_owned();
                let inv = if let Some(rows) = ROWS.iter().position(|&key| key == name) {
                    self.create_typed_inventory(Null, Int((rows as i32 + 1) * 9), title)?
                } else {
                    let kind = match name.as_str() {
                        "crafting" => "WORKBENCH",
                        "generic_3x3" => "DISPENSER",
                        "enchantment" => "ENCHANTING",
                        "brewing_stand" => "BREWING",
                        "cartography_table" => "CARTOGRAPHY",
                        "crafter_3x3" => "CRAFTER",
                        _ => &name.to_ascii_uppercase(),
                    };
                    let top = self.station_top(player, kind, Null, title)?;
                    if kind == "MERCHANT" {
                        let merchant = self.create_merchant(title)?;
                        self.put(top, "merchant", merchant)?;
                    }
                    top
                };
                self.build_view(player, inv, self.field(inv, "title"))?
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
