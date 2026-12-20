use crate::game::entities::{arrow, projectile, resize};
use calcite_data::entity_data_ids::DISPLAY_DATA_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS_ID;
use calcite_items::EquipmentSlot;
use calcite_nbt::Tag;
use calcite_plugins::{ArrowSetting, EntityData, EntityEdit, EntitySetting, Item};
use calcite_protocol::play::EntityValue;

use super::super::commands::Target;
use super::super::entities::mob::{self, armor_stand};
use super::super::entities::{Behavior, Entity};
use super::Game;

impl Game {
    fn plugin_entity(&self, uuid: u128) -> Option<&Entity> {
        let Some(Target::Entity(level, id)) = self.target_by_uuid(uuid) else {
            return None;
        };
        self.entities[level].get(id)
    }
}

fn setting(value: &mut bool, change: Option<bool>) -> bool {
    if let Some(enabled) = change {
        *value = enabled;
    }
    *value
}

impl EntityData for Game {
    fn entity_setting(
        &mut self,
        uuid: u128,
        property: EntitySetting,
        change: Option<bool>,
    ) -> Option<bool> {
        use EntitySetting::*;
        if property == VisibleByDefault {
            return self.default_visibility(uuid, change);
        }
        let (level, id) = match self.plugin_target(uuid)? {
            Target::Player(id) => {
                let player = self.player_mut(id)?;
                return Some(match property {
                    Gravity => player.plugin_gravity(change),
                    Persistent => setting(&mut player.persistent, change),
                    Collidable => setting(&mut player.collidable, change),
                    PickupItems => setting(&mut player.can_pick_up_items, change),
                    Ai | RemoveWhenFarAway if change.is_none() => false,
                    _ => return None,
                });
            }
            Target::Entity(level, id) => (level, id),
        };
        let entity = self.entities[level].get_mut(id)?;
        let kind = calcite_data::entity_types()[entity.kind].name;
        Some(match property {
            Gravity => {
                if let Some(value) = change {
                    entity.set_gravity(value);
                }
                !entity.no_gravity()
            }
            Persistent => setting(&mut entity.persistent, change),
            Collidable => setting(&mut entity.collidable, change),
            RemoveWhenFarAway => !setting(
                &mut mob::state_mut(entity)?.persistence_required,
                change.map(|v| !v),
            ),
            PickupItems => setting(&mut mob::state_mut(entity)?.can_pick_up_loot, change),
            Ai if mob::is_mob(entity) => {
                if let Some(enabled) = change {
                    mob::set_no_ai(&mut entity.data, !enabled);
                }
                !mob::no_ai(&entity.data)
            }
            Ai if change.is_none() => false,
            Adult => {
                let was_baby = mob::state(entity)?.baby();
                let Some(adult) = change else {
                    return Some(!was_baby);
                };
                let size = entity.size();
                if !mob::set_baby(entity, !adult) {
                    return None;
                }
                let effects = mob::grew_up(entity, was_baby);
                resize::refit(entity, &self.shared.world.levels[level], size);
                let position = entity.body.position;
                self.entities[level].relocate(id);
                self.apply_entity_effects(level, id, position, effects);
                adult
            }
            Tamed => mob::tame(entity, change)?,
            Angry => mob::wolf_anger(entity, self.shared.world.data.game_time, change)?,
            Screaming if kind == "minecraft:goat" => {
                if let Some(screaming) = change {
                    mob::set_screaming(&mut entity.data, screaming);
                }
                mob::screaming(&entity.data)
            }
            Screaming if kind == "minecraft:enderman" => {
                let slot = calcite_data::entity_data_ids::ENDERMAN_DATA_CREEPY;
                if let Some(screaming) = change {
                    entity.data.set(slot, EntityValue::Bool(screaming));
                }
                entity.data.boolean(slot)
            }
            Incendiary => {
                if let Some(value) = change {
                    entity.incendiary = Some(value);
                }
                entity.incendiary.unwrap_or(matches!(
                    kind,
                    "minecraft:small_fireball" | "minecraft:fireball"
                ))
            }
            _ => return None,
        })
    }

    fn arrow_setting(
        &mut self,
        uuid: u128,
        property: ArrowSetting,
        change: Option<i32>,
    ) -> Option<i32> {
        let Target::Entity(level, id) = self.plugin_target(uuid)? else {
            return None;
        };
        let entity = self.entities[level].get_mut(id)?;
        let Behavior::Arrow(arrow) = &mut entity.behavior else {
            return None;
        };
        Some(match property {
            ArrowSetting::Pierce => {
                if let Some(level) = change {
                    arrow::set_pierce_level(&mut entity.data, level as u8);
                }
                i32::from(arrow::pierce_level(&entity.data))
            }
            ArrowSetting::Pickup => {
                if let Some(value) = change {
                    arrow.pickup = arrow::Pickup::of(value as i8);
                }
                i32::from(arrow.pickup.ordinal())
            }
            ArrowSetting::Knockback => {
                if let Some(value) = change {
                    arrow.knockback = Some(value);
                }
                arrow.knockback.unwrap_or_default()
            }
        })
    }

    fn equipment_drop_chance(
        &mut self,
        uuid: u128,
        slot: EquipmentSlot,
        chance: Option<f32>,
    ) -> Option<f32> {
        let Target::Entity(level, id) = self.plugin_target(uuid)? else {
            return chance.is_none().then_some(1.0);
        };
        let entity = self.entities[level].get_mut(id)?;
        if !mob::is_mob(entity) {
            return chance.is_none().then_some(1.0);
        }
        let equipment = &mut mob::state_mut(entity)?.equipment;
        if let Some(chance) = chance {
            equipment.set_drop_chance(slot, chance);
        }
        Some(equipment.drop_chance(slot))
    }

    fn equipment_item(
        &mut self,
        uuid: u128,
        slot: EquipmentSlot,
        item: Option<&Item>,
        silent: bool,
    ) -> Option<Item> {
        let Target::Entity(level, id) = self.plugin_target(uuid)? else {
            return None;
        };
        let entity = self.entities[level].get_mut(id)?;
        let equipment = &mob::state(entity)?.equipment;
        let Some(item) = item else {
            return match equipment.get(slot) {
                Some(stack) => Item::from_stack(stack),
                None => Some(Item::empty()),
            };
        };
        let stack = if item.is_empty() {
            None
        } else {
            Some(item.stack()?)
        };
        let mut effects = Vec::new();
        mob::set_item_slot(entity, slot, stack, &mut effects);
        let position = entity.body.position;
        if !silent {
            self.apply_entity_effects(level, id, position, effects);
        }
        Some(Item::empty())
    }

    fn launch_projectile(
        &mut self,
        shooter: u128,
        kind: &str,
        velocity: Option<[f64; 3]>,
    ) -> Option<u128> {
        self.launch_from_entity(shooter, kind, velocity)
    }

    fn firework_item(&mut self, uuid: u128, item: Option<Item>) -> Option<Item> {
        let Target::Entity(level, id) = self.plugin_target(uuid)? else {
            return None;
        };
        let entity = self.entities[level].get_mut(id)?;
        let Behavior::Projectile(state) = &mut entity.behavior else {
            return None;
        };
        state.rocket.as_ref()?;
        if let Some(item) = item {
            let stack = item.stack()?;
            projectile::rocket::set_lifetime(entity, &stack);
            let Behavior::Projectile(state) = &mut entity.behavior else {
                return None;
            };
            projectile::rocket::hold(state, &mut entity.data, stack);
            return Some(item);
        }
        match state.item.as_ref().filter(|item| !item.is_empty()) {
            Some(stack) => Item::from_stack(stack),
            None => Item::from_stack(&crate::game::entities::default_stack(
                "minecraft:firework_rocket",
            )?),
        }
    }

    fn edit_entity(&mut self, uuid: u128, edit: EntityEdit<'_>) -> bool {
        let Some(target @ Target::Entity(..)) = self.target_by_uuid(uuid) else {
            return false;
        };
        let delay = self.interpolation_delay(uuid);
        self.edit_entity_nbt(target, |data| {
            if let Some(delay) = delay {
                data.insert("start_interpolation".into(), Tag::Int(delay));
            }
            match edit {
                EntityEdit::Set(key, value) => {
                    if key != "start_interpolation" && data.get(key) == Some(&value) {
                        return false;
                    }
                    data.insert(key.into(), value);
                }
                EntityEdit::Merge(key, changes) => match data.get_mut(key) {
                    Some(Tag::Compound(nested)) => nested.merge(&changes),
                    _ => {
                        data.insert(key.into(), Tag::Compound(changes));
                    }
                },
                EntityEdit::Remove(key) => return data.remove(key).is_some(),
            }
            true
        })
    }

    fn interpolation_delay(&self, uuid: u128) -> Option<i32> {
        let entity = self.plugin_entity(uuid)?;
        matches!(entity.behavior, Behavior::Display(_)).then(|| {
            entity
                .data
                .int(DISPLAY_DATA_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS_ID)
        })
    }

    fn armor_stand_can_move(&self, uuid: u128) -> Option<bool> {
        mob::armor_stand(self.plugin_entity(uuid)?).map(armor_stand::ArmorStand::can_move)
    }

    fn set_armor_stand_can_move(&mut self, uuid: u128, can_move: bool) -> bool {
        let Some(Target::Entity(level, id)) = self.target_by_uuid(uuid) else {
            return false;
        };
        let Some(stand) = self.entities[level]
            .get_mut(id)
            .and_then(armor_stand::stand_mut)
        else {
            return false;
        };
        stand.set_can_move(can_move);
        true
    }
}
