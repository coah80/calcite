use calcite_data::registry;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_java::uuid::uuid_to_string;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::plain_text;

use super::selector::{ENTITY_TYPES, PLAYER_TYPE};
use crate::game::component::{self, Component};
use crate::game::entities::{Behavior, Entity, Fields, Member};
use crate::game::entities::untouched::Untouched;
use crate::game::play::{Culprit, PlayListener};
use crate::game::scoreboard::{Holder, Key};
use crate::game::{Game, Shared};
use crate::messages::ConnectionId;
use crate::physics::Aabb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Player(ConnectionId),
    Entity(usize, i32),
}

impl Target {
    pub fn of(level: usize, member: Member) -> Target {
        match member {
            Member::Player(id) => Target::Player(id),
            Member::Entity(id) => Target::Entity(level, id),
        }
    }

    pub fn player(self) -> Option<ConnectionId> {
        match self {
            Target::Player(id) => Some(id),
            Target::Entity(..) => None,
        }
    }
}

#[derive(Clone, Copy)]
pub enum View<'a> {
    Player(&'a PlayListener),
    Entity(usize, &'a Entity),
}

impl<'a> View<'a> {
    pub fn player(self) -> Option<&'a PlayListener> {
        match self {
            View::Player(player) => Some(player),
            View::Entity(..) => None,
        }
    }

    pub fn level(self) -> usize {
        match self {
            View::Player(player) => player.level_index(),
            View::Entity(level, _) => level,
        }
    }

    pub fn uuid(self) -> u128 {
        match self {
            View::Player(player) => player.profile.id,
            View::Entity(_, entity) => entity.uuid,
        }
    }

    pub fn entity_id(self) -> i32 {
        match self {
            View::Player(player) => player.entity_id(),
            View::Entity(_, entity) => entity.id,
        }
    }

    pub fn position(self) -> [f64; 3] {
        match self {
            View::Player(player) => player.position(),
            View::Entity(_, entity) => entity.body.position,
        }
    }

    pub fn rotation(self) -> [f32; 2] {
        match self {
            View::Player(player) => player.rotation(),
            View::Entity(_, entity) => entity.body.rotation,
        }
    }

    pub fn type_name(self) -> &'static str {
        match self {
            View::Player(_) => PLAYER_TYPE,
            View::Entity(_, entity) => entity.definition().name,
        }
    }

    pub fn type_id(self) -> Option<u32> {
        match self {
            View::Player(_) => registry(ENTITY_TYPES)?.id_of(PLAYER_TYPE).map(|id| id as u32),
            View::Entity(_, entity) => Some(entity.kind as u32),
        }
    }

    pub fn is_living(self) -> bool {
        match self {
            View::Player(_) => true,
            View::Entity(_, entity) => matches!(entity.behavior, Behavior::Mob(_)),
        }
    }

    pub fn is_removed(self) -> bool {
        match self {
            View::Player(_) => false,
            View::Entity(_, entity) => entity.removed,
        }
    }

    pub fn is_alive(self) -> bool {
        match self {
            View::Player(player) => player.is_alive(),
            View::Entity(_, entity) => entity.is_alive(),
        }
    }

    pub fn tags(self) -> Vec<&'a str> {
        match self {
            View::Player(player) => player.entity_tags(),
            View::Entity(_, entity) => entity.tags.iter().map(String::as_str).collect(),
        }
    }

    pub fn matches_tag(self, tag: &str) -> bool {
        match self {
            View::Player(player) => player.matches_tag(tag),
            View::Entity(_, entity) => if tag.is_empty() { entity.tags.is_empty() } else { entity.tags.contains(tag) },
        }
    }

    pub fn with_holder_key<R>(self, read: impl FnOnce(Key) -> R) -> R {
        match self {
            View::Player(player) => read(Key::of(&player.profile.name)),
            View::Entity(_, entity) => match entity.uuid_name() {
                Some((text, hash)) => read(Key { text, hash }),
                None => {
                    let key = entity.uuid_key();
                    read(Key { text: key.text(), hash: key.hash() })
                }
            },
        }
    }

    pub fn scoreboard_name(self) -> String {
        match self {
            View::Player(player) => player.profile.name.clone(),
            View::Entity(_, entity) => uuid_to_string(entity.uuid),
        }
    }

    pub fn bounding_box(self, shared: &Shared) -> Aabb {
        match self {
            View::Player(player) => player.bounding_box(shared),
            View::Entity(_, entity) => entity.bounding_box(),
        }
    }

    pub fn aim(self, shared: &Shared) -> crate::game::play::Aim {
        crate::game::play::Aim::of(self.position(), self.eye_height(shared), self.rotation())
    }

    pub fn eye_height(self, shared: &Shared) -> f64 {
        match self {
            View::Player(player) => player.eye_height(shared),
            View::Entity(_, entity) => f64::from(entity.size().eye_height),
        }
    }

    pub fn anchor_position(self, shared: &Shared, eyes: bool) -> [f64; 3] {
        let [x, y, z] = self.position();
        if eyes { [x, y + self.eye_height(shared), z] } else { [x, y, z] }
    }

    pub fn plain_name(self) -> String {
        match self {
            View::Player(player) => player.profile.name.clone(),
            View::Entity(_, entity) => plain_text(&component::encode(&entity.name())),
        }
    }

    pub fn display_name(self, game: &Game) -> Tag {
        component::encode(&self.display_component(game))
    }

    pub fn display_component(self, game: &Game) -> Component {
        match self {
            View::Player(player) => player.display_component(&game.scoreboard),
            View::Entity(_, entity) => entity.display_component(game.entity_team(entity)),
        }
    }

    pub fn culprit(self, game: &Game) -> Culprit {
        match self {
            View::Player(player) => player.culprit(&game.scoreboard),
            View::Entity(_, entity) => Culprit {
                aim: Some(entity.aim()),
                entity_id: entity.id,
                kind: entity.kind,
                uuid: entity.uuid,
                score_name: uuid_to_string(entity.uuid),
                name: self.display_name(game),
                position: entity.body.position,
                creative: false,
                team: game.entity_team(entity).map(|team| team.name.clone()),
                held_name: Culprit::held_name(crate::game::entities::mob::main_hand(entity)),
                mob: crate::game::entities::mob::is_mob(entity),
                living: crate::game::entities::mob::state(entity).is_some(),
                player: false,
                may_build: true,
                weapon: crate::game::entities::mob::state(entity).and_then(|mob| mob.equipment.get(calcite_items::EquipmentSlot::MainHand)).cloned(),
                worn_enchantments: crate::game::entities::mob::worn_value_enchantments(entity),
                loot_facts: None,
                drop_random: None,
                pierces: false,
                disables_blocking: crate::game::entities::mob::disables_blocking(entity),
                throws: crate::game::entities::mob::throw_power(entity),
                projectile_fire: entity.projectile_fire(),
                tamer: None,
            },
        }
    }

    pub(in crate::game) fn loot_facts(self, shared: &Shared) -> calcite_loot::EntityFacts {
        match self {
            View::Player(player) => player.loot_facts(shared),
            View::Entity(level, entity) => {
                let facts = match crate::game::entities::mob::is_mob(entity) {
                    true => crate::game::entities::mob::loot_facts(entity, &shared.world.levels[level]),
                    false => crate::game::entities::loot_facts::plain_facts(entity),
                };
                calcite_loot::EntityFacts { dimension: Some(shared.world.levels[level].name.clone()), ..facts }
            }
        }
    }

    pub fn score_holder(self, game: &Game) -> Holder {
        self.holder(Some(self.display_component(game)))
    }

    pub fn holder(self, display: Option<Component>) -> Holder {
        match self {
            View::Player(player) => Holder::new(player.profile.name.clone(), display),
            View::Entity(_, entity) => match entity.uuid_name() {
                Some((text, hash)) => Holder::hashed(Key { text, hash }, display),
                None => {
                    let key = entity.uuid_key();
                    Holder::hashed(Key { text: key.text(), hash: key.hash() }, display)
                }
            },
        }
    }
}

impl Game {
    pub(in crate::game) fn held(&self, target: Target, slot: EquipmentSlot) -> Option<&ItemStack> {
        match target {
            Target::Player(id) => self.player(id)?.equipped(slot),
            Target::Entity(level, id) => match &self.entities.get(level)?.get(id)?.behavior {
                Behavior::Mob(mob) => mob.equipment.get(slot),
                _ => None,
            },
        }
    }

    pub(in crate::game) fn main_hand_mut(&mut self, target: Target) -> Option<&mut ItemStack> {
        match target {
            Target::Player(id) => self.player_mut(id)?.main_hand_mut(),
            Target::Entity(level, id) => match &mut self.entities.get_mut(level)?.get_mut(id)?.behavior {
                Behavior::Mob(mob) => mob.equipment.get_mut(EquipmentSlot::MainHand).filter(|stack| !stack.is_empty()),
                _ => None,
            },
        }
    }

    pub(in crate::game) fn view(&self, target: Target) -> Option<View<'_>> {
        match target {
            Target::Player(id) => self.player(id).map(View::Player),
            Target::Entity(level, id) => self.entities.get(level)?.member_or_limb(id).map(|entity| View::Entity(level, entity)),
        }
    }

    pub(in crate::game) fn view_team(&self, view: View) -> Option<&crate::game::scoreboard::Team> {
        match view {
            View::Player(player) => self.scoreboard.team_of(&player.profile.name),
            View::Entity(_, entity) => self.entity_team(entity),
        }
    }

    pub(in crate::game) fn display_name_of(&self, target: Target) -> Tag {
        self.view(target)
            .map_or_else(|| Tag::String(String::new()), |view| view.display_name(self))
    }

    pub(in crate::game) fn target_data(&self, target: Target) -> Option<Compound> {
        match target {
            Target::Player(id) => self.player(id).map(|player| self.player_data(player)),
            Target::Entity(level, id) => {
                let store = self.entities.get(level)?;
                store.save_without_id(id).or_else(|| store.limb(id)?.save_fields(false))
            }
        }
    }

    pub(in crate::game) fn target_data_except(&self, target: Target, key: &str, untouched: Untouched) -> Option<Compound> {
        let Target::Entity(level, id) = target else {
            return self.target_data(target);
        };
        let store = self.entities.get(level)?;
        match store.data_to_match(id, Fields::Merging(key, untouched)) {
            Some(data) => Some(data.into_java_order()),
            None => store.limb(id)?.save_fields(false),
        }
    }

    pub(in crate::game) fn target_data_to_match(&self, target: Target, fields: Fields) -> Option<Compound> {
        match target {
            Target::Player(id) => self.player(id).map(|player| self.player_data_to_match(player, fields)),
            Target::Entity(level, id) => {
                let store = self.entities.get(level)?;
                store.data_to_match(id, fields).or_else(|| store.limb(id)?.unordered_fields(false, fields))
            }
        }
    }
}

