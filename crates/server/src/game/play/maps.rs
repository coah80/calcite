use crate::outbox::Outbox;
use calcite_data::tags;
use calcite_items::{EquipmentSlot, ItemStack, Value};


use super::PlayListener;
use super::block_item::Used;
use crate::game::{Shared, send};
use crate::world::maps::{CarriedBy, Carrier, CarrierKey, MapStore, ScanCursor, Scanner, StaticDecoration, banner_at, map_id, same_map};
use crate::world::{Level, World};

const ITEM_REGISTRY: &str = "minecraft:item";
const BLOCK_REGISTRY: &str = "minecraft:block";
const BANNERS: &str = "minecraft:banners";
const MAP_INVISIBILITY: &str = "minecraft:map_invisibility_equipment";
const MAP_DECORATIONS: &str = "minecraft:map_decorations";

pub struct MapCarrier {
    key: CarrierKey,
    name: String,
    level: usize,
    position: [f64; 3],
    y_rot: f32,
    maps: Vec<(u32, i32)>,
    hidden: bool,
    removed: bool,
}

impl MapCarrier {
    pub fn entity_id(&self) -> i32 {
        self.key.entity_id
    }

    pub fn key(&self) -> CarrierKey {
        self.key
    }

    pub fn carrier<'a>(&'a self, item: u32, id: i32, levels: &'a [Level]) -> Carrier<'a> {
        Carrier {
            key: self.key,
            name: &self.name,
            dimension: &levels[self.level].name,
            x: self.position[0],
            z: self.position[2],
            y_rot: self.y_rot,
            holds_map: self.maps.contains(&(item, id)),
            hidden: self.hidden,
            removed: self.removed,
        }
    }
}

pub fn static_decorations(stack: &ItemStack) -> Vec<StaticDecoration> {
    let Some(Value::Map(entries)) = stack.component(MAP_DECORATIONS) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|(key, entry)| match (key, entry) {
            (Value::String(key), Value::Record(fields)) => match fields.as_slice() {
                [Value::Reference(kind), Value::Double(x), Value::Double(z), Value::Float(rotation)] => Some(StaticDecoration {
                    key: key.clone(),
                    kind: *kind,
                    x: *x,
                    z: *z,
                    rotation: *rotation,
                }),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn is_invisibility_equipment(stack: &ItemStack) -> bool {
    tags().get(ITEM_REGISTRY, MAP_INVISIBILITY).is_some_and(|members| members.contains(&stack.item))
}

impl crate::game::Game {
    pub(in crate::game) fn render_held_maps(&mut self, connection: crate::messages::ConnectionId) {
        let Some(plugins) = self.plugins.as_ref().filter(|plugins| plugins.has_map_renderers()) else { return };
        let Some(player) = self.player(connection) else { return };
        let viewer = player.profile.id;
        let ids: Vec<_> = (0..player.inventory.size())
            .filter_map(|slot| player.inventory.get(slot).and_then(map_id))
            .filter(|id| plugins.renders_map(*id)).collect();
        if !ids.is_empty() {
            self.with_plugins(|plugins, game| {
                for id in ids { plugins.render_map_views(game, id, viewer); }
            });
        }
    }
}

impl PlayListener {
    pub(in crate::game) fn carrier_key(&self) -> CarrierKey {
        CarrierKey { entity_id: self.entity_id, life: self.life }
    }

    pub fn map_carrier(&self) -> MapCarrier {
        let maps = (0..self.inventory.size())
            .filter_map(|slot| self.inventory.get(slot))
            .filter_map(|stack| map_id(stack).map(|id| (stack.item, id)))
            .collect();
        let hidden = EquipmentSlot::VALUES
            .into_iter()
            .filter(|slot| !matches!(slot, EquipmentSlot::MainHand | EquipmentSlot::OffHand))
            .filter_map(|slot| self.inventory.item_by_slot(slot))
            .any(is_invisibility_equipment);
        MapCarrier {
            key: self.carrier_key(),
            name: self.profile.name.clone(),
            level: self.level,
            position: self.movement.body.position,
            y_rot: self.movement.body.rotation[0],
            maps,
            hidden,
            removed: self.is_removed(),
        }
    }

    fn carries_map(&self, stack: &ItemStack) -> bool {
        let id = map_id(stack);
        (0..self.inventory.size())
            .filter_map(|slot| self.inventory.get(slot))
            .any(|held| same_map(held, stack.item, id))
    }

    pub(super) fn tick_map(&self, stack: &ItemStack, in_hand: bool, world: &mut World, carriers: &[MapCarrier]) {
        let Some(id) = map_id(stack) else {
            return;
        };
        let levels = &world.levels;
        let mut maps = world.maps.lock();
        let Some(map) = maps.get(id) else {
            return;
        };
        let level = &levels[self.level];
        let [x, _, z] = self.movement.body.position;
        let ticking = Carrier {
            key: self.carrier_key(),
            name: &self.profile.name,
            dimension: &level.name,
            x,
            z,
            y_rot: self.movement.body.rotation[0],
            holds_map: self.carries_map(stack),
            hidden: false,
            removed: false,
        };
        let others = |key: CarrierKey| carriers.iter().find(|carrier| carrier.key == key).map(|carrier| carrier.carrier(stack.item, id, levels));
        let decorations = static_decorations(stack);
        map.tick_carried_by(CarriedBy {
            ticking: &ticking,
            others: &others,
            game_time: level.game_time(),
            static_decorations: &decorations,
            frame: None,
        });
        if map.locked || !in_hand {
            return;
        }
        let Some(mut cursor) = map.start_scan(&Scanner { level, key: ticking.key, name: &self.profile.name, x, z }) else {
            return;
        };
        drop(maps);
        self.scan_map(id, &mut cursor, world);
    }

    fn scan_map(&self, id: i32, cursor: &mut ScanCursor, world: &mut World) {
        loop {
            let missing = match world.maps.lock().get(id) {
                Some(map) => map.scan(&world.levels[self.level], cursor),
                None => None,
            };
            let Some(chunk) = missing else {
                return;
            };
            world.load_full_now(self.level, &[chunk]);
            if world.levels[self.level].loaded_chunk(chunk.0, chunk.1).is_none() {
                cursor.give_up(chunk);
            }
        }
    }

    pub(super) fn send_map_updates(&self, commands: &Outbox, maps: &mut MapStore) {
        for slot in 0..self.inventory.size() {
            let Some(id) = self.inventory.get(slot).filter(|stack| !stack.is_empty()).and_then(map_id) else {
                continue;
            };
            if let Some(packet) = maps.get(id).and_then(|map| map.update_packet(id, self.carrier_key())) {
                send(commands, packet);
            }
        }
    }

    pub(super) fn toggle_map_banner(&self, stack: &ItemStack, pos: [i32; 3], shared: &mut Shared) -> Option<Used> {
        let world = &mut shared.world;
        let level = &world.levels[self.level];
        let block = u32::from(level.block(pos).block().id());
        if !tags().get(BLOCK_REGISTRY, BANNERS).is_some_and(|members| members.contains(&block)) {
            return None;
        }
        let mut maps = world.maps.lock();
        let toggled = match map_id(stack).and_then(|id| maps.get(id)) {
            Some(map) => map.toggle_banner(banner_at(level, pos), pos, level.game_time()),
            None => true,
        };
        Some(if toggled { Used::Success { to_self: false } } else { Used::Fail })
    }
}
