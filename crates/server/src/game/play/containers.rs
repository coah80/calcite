use crate::outbox::Outbox;
use calcite_data::{BlockState, Direction, UseRule};
use calcite_loot::EntityParams;
use calcite_nbt::Tag;

use super::advancements::Broadcast;
use super::block_item::Used;
use super::chat::{compound, text};
use super::chatting::Followup;
use super::menu::{Acting, Kind, Station, Storage};
use super::scores::Scores;
use super::sight::Signal;
use super::PlayListener;
use crate::game::component;
use crate::game::scoreboard::Scoreboard;
use crate::game::{Shared, send};
use crate::physics::{Fluids, no_collision};
use crate::world::Level;
use crate::world::block_entities::{BlockEntity, type_name};
use crate::world::blocks::{ChestHalves, Pos, blocked_by_block, chest_blocked, chest_halves};
use crate::world::containers::Opening;
use crate::world::cooking::cooking_kind;
use crate::world::interaction::{NotPorted, block_center, chest_connected_direction, is_true};

const CHEST_ROWS: usize = 3;
const DOUBLE_CHEST_ROWS: usize = 6;
const DOUBLE_CHEST_TITLE: &str = "container.chestDouble";
const ENDER_CHEST_TITLE: &str = "container.enderchest";
const CRAFTING_TITLE: &str = "container.crafting";
const SPECTATOR_CANT_OPEN: &str = "container.spectatorCantOpen";
const DEFAULT_TITLES: [(&str, &str); 12] = [
    ("minecraft:chest", "container.chest"),
    ("minecraft:trapped_chest", "container.chest"),
    ("minecraft:barrel", "container.barrel"),
    ("minecraft:shulker_box", "container.shulkerBox"),
    ("minecraft:dispenser", "container.dispenser"),
    ("minecraft:dropper", "container.dropper"),
    ("minecraft:furnace", "container.furnace"),
    ("minecraft:blast_furnace", "container.blast_furnace"),
    ("minecraft:smoker", "container.smoker"),
    ("minecraft:hopper", "container.hopper"),
    ("minecraft:brewing_stand", "container.brewing"),
    ("minecraft:crafter", "container.crafter"),
];
const OPEN_STATS: [(&str, &str); 11] = [
    ("minecraft:chest", "minecraft:open_chest"),
    ("minecraft:trapped_chest", "minecraft:trigger_trapped_chest"),
    ("minecraft:barrel", "minecraft:open_barrel"),
    ("minecraft:shulker_box", "minecraft:open_shulker_box"),
    ("minecraft:dispenser", "minecraft:inspect_dispenser"),
    ("minecraft:dropper", "minecraft:inspect_dropper"),
    ("minecraft:furnace", "minecraft:interact_with_furnace"),
    ("minecraft:blast_furnace", "minecraft:interact_with_blast_furnace"),
    ("minecraft:smoker", "minecraft:interact_with_smoker"),
    ("minecraft:hopper", "minecraft:inspect_hopper"),
    ("minecraft:brewing_stand", "minecraft:interact_with_brewingstand"),
];
const CRAFTING_STAT: &str = "minecraft:interact_with_crafting_table";
const ENDER_CHEST_STAT: &str = "minecraft:open_enderchest";
const LECTERN_TITLE: &str = "container.lectern";
const LECTERN_STAT: &str = "minecraft:interact_with_lectern";
const HAS_BOOK: &str = "has_book";

pub(super) struct Provider {
    kind: Kind,
    pub(super) title: Tag,
    pub(super) stat: Option<&'static str>,
    looted: Vec<Pos>,
    pub(super) locks: Vec<Pos>,
    pub(super) center: [f64; 3],
}

fn translatable(key: &str) -> Tag {
    compound(vec![("translate", text(key))])
}

fn entity_type(level: &Level, pos: Pos) -> Option<&'static str> {
    level.block_entity(pos).map(|entity| type_name(entity.kind))
}

fn lookup(table: &[(&str, &'static str)], key: &str) -> &'static str {
    table.iter().find(|(name, _)| *name == key).map_or("", |(_, value)| value)
}

fn container_title(level: &Level, pos: Pos) -> Option<Tag> {
    let entity = level.block_entity(pos)?;
    Some(match entity.custom_name()? {
        Some(name) => component::encode(name),
        None => translatable(lookup(&DEFAULT_TITLES, type_name(entity.kind))),
    })
}

fn custom_title(level: &Level, pos: Pos) -> Option<Tag> {
    level.block_entity(pos)?.custom_name()?.map(component::encode)
}

fn looted(level: &Level, positions: &[Pos]) -> Vec<Pos> {
    positions
        .iter()
        .copied()
        .filter(|&pos| level.block_entity(pos).and_then(BlockEntity::container).is_some_and(|container| container.loot.is_some()))
        .collect()
}

fn chest_storage(level: &Level, state: BlockState, pos: Pos) -> Option<Storage> {
    level.container_items(pos)?;
    Some(match chest_halves(level, state, pos, |pos| chest_blocked(level, pos))? {
        ChestHalves::Single(pos) => Storage::Block(pos),
        ChestHalves::Double(first, second) => Storage::Double(first, second),
    })
}

fn between(level: &Level, first: Pos) -> [f64; 3] {
    let [x, y, z] = block_center(first);
    let [dx, _, dz] = chest_connected_direction(level.block(first)).map_or([0, 0, 0], Direction::offset);
    [x + f64::from(dx) / 2.0, y, z + f64::from(dz) / 2.0]
}

fn provider(level: &Level, state: BlockState, pos: Pos) -> Option<Provider> {
    let rule = state.block().use_rule();
    let name = entity_type(level, pos).unwrap_or_default();
    let single = |kind: Kind| -> Option<Provider> {
        Some(Provider {
            kind,
            title: container_title(level, pos)?,
            stat: Some(lookup(&OPEN_STATS, name)),
            looted: looted(level, &[pos]),
            locks: vec![pos],
            center: block_center(pos),
        })
    };
    match rule {
        UseRule::CraftingTable => Some(Provider {
            kind: Kind::Crafting(pos),
            title: translatable(CRAFTING_TITLE),
            stat: Some(CRAFTING_STAT),
            looted: Vec::new(),
            locks: Vec::new(),
            center: block_center(pos),
        }),
        UseRule::Chest => match chest_storage(level, state, pos)? {
            Storage::Double(first, second) => Some(Provider {
                kind: Kind::Chest {
                    rows: DOUBLE_CHEST_ROWS,
                    storage: Storage::Double(first, second),
                    jukebox: None,
                },
                title: custom_title(level, first)
                    .or_else(|| custom_title(level, second))
                    .unwrap_or_else(|| translatable(DOUBLE_CHEST_TITLE)),
                stat: Some(lookup(&OPEN_STATS, name)),
                looted: looted(level, &[first, second]),
                locks: vec![first, second],
                center: between(level, first),
            }),
            storage => {
                let below = Direction::Down.relative(pos);
                let jukebox = level.block_entity(below).filter(|_| level.has_jukebox(below)).map(|entity| (below, entity.serial));
                single(Kind::Chest { rows: CHEST_ROWS, storage, jukebox })
            }
        },
        UseRule::Barrel => single(Kind::Chest {
            rows: CHEST_ROWS,
            storage: Storage::Block(pos),
            jukebox: None,
        }),
        UseRule::ShulkerBox => single(Kind::ShulkerBox(pos)),
        UseRule::Dispenser => single(Kind::Dispenser(pos)),
        UseRule::Hopper => single(Kind::Hopper(pos)),
        UseRule::BrewingStand => single(Kind::Brewing(pos)),
        UseRule::Crafter => Some(Provider {
            kind: Kind::Crafter(pos),
            title: container_title(level, pos)?,
            stat: None,
            looted: looted(level, &[pos]),
            locks: vec![pos],
            center: block_center(pos),
        }),
        UseRule::Lectern => {
            level.lectern(pos).filter(|_| is_true(state, HAS_BOOK))?;
            Some(Provider {
                kind: Kind::Lectern(pos),
                title: translatable(LECTERN_TITLE),
                stat: Some(LECTERN_STAT),
                looted: Vec::new(),
                locks: Vec::new(),
                center: block_center(pos),
            })
        }
        rule if Station::of(rule).is_some() => {
            let station = Station::of(rule)?;
            let title = match station {
                Station::Enchanting | Station::Beacon => match level.block_entity(pos)?.custom_name()? {
                    Some(name) => component::encode(name),
                    None => translatable(station.title()),
                },
                _ => translatable(station.title()),
            };
            Some(Provider {
                kind: Kind::Station { pos, station },
                title,
                stat: station.stat(),
                looted: Vec::new(),
                locks: if station == Station::Beacon { vec![pos] } else { Vec::new() },
                center: block_center(pos),
            })
        }
        UseRule::Furnace => {
            let cooking = level.block_entity(pos).and_then(|entity| cooking_kind(entity.kind))?;
            single(Kind::Furnace { pos, cooking })
        }
        _ => None,
    }
}

impl PlayListener {
    pub(super) fn use_menu_block(
        &mut self,
        state: BlockState,
        pos: Pos,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
        followups: &mut Vec<Followup>,
    ) -> Option<Used> {
        let rule = state.block().use_rule();
        let level = &shared.world.levels[self.level];
        if rule == UseRule::EnderChest {
            if level.opening(pos) != Some(Opening::EnderChest) || blocked_by_block(level, pos) {
                return Some(Used::Success { to_self: false });
            }
            let provider = Provider {
                kind: Kind::Chest {
                    rows: CHEST_ROWS,
                    storage: Storage::Ender(pos),
                    jukebox: None,
                },
                title: translatable(ENDER_CHEST_TITLE),
                stat: Some(ENDER_CHEST_STAT),
                looted: Vec::new(),
                locks: Vec::new(),
                center: block_center(pos),
            };
            self.open_provided(&provider, commands, shared, scores, followups);
            return Some(Used::Success { to_self: false });
        }
        if rule == UseRule::Lectern && !is_true(state, HAS_BOOK) {
            return Some(Used::Consume);
        }
        if !matches!(
            rule,
            UseRule::CraftingTable
                | UseRule::Chest
                | UseRule::Barrel
                | UseRule::ShulkerBox
                | UseRule::Dispenser
                | UseRule::Hopper
                | UseRule::BrewingStand
                | UseRule::Furnace
                | UseRule::Lectern
                | UseRule::Crafter
        ) && Station::of(rule).is_none()
        {
            return None;
        }
        let Some(provider) = provider(level, state, pos) else {
            return Some(Used::Success { to_self: false });
        };
        if rule == UseRule::ShulkerBox && !self.shulker_box_opens(shared, pos) {
            return Some(Used::Success { to_self: false });
        }
        match self.locked_out(&shared.world.levels[self.level], &provider) {
            Err(NotPorted) => return Some(Used::Fail),
            Ok(true) => {
                self.refuse_locked(&provider, commands, shared, scores, followups);
                if matches!(rule, UseRule::Chest | UseRule::Barrel | UseRule::ShulkerBox) {
                    self.signal(Signal::AngerPiglins(true));
                }
            }
            Ok(false) => self.open_provided(&provider, commands, shared, scores, followups),
        }
        Some(Used::Success { to_self: false })
    }

    pub(super) fn spectate_menu_block(
        &mut self,
        state: BlockState,
        pos: Pos,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
        followups: &mut Vec<Followup>,
    ) -> Used {
        let Some(provider) = provider(&shared.world.levels[self.level], state, pos) else {
            return Used::Pass;
        };
        let mut acting = Acting::new(commands, false, shared, scores, self.level);
        if !provider.looted.is_empty() {
            self.refuse_spectator(&mut acting);
        } else {
            self.open_menu(provider.kind, &provider.title, None, &mut acting);
        }
        acting.finish(followups);
        Used::Consume
    }

    pub(super) fn refuse_spectator(&mut self, acting: &mut Acting) {
        self.refuse_menu(acting);
        let message = compound(vec![("translate", text(SPECTATOR_CANT_OPEN)), ("color", text("red"))]);
        send(acting.commands, calcite_protocol::play::system_chat(&message, true));
    }

    fn open_provided(
        &mut self,
        provider: &Provider,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
        followups: &mut Vec<Followup>,
    ) {
        let mut acting = Acting::new(commands, false, shared, scores, self.level);
        self.unpack_for_player(&provider.looted, &mut acting);
        self.open_menu(provider.kind, &provider.title, provider.stat, &mut acting);
        acting.finish(followups);
    }

    pub(super) fn unpack_for_player(&mut self, positions: &[Pos], acting: &mut Acting) {
        for &pos in positions {
            let board = &*acting.scores.board;
            let mut announcements = Vec::new();
            self.unpack_with_trigger(pos, acting.commands, acting.shared, board, &mut announcements);
            acting.others.extend(announcements);
        }
    }

    pub(super) fn unpack_with_trigger(
        &mut self,
        pos: Pos,
        commands: &Outbox,
        shared: &mut Shared,
        board: &Scoreboard,
        announcements: &mut Vec<Broadcast>,
    ) {
        let level = &shared.world.levels[self.level];
        let Some(table) = level.block_entity(pos).and_then(BlockEntity::container).and_then(|container| container.loot.as_ref()) else {
            return;
        };
        let table = table.table.clone();
        let opener = self.generate_container_loot(&table, commands, shared, board, announcements);
        shared.world.levels[self.level].unpack_loot(pos, Some(&opener));
    }

    pub(super) fn generate_container_loot(
        &mut self,
        table: &str,
        commands: &Outbox,
        shared: &mut Shared,
        board: &Scoreboard,
        announcements: &mut Vec<Broadcast>,
    ) -> EntityParams {
        let opener = EntityParams { luck: self.luck(), ..self.loot_user(shared) };
        let (advancements, mut rewards) = self.rewards(commands, shared, board, announcements);
        advancements.generates_container_loot(table, &mut rewards);
        opener
    }

    fn shulker_box_opens(&self, shared: &Shared, pos: Pos) -> bool {
        match shared.world.levels[self.level].shulker_lid_box(pos) {
            Some(lid) => no_collision(&shared.world, self.level, lid, Fluids::Pass),
            None => true,
        }
    }
}
