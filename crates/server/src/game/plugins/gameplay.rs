use crate::game::entities::{Behavior, create_entity};
use crate::game::explosion::{Explosion, Interaction, Source};
use crate::game::play::{
    MAIN_HAND, OFF_HAND, SwingAnimation, border_packet,
    item_use::{UnresolvedBook, cooldown_group},
    mining,
};
use crate::game::{Game, block_drops, commands::Target, send};
use crate::world::{
    blocks::UPDATE_ALL, drops::LootBreaker, explosion::Calculator, game_events::Context,
};
use calcite_items::ItemStack;
use calcite_plugins::{
    Blast, BorderChange, BreakOptions, CooldownGroup, Gameplay, Location, PlayerBorder,
};
use calcite_protocol::play;

fn group_key(group: CooldownGroup<'_>) -> String {
    match group {
        CooldownGroup::Item(item) => cooldown_group(item),
        CooldownGroup::Key(key) => key.to_owned(),
    }
}

fn border_change(change: BorderChange) -> Option<Vec<u8>> {
    Some(match change {
        BorderChange::Size { from, size, ticks } if ticks > 0 => {
            play::set_border_lerp_size(from, size, ticks)
        }
        BorderChange::Size { size, .. } => play::set_border_size(size),
        BorderChange::Center([x, z]) => play::set_border_center(x, z),
        BorderChange::WarningDistance(value) => play::set_border_warning_distance(value),
        BorderChange::WarningTime(value) => play::set_border_warning_delay(value),
        BorderChange::Buffer(_) | BorderChange::Damage(_) => return None,
    })
}

fn apply_border(border: &mut calcite_world::WorldBorder, change: BorderChange) {
    match change {
        BorderChange::Size { from, size, ticks } if ticks > 0 => {
            border.lerp_size_between(from, size, ticks)
        }
        BorderChange::Size { size, .. } => border.set_size(size),
        BorderChange::Center([x, z]) => border.set_center(x, z),
        BorderChange::WarningDistance(v) => border.set_warning_blocks(v),
        BorderChange::WarningTime(v) => border.set_warning_time(v),
        BorderChange::Damage(v) => border.set_damage_per_block(v),
        BorderChange::Buffer(v) => border.set_safe_zone(v),
    }
}

impl Game {
    pub(in crate::game) fn broadcast_border(&self, world: usize, packet: &[u8]) {
        for (id, player) in self.in_game() {
            if player.level_index() == world && player.personal_border.is_none() {
                send(&self.peers[&id].commands, packet.to_vec());
            }
        }
    }
}

impl Gameplay for Game {
    fn stop_sound(&self, target: u128, sound: Option<&str>, source: Option<i32>) -> bool {
        let Ok(packet) = play::stop_sound(sound, source) else {
            return false;
        };
        match self.plugin_target(target) {
            Some(Target::Player(id)) => send(&self.peers[&id].commands, packet),
            Some(Target::Entity(level, id)) => self.send_to_entity_trackers(level, id, &packet),
            None => return false,
        }
        true
    }

    fn open_book(&self, player: u128, book: &ItemStack) -> bool {
        let Some(id) = self.player_by_uuid(player) else {
            return false;
        };
        let Some(player) = self.player(id) else {
            return false;
        };
        let mut resolved;
        let book = if let Some(pages) = UnresolvedBook::of(book) {
            let Some(content) = self.resolve_player_book(id, pages) else {
                return false;
            };
            resolved = book.clone();
            resolved.set_component("minecraft:written_book_content", content.content);
            &resolved
        } else {
            book
        };
        player.send_book(&self.peers[&id].commands, book);
        true
    }

    fn swing_hand(&mut self, uuid: u128, off_hand: bool) -> bool {
        let hand = if off_hand { OFF_HAND } else { MAIN_HAND };
        match self.plugin_target(uuid) {
            Some(Target::Player(id)) => self
                .with_player(id, |p, commands, _| {
                    p.swing_to(commands, hand, SwingAnimation::DEFAULT, true)
                })
                .is_some(),
            Some(Target::Entity(level, id)) => {
                self.swing_mob(level, id, hand, SwingAnimation::DEFAULT)
            }
            None => false,
        }
    }

    fn item_cooldown(&self, player: u128, group: CooldownGroup<'_>) -> Option<i32> {
        Some(
            self.player(self.player_by_uuid(player)?)?
                .remaining_cooldown(group_key(group)),
        )
    }

    fn set_item_cooldown(&mut self, player: u128, group: CooldownGroup<'_>, ticks: i32) -> bool {
        let Some(id) = self.player_by_uuid(player) else {
            return false;
        };
        let key = group_key(group);
        self.with_player(id, |p, commands, _| {
            send(commands, p.add_cooldown(key, ticks))
        })
        .is_some()
    }

    fn set_held_slot(&mut self, player: u128, slot: i32) -> bool {
        let Some(id) = self.player_by_uuid(player) else {
            return false;
        };
        self.with_player(id, |p, commands, _| {
            if !p.select_held_slot(slot as i16) {
                return false;
            }
            send(commands, play::set_held_slot(slot));
            true
        })
        .unwrap_or(false)
    }

    fn break_naturally(
        &mut self,
        world: usize,
        pos: [i32; 3],
        tool: Option<&ItemStack>,
        options: BreakOptions,
    ) -> bool {
        let Some(level) = self.plugin_level_at(world, pos) else {
            return false;
        };
        let state = level.block(pos);
        if state.is_air() || state == state.fluid_block() {
            return false;
        }
        let harvest = tool.is_none() || mining::correct_tool(state, tool);
        let mut xp = 0;
        if harvest {
            let empty;
            let stack = match tool {
                Some(stack) => stack,
                None => {
                    empty = ItemStack::new(0, 0, Default::default());
                    &empty
                }
            };
            let tile = level.block_entity(pos).map(|v| v.loot());
            level.drop_block_loot(state, pos, stack, LootBreaker::Nobody, tile.as_ref());
            if options.experience {
                xp = block_drops::mining_experience(level, state.block().after_break_rule(), stack);
            }
        }
        if options.force_effect || harvest && options.effect {
            if matches!(
                state.block().name(),
                "minecraft:fire" | "minecraft:soul_fire"
            ) {
                level.level_event(1009, pos, 0);
            } else {
                level.level_event(2001, pos, i32::from(state.id()));
            }
        }
        if !level.set_block(pos, state.fluid_block(), UPDATE_ALL) {
            return false;
        }
        level.block_game_event(
            "minecraft:block_destroy",
            pos,
            Context::of(None, Some(state)),
        );
        if xp > 0 {
            self.pop_block_experience(world, pos, xp);
        }
        harvest
    }

    fn strike_lightning(&mut self, location: Location, effect: bool) -> Option<u128> {
        self.plugin_level_at(location.world, location.position.map(|x| x.floor() as i32))?;
        let kind = calcite_data::entity_type_id("minecraft:lightning_bolt")?;
        let mut bolt = create_entity(kind, self.shared.next_entity_id())?;
        bolt.snap_to(location.position);
        let Behavior::Lightning(state) = &mut bolt.behavior else {
            return None;
        };
        state.visual_only = effect;
        let uuid = bolt.uuid;
        self.spawn_entity(location.world, bolt);
        Some(uuid)
    }

    fn create_explosion(&mut self, blast: Blast) -> bool {
        let world = blast.location.world;
        let center = blast.location.position;
        if self
            .plugin_level_at(world, center.map(|x| x.floor() as i32))
            .is_none()
        {
            return false;
        }
        let source = match blast.source.and_then(|uuid| self.plugin_target(uuid)) {
            Some(Target::Entity(level, id)) if level == world => {
                self.entities[level].get(id).map(Source::of)
            }
            Some(Target::Player(id)) => self
                .player(id)
                .filter(|player| player.level_index() == world)
                .map(|player| Source {
                    id: player.entity_id(),
                    kind: calcite_data::entity_type_id("minecraft:player").unwrap(),
                    uuid: player.uuid(),
                    name: calcite_nbt::Tag::String(player.profile.name.clone()),
                    position: player.position(),
                    in_water: player.in_water(),
                    projectile_fire: None,
                }),
            _ => None,
        };
        if blast.source.is_some() && source.is_none() {
            return false;
        }
        let interaction = match source.as_ref() {
            _ if !blast.breaks => Interaction::Inert,
            None => Interaction::Block,
            Some(entity)
                if matches!(
                    calcite_data::entity_types()[entity.kind].name,
                    "minecraft:tnt" | "minecraft:tnt_minecart"
                ) =>
            {
                Interaction::Tnt
            }
            _ => Interaction::Mob,
        };
        self.explode_with_source_policy(
            world,
            Explosion {
                center,
                radius: blast.power,
                fire: blast.fire,
                interaction,
                calculator: Calculator::Default,
                source,
                owner: blast.source,
                silent: false,
                damage: None,
                wind: None,
                shaped: None,
            },
            blast.exclude_source,
        );
        true
    }

    fn change_border(&mut self, world: usize, change: BorderChange) -> bool {
        let Some(level) = self.shared.world.levels.get_mut(world) else {
            return false;
        };
        apply_border(&mut level.border, change);
        if let Some(packet) = border_change(change) {
            self.broadcast_border(world, &packet);
        }
        true
    }

    fn player_border(&mut self, player: u128, border: PlayerBorder) -> bool {
        let Some(id) = self.player_by_uuid(player) else {
            return false;
        };
        self.with_player(id, |player, commands, shared| {
            let packet = match border {
                PlayerBorder::World => {
                    player.personal_border = None;
                    border_packet(&shared.world.levels[player.level_index()].border)
                }
                PlayerBorder::Virtual {
                    border,
                    target,
                    remaining,
                } => {
                    let mut live = Box::new(calcite_world::WorldBorder::load(None).value);
                    live.set_center(border.center[0], border.center[1]);
                    live.set_warning_blocks(border.warning_distance);
                    live.set_warning_time(border.warning_time);
                    live.set_damage_per_block(border.damage);
                    live.set_safe_zone(border.buffer);
                    apply_border(
                        &mut live,
                        BorderChange::Size {
                            from: border.size,
                            size: target,
                            ticks: remaining,
                        },
                    );
                    let packet = border_packet(&live);
                    player.personal_border = Some(live);
                    packet
                }
                PlayerBorder::Change(change) => {
                    let Some(live) = &mut player.personal_border else {
                        return false;
                    };
                    apply_border(live, change);
                    let Some(packet) = border_change(change) else {
                        return true;
                    };
                    packet
                }
            };
            send(commands, packet);
            true
        })
        .unwrap_or(false)
    }
}
