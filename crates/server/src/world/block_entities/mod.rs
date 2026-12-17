mod beacon;
mod bell;
mod beehive;
mod brewing;
mod bookshelf;
mod brushable;
mod campfire;
mod container;
mod crafter;
mod furnace;
mod gateway;
mod decorated;
mod hopper;
mod jukebox;
mod lectern;
mod level;
pub mod lock;
mod map;
mod piston;
mod catalyst;
pub mod components;
mod sculk;
mod pot;
mod picked;
mod problems;
mod reporting;
pub mod sign;
mod shelf;
mod spawn_equipment;
mod spawn_rules;
mod spawner;
mod test_block;
mod test_instance;
mod vault;
mod trial_spawner;
mod trial_config;
mod trial_potentials;
mod jigsaw;
mod base_command;
mod command_block;
mod structure_block;
mod ticking;
mod hive_ticking;
mod unpack;

use calcite_data::{BlockState, Direction, registry};
use calcite_items::{ItemStack, Value};
use calcite_nbt::{Compound, Tag};

use crate::game::component::{self, Component, Decoding};
use crate::world::conduit::Conduit;
use crate::world::creaking_heart::CreakingHeart;
use crate::world::interaction;

pub use beacon::{BEACON_EFFECTS, Beacon, valid_effect as valid_beacon_effect};
pub use brewing::{BrewingStand, INGREDIENT_SLOT};
pub use beehive::Beehive;
pub use picked::set_block_state_property;
pub use hive_ticking::{HiveRelease, Release, ReleaseStatus};
pub(in crate::world) use beehive::occupant;
pub use bookshelf::Bookshelf;
pub use brushable::Brushable;
pub use campfire::Campfire;
pub use container::{Container, LootTable, load_items, save_items};
pub use crafter::Crafter;
pub use furnace::Furnace;
pub use gateway::Gateway;
pub use decorated::{Banner, Skull, name_value};
pub use hopper::Hopper;
pub use lectern::{Lectern, clamp_page, has_book, page_count, resolve_book, unresolved_written};
pub use jukebox::{Jukebox, Replaced, comparator_output as jukebox_output, has_finished, is_music_disc, song_of};
pub use level::{item_data_contains, item_data_present};
pub use map::{BlockEntities, BlockPosKey};
pub use piston::MovingPiston;
pub use catalyst::SculkCatalyst;
pub use sculk::{SculkSensor, SculkShrieker};
pub use pot::DecoratedPot;
pub use ticking::{BlockEntityRules, BlockEntityStep, PlayerSpot, Ticker, Tickers};
pub use components::ComponentMap;
pub use sign::Sign;
pub use shelf::Shelf;
pub use spawn_equipment::EquipmentTable;
pub use spawn_rules::LightLimits;
pub use spawner::{Spawner, spawn_data};
pub use test_block::TestBlock;
pub use test_instance::{TestData, TestInstance};
pub use vault::Vault;
pub use bell::Bell;
pub use trial_spawner::TrialSpawner;
pub use trial_config::{TrialSpawnerConfig, spawned_entity};
pub use jigsaw::{Jigsaw, joint_named};
pub use base_command::{BaseCommandBlock, Perform};
pub use command_block::CommandBlock;
pub use structure_block::{MIRRORS, MODES, ROTATIONS, StructureBlock};

pub type Pos = [i32; 3];

const BLOCK_ENTITY_TYPES: &str = "minecraft:block_entity_type";
const COMPONENTS: &str = "components";
const TRIGGERED: &str = "triggered";
const CUSTOM_NAME_COMPONENT: &str = "minecraft:custom_name";
const SHERDS_DROP: &str = "minecraft:sherds";
const CONTENTS_DROP: &str = "minecraft:contents";
const SHULKER_BOX: &str = "minecraft:shulker_box";
const CHAIN_COMMAND_BLOCK: &str = "minecraft:chain_command_block";
const COUNTDOWN: &str = "countdown";
pub const NO_COUNTDOWN: i32 = -1;
const TRIAL_SPAWNER_STATE: &str = "trial_spawner_state";
const ACTIVE: &str = "active";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    Empty,
    Bell,
    Container { size: usize, also_when_empty: bool },
    Sign,
    Named,
    Comparator,
    Furnace,
    Brewing,
    Beacon,
    Lectern,
    Crafter,
    MovingPiston,
    Hopper,
    Banner,
    Skull,
    Jukebox,
    Bookshelf,
    Pot,
    Brushable,
    Shelf,
    Beehive,
    Campfire,
    Gateway,
    Spawner,
    SculkSensor,
    SculkShrieker,
    SculkCatalyst,
    Statue,
    TestBlock,
    Jigsaw,
    CommandBlock,
    StructureBlock,
    PotentSulfur,
    TestInstance,
    Conduit,
    CreakingHeart,
    Vault,
    TrialSpawner,
}

fn family(kind: u16) -> Family {
    match type_name(kind) {
        "minecraft:chest" | "minecraft:trapped_chest" | "minecraft:barrel" => Family::Container {
            size: 27,
            also_when_empty: true,
        },
        "minecraft:dispenser" | "minecraft:dropper" => Family::Container {
            size: 9,
            also_when_empty: true,
        },
        SHULKER_BOX => Family::Container {
            size: 27,
            also_when_empty: false,
        },
        "minecraft:sign" | "minecraft:hanging_sign" => Family::Sign,
        "minecraft:enchanting_table" => Family::Named,
        "minecraft:comparator" => Family::Comparator,
        "minecraft:furnace" | "minecraft:blast_furnace" | "minecraft:smoker" => Family::Furnace,
        "minecraft:brewing_stand" => Family::Brewing,
        "minecraft:beacon" => Family::Beacon,
        "minecraft:lectern" => Family::Lectern,
        "minecraft:crafter" => Family::Crafter,
        "minecraft:piston" => Family::MovingPiston,
        "minecraft:hopper" => Family::Hopper,
        "minecraft:banner" => Family::Banner,
        "minecraft:skull" => Family::Skull,
        "minecraft:jukebox" => Family::Jukebox,
        "minecraft:chiseled_bookshelf" => Family::Bookshelf,
        "minecraft:decorated_pot" => Family::Pot,
        "minecraft:brushable_block" => Family::Brushable,
        "minecraft:shelf" => Family::Shelf,
        "minecraft:beehive" => Family::Beehive,
        "minecraft:sculk_sensor" | "minecraft:calibrated_sculk_sensor" => Family::SculkSensor,
        "minecraft:sculk_shrieker" => Family::SculkShrieker,
        "minecraft:sculk_catalyst" => Family::SculkCatalyst,
        "minecraft:campfire" => Family::Campfire,
        "minecraft:end_gateway" => Family::Gateway,
        "minecraft:mob_spawner" => Family::Spawner,
        "minecraft:copper_golem_statue" => Family::Statue,
        "minecraft:test_block" => Family::TestBlock,
        "minecraft:jigsaw" => Family::Jigsaw,
        "minecraft:command_block" => Family::CommandBlock,
        "minecraft:structure_block" => Family::StructureBlock,
        "minecraft:potent_sulfur" => Family::PotentSulfur,
        "minecraft:test_instance_block" => Family::TestInstance,
        "minecraft:conduit" => Family::Conduit,
        "minecraft:creaking_heart" => Family::CreakingHeart,
        "minecraft:vault" => Family::Vault,
        "minecraft:trial_spawner" => Family::TrialSpawner,
        "minecraft:bell" => Family::Bell,
        "minecraft:bed" | "minecraft:ender_chest" | "minecraft:end_portal" | "minecraft:daylight_detector" => Family::Empty,
        other => unreachable!("the block entity type {other} has no family"),
    }
}

pub fn type_name(kind: u16) -> &'static str {
    registry(BLOCK_ENTITY_TYPES)
        .and_then(|types| types.name_of(usize::from(kind)))
        .expect("block entity types come from the registry")
}

pub fn type_id(name: &str) -> Option<u16> {
    registry(BLOCK_ENTITY_TYPES)?.id_of(name).and_then(|id| u16::try_from(id).ok())
}

pub fn created_with_block(kind: u16) -> bool {
    family(kind) != Family::MovingPiston
}

#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    Empty,
    Bell(Box<Bell>),
    Container(Container),
    Sign(Box<Sign>),
    Named(Option<Box<Component>>),
    Comparator(i32),
    Furnace(Furnace),
    Brewing(BrewingStand),
    Beacon(Beacon),
    Lectern(Lectern),
    Crafter(Crafter),
    MovingPiston(MovingPiston),
    Hopper(Hopper),
    Banner(Banner),
    Skull(Skull),
    Jukebox(Jukebox),
    Bookshelf(Bookshelf),
    Pot(DecoratedPot),
    Brushable(Brushable),
    Shelf(Shelf),
    Beehive(Beehive),
    Campfire(Campfire),
    Gateway(Gateway),
    Spawner(Spawner),
    SculkSensor(Box<SculkSensor>),
    SculkShrieker(Box<SculkShrieker>),
    SculkCatalyst(SculkCatalyst),
    Statue,
    TestBlock(TestBlock),
    Jigsaw(Jigsaw),
    CommandBlock(CommandBlock),
    PotentSulfur(i32),
    TestInstance(Box<TestInstance>),
    Conduit(Box<Conduit>),
    CreakingHeart(Box<CreakingHeart>),
    Vault(Box<Vault>),
    TrialSpawner(Box<TrialSpawner>),
    StructureBlock(Box<StructureBlock>),
}

pub struct EntityLoot {
    pub facts: calcite_loot::BlockEntityFacts,
    pub dynamic: Vec<(&'static str, Vec<ItemStack>)>,
}

static SERIALS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[derive(Clone, Debug)]
pub struct BlockEntity {
    pub kind: u16,
    pub pos: Pos,
    pub state: BlockState,
    pub data: Data,
    pub components: ComponentMap,
    pub plugin_values: Option<Box<Compound>>,
    pub serial: u64,
}

pub enum Loading {
    FromChunk,
    InLevel,
}

impl BlockEntity {
    pub fn new(kind: u16, pos: Pos, state: BlockState) -> BlockEntity {
        let data = match family(kind) {
            Family::Empty => Data::Empty,
            Family::Bell => Data::Bell(Box::default()),
            Family::Container { size, also_when_empty } => Data::Container(Container::new(size, also_when_empty)),
            Family::Sign => Data::Sign(Box::default()),
            Family::Named => Data::Named(None),
            Family::Comparator => Data::Comparator(0),
            Family::Furnace => Data::Furnace(Furnace::default()),
            Family::Brewing => Data::Brewing(BrewingStand::default()),
            Family::Beacon => Data::Beacon(Beacon::default()),
            Family::Lectern => Data::Lectern(Lectern::default()),
            Family::Crafter => Data::Crafter(Crafter::new(interaction::is_true(state, TRIGGERED))),
            Family::MovingPiston => Data::MovingPiston(MovingPiston::default()),
            Family::Hopper => Data::Hopper(Hopper::new()),
            Family::Banner => Data::Banner(Banner::default()),
            Family::Skull => Data::Skull(Skull::default()),
            Family::Jukebox => Data::Jukebox(Jukebox::default()),
            Family::Bookshelf => Data::Bookshelf(Bookshelf::default()),
            Family::Pot => Data::Pot(DecoratedPot::default()),
            Family::Brushable => Data::Brushable(Brushable::default()),
            Family::Shelf => Data::Shelf(Shelf::default()),
            Family::Beehive => Data::Beehive(Beehive::default()),
            Family::Campfire => Data::Campfire(Campfire::default()),
            Family::Gateway => Data::Gateway(Gateway::default()),
            Family::Spawner => Data::Spawner(Spawner::default()),
            Family::SculkSensor => Data::SculkSensor(Box::default()),
            Family::SculkShrieker => Data::SculkShrieker(Box::default()),
            Family::SculkCatalyst => Data::SculkCatalyst(SculkCatalyst::default()),
            Family::Statue => Data::Statue,
            Family::TestBlock => Data::TestBlock(TestBlock::new(interaction::value(state, "mode").unwrap_or_default())),
            Family::Jigsaw => Data::Jigsaw(Jigsaw::default()),
            Family::PotentSulfur => Data::PotentSulfur(NO_COUNTDOWN),
            Family::TestInstance => Data::TestInstance(Box::default()),
            Family::Conduit => Data::Conduit(Box::default()),
            Family::CreakingHeart => Data::CreakingHeart(Box::default()),
            Family::Vault => Data::Vault(Box::default()),
            Family::TrialSpawner => Data::TrialSpawner(Box::default()),
            Family::CommandBlock => Data::CommandBlock(CommandBlock::new(state.block().name() == CHAIN_COMMAND_BLOCK)),
            Family::StructureBlock => Data::StructureBlock(Box::new(StructureBlock::new(structure_block::structure_mode(interaction::value(state, "mode").unwrap_or_default())))),
        };
        BlockEntity {
            kind,
            pos,
            state,
            data,
            components: ComponentMap::new(),
            plugin_values: None,
            serial: SERIALS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }

    pub fn load(&mut self, tag: &Compound, loading: Loading) {
        self.load_custom_data(tag, &loading);
        self.components = components::load(tag);
    }

    pub fn load_problems(&self, tag: &Compound) -> Vec<String> {
        problems::load_problems(family(self.kind), tag)
    }

    pub fn load_custom_only(&mut self, tag: &Compound) {
        self.load_custom_data(tag, &Loading::InLevel);
    }

    fn load_custom_data(&mut self, tag: &Compound, loading: &Loading) {
        self.data = self.load_data(tag, loading);
        self.plugin_values = tag.compound("PublicBukkitValues").cloned().map(Box::new);
    }

    fn auto_in_level(&self, loading: &Loading) -> Option<bool> {
        match (&self.data, loading) {
            (Data::CommandBlock(command), Loading::InLevel) => Some(command.auto),
            _ => None,
        }
    }

    fn load_data(&self, tag: &Compound, loading: &Loading) -> Data {
        match family(self.kind) {
            Family::Empty => Data::Empty,
            Family::Bell => match &self.data {
                Data::Bell(bell) => Data::Bell(bell.clone()),
                _ => Data::Bell(Box::default()),
            },
            Family::Container { size, also_when_empty } => Data::Container(Container::load(tag, size, also_when_empty)),
            Family::Sign => Data::Sign(Box::new(match &self.data {
                Data::Sign(sign) => sign.load(tag, matches!(loading, Loading::InLevel)),
                _ => Sign::default().load(tag, matches!(loading, Loading::InLevel)),
            })),
            Family::Named => Data::Named(custom_name(tag, "CustomName")),
            Family::Comparator => Data::Comparator(int_or(tag, "OutputSignal", 0)),
            Family::Furnace => Data::Furnace(match &self.data {
                Data::Furnace(furnace) => furnace.load(tag),
                _ => Furnace::default().load(tag),
            }),
            Family::Brewing => Data::Brewing(match &self.data {
                Data::Brewing(stand) => stand.load(tag),
                _ => BrewingStand::default().load(tag),
            }),
            Family::Beacon => Data::Beacon(match &self.data {
                Data::Beacon(beacon) => beacon.load(tag),
                _ => Beacon::default().load(tag),
            }),
            Family::Lectern => Data::Lectern(Lectern::load(tag)),
            Family::Crafter => Data::Crafter(Crafter::load(tag)),
            Family::MovingPiston => Data::MovingPiston(match &self.data {
                Data::MovingPiston(piston) => piston.load(tag),
                _ => MovingPiston::default().load(tag),
            }),
            Family::Hopper => Data::Hopper(match &self.data {
                Data::Hopper(hopper) => hopper.load(tag),
                _ => Hopper::new().load(tag),
            }),
            Family::Banner => Data::Banner(Banner::load(tag)),
            Family::Skull => Data::Skull(Skull::load(tag)),
            Family::Jukebox => Data::Jukebox(match &self.data {
                Data::Jukebox(jukebox) => jukebox.load(tag),
                _ => Jukebox::default().load(tag),
            }),
            Family::Bookshelf => Data::Bookshelf(Bookshelf::load(tag)),
            Family::Pot => Data::Pot(DecoratedPot::load(tag)),
            Family::Brushable => Data::Brushable(match &self.data {
                Data::Brushable(brushable) => brushable.load(tag),
                _ => Brushable::default().load(tag),
            }),
            Family::Shelf => Data::Shelf(Shelf::load(tag)),
            Family::Beehive => Data::Beehive(Beehive::load(tag)),
            Family::Campfire => Data::Campfire(match &self.data {
                Data::Campfire(campfire) => campfire.load(tag),
                _ => Campfire::default().load(tag),
            }),
            Family::Gateway => Data::Gateway(match &self.data {
                Data::Gateway(gateway) => gateway.load(tag),
                _ => Gateway::default().load(tag),
            }),
            Family::Spawner => Data::Spawner(match &self.data {
                Data::Spawner(spawner) => spawner.load(tag),
                _ => Spawner::default().load(tag),
            }),
            Family::SculkSensor => Data::SculkSensor(Box::new(SculkSensor::load(tag))),
            Family::SculkShrieker => Data::SculkShrieker(Box::new(SculkShrieker::load(tag))),
            Family::SculkCatalyst => Data::SculkCatalyst(SculkCatalyst::load(tag)),
            Family::Statue => Data::Statue,
            Family::TestBlock => Data::TestBlock(TestBlock::load(tag, matches!(&self.data, Data::TestBlock(test) if test.triggered))),
            Family::Jigsaw => Data::Jigsaw(Jigsaw::load(tag, horizontal_front(self.state))),
            Family::PotentSulfur => Data::PotentSulfur(int_or(tag, COUNTDOWN, match self.data {
                Data::PotentSulfur(countdown) => countdown,
                _ => NO_COUNTDOWN,
            })),
            Family::Conduit => Data::Conduit(Box::new(match &self.data {
                Data::Conduit(conduit) => conduit.load(tag),
                _ => Conduit::default().load(tag),
            })),
            Family::CreakingHeart => Data::CreakingHeart(Box::new(match &self.data {
                Data::CreakingHeart(heart) => heart.load(tag),
                _ => CreakingHeart::default().load(tag),
            })),
            Family::TrialSpawner => Data::TrialSpawner(Box::new(match &self.data {
                Data::TrialSpawner(spawner) => spawner.load(tag),
                _ => TrialSpawner::default().load(tag),
            })),
            Family::Vault => {
                let mut vault = match &self.data {
                    Data::Vault(vault) => vault.clone(),
                    _ => Box::default(),
                };
                vault.load(tag);
                Data::Vault(vault)
            }
            Family::TestInstance => {
                let mut test = match &self.data {
                    Data::TestInstance(test) => test.clone(),
                    _ => Box::default(),
                };
                test.load(tag);
                Data::TestInstance(test)
            }
            Family::CommandBlock => Data::CommandBlock(CommandBlock::load(tag, self.auto_in_level(loading))),
            Family::StructureBlock => Data::StructureBlock(Box::new(StructureBlock::load(tag))),
        }
    }

    pub fn container(&self) -> Option<&Container> {
        match &self.data {
            Data::Container(container)
            | Data::Hopper(Hopper { container, .. })
            | Data::Crafter(Crafter { container, .. })
            | Data::Bookshelf(Bookshelf { books: container, .. })
            | Data::Pot(DecoratedPot { contents: container, .. })
            | Data::Shelf(Shelf { items: container, .. })
            | Data::Campfire(Campfire { food: container, .. }) => Some(container),
            _ => None,
        }
    }

    pub fn container_mut(&mut self) -> Option<&mut Container> {
        match &mut self.data {
            Data::Container(container)
            | Data::Hopper(Hopper { container, .. })
            | Data::Crafter(Crafter { container, .. })
            | Data::Bookshelf(Bookshelf { books: container, .. })
            | Data::Pot(DecoratedPot { contents: container, .. })
            | Data::Shelf(Shelf { items: container, .. })
            | Data::Campfire(Campfire { food: container, .. }) => Some(container),
            _ => None,
        }
    }

    pub fn lock(&self) -> Option<&Value> {
        match &self.data {
            Data::Furnace(furnace) => furnace.lock.as_ref(),
            Data::Brewing(stand) => stand.lock.as_ref(),
            Data::Beacon(beacon) => beacon.lock.as_ref(),
            _ => self.container()?.lock.as_ref(),
        }
    }

    pub fn save_custom_only(&self) -> Compound {
        let mut tag = self.save_synced_data();
        if let Some(values) = &self.plugin_values {
            tag.insert("PublicBukkitValues".to_owned(), Tag::Compound((**values).clone()));
        }
        tag
    }

    fn save_synced_data(&self) -> Compound {
        let mut tag = Compound::new();
        match &self.data {
            Data::Empty | Data::Bell(_) | Data::Statue => {}
            Data::Container(container) => container.save(&mut tag),
            Data::Sign(sign) => sign.save(&mut tag),
            Data::Named(name) => {
                if let Some(name) = name {
                    tag.insert("CustomName".to_owned(), component::encode(name));
                }
            }
            Data::Comparator(output) => {
                tag.insert("OutputSignal".to_owned(), Tag::Int(*output));
            }
            Data::Furnace(furnace) => furnace.save(&mut tag),
            Data::Brewing(stand) => stand.save(&mut tag),
            Data::Beacon(beacon) => beacon.save(&mut tag),
            Data::Lectern(lectern) => lectern.save(&mut tag),
            Data::Crafter(crafter) => crafter.save(&mut tag),
            Data::MovingPiston(piston) => piston.save(&mut tag),
            Data::Hopper(hopper) => hopper.save(&mut tag),
            Data::Banner(banner) => banner.save(&mut tag),
            Data::Skull(skull) => skull.save(&mut tag),
            Data::Jukebox(jukebox) => jukebox.save(&mut tag),
            Data::Bookshelf(bookshelf) => bookshelf.save(&mut tag),
            Data::Pot(pot) => pot.save(&mut tag),
            Data::Brushable(brushable) => brushable.save(&mut tag),
            Data::Shelf(shelf) => shelf.save(&mut tag),
            Data::Beehive(hive) => hive.save(&mut tag),
            Data::SculkSensor(sensor) => sensor.save(&mut tag),
            Data::SculkShrieker(shrieker) => shrieker.save(&mut tag),
            Data::SculkCatalyst(catalyst) => catalyst.save(&mut tag),
            Data::Campfire(campfire) => campfire.save(&mut tag),
            Data::Gateway(gateway) => gateway.save(&mut tag),
            Data::Spawner(spawner) => spawner.save(&mut tag),
            Data::TestBlock(test) => test.save(&mut tag),
            Data::Jigsaw(jigsaw) => jigsaw.save(&mut tag),
            Data::CommandBlock(command) => command.save(&mut tag),
            Data::TestInstance(test) => test.save(&mut tag),
            Data::Conduit(conduit) => conduit.save(&mut tag),
            Data::CreakingHeart(heart) => heart.save(&mut tag),
            Data::Vault(vault) => vault.save(&mut tag),
            Data::TrialSpawner(spawner) => spawner.save(&mut tag),
            Data::PotentSulfur(countdown) => {
                tag.insert(COUNTDOWN.to_owned(), Tag::Int(*countdown));
            }
            Data::StructureBlock(structure) => structure.save(&mut tag),
        }
        tag
    }

    pub fn save_without_metadata(&self) -> Compound {
        let mut tag = self.save_custom_only();
        tag.insert(COMPONENTS.to_owned(), components::save(&self.components));
        tag.into_java_order()
    }

    pub fn save_with_full_metadata(&self) -> Compound {
        let mut tag = self.save_custom_only();
        tag.insert(COMPONENTS.to_owned(), components::save(&self.components));
        tag.insert("id".to_owned(), Tag::String(type_name(self.kind).to_owned()));
        let [x, y, z] = self.pos;
        tag.insert("x".to_owned(), Tag::Int(x));
        tag.insert("y".to_owned(), Tag::Int(y));
        tag.insert("z".to_owned(), Tag::Int(z));
        tag.into_java_order()
    }

    pub fn save_for_chunk(&self) -> Compound {
        let mut tag = self.save_with_full_metadata();
        tag.insert("keepPacked".to_owned(), Tag::Byte(0));
        tag.into_java_order()
    }

    pub fn update_tag(&self) -> Compound {
        match self.data {
            Data::Sign(_) | Data::MovingPiston(_) | Data::Beacon(_) | Data::Skull(_) | Data::Pot(_) | Data::Shelf(_) | Data::Gateway(_) | Data::TestBlock(_) | Data::Jigsaw(_) | Data::StructureBlock(_) | Data::TestInstance(_) | Data::Conduit(_) | Data::CreakingHeart(_) => {
                self.save_synced_data().into_java_order()
            }
            Data::Campfire(ref campfire) => campfire.update_tag().into_java_order(),
            Data::Spawner(ref spawner) => spawner.update_tag(),
            Data::Vault(ref vault) => vault.update_tag().into_java_order(),
            Data::TrialSpawner(ref spawner) => spawner.update_tag(interaction::value(self.state, TRIAL_SPAWNER_STATE) == Some(ACTIVE)).into_java_order(),
            Data::Brushable(ref brushable) => brushable.update_tag().into_java_order(),
            Data::Banner(_) => self.save_without_metadata(),
            _ => Compound::new(),
        }
    }

    pub fn has_update_packet(&self) -> bool {
        matches!(
            self.data,
            Data::Sign(_)
                | Data::Beacon(_)
                | Data::Banner(_)
                | Data::Skull(_)
                | Data::Pot(_)
                | Data::Brushable(_)
                | Data::Shelf(_)
                | Data::Campfire(_)
                | Data::Gateway(_)
                | Data::Spawner(_)
                | Data::Statue
                | Data::TestBlock(_)
                | Data::Jigsaw(_)
                | Data::StructureBlock(_)
                | Data::TestInstance(_)
                | Data::Conduit(_)
                | Data::CreakingHeart(_)
                | Data::Vault(_)
                | Data::TrialSpawner(_)
        )
    }

    pub fn loot(&self) -> EntityLoot {
        let dynamic = match &self.data {
            Data::Pot(pot) => vec![(SHERDS_DROP, pot.sherd_drops())],
            Data::Container(container) if type_name(self.kind) == SHULKER_BOX => {
                vec![(CONTENTS_DROP, container.items.iter().map(|item| item.clone().unwrap_or_else(ItemStack::empty)).collect())]
            }
            _ => Vec::new(),
        };
        let name = self.custom_name().map(|name| name.map(decorated::name_value));
        EntityLoot {
            facts: calcite_loot::BlockEntityFacts {
                components: self.collect_components(),
                name,
                saved: calcite_loot::loot_reads().block_entity_data.then(|| self.save_with_full_metadata()),
                slots: if calcite_loot::loot_reads().slots { self.slot_items() } else { calcite_loot::SlotItems::default() },
            },
            dynamic,
        }
    }

    pub fn custom_name(&self) -> Option<Option<&Component>> {
        if let Some(container) = self.container() {
            return Some(container.name.as_deref());
        }
        match &self.data {
            Data::Furnace(furnace) => Some(furnace.name.as_deref()),
            Data::Brewing(stand) => Some(stand.name.as_deref()),
            Data::Named(name) => Some(name.as_deref()),
            Data::Beacon(beacon) => Some(beacon.name.as_deref()),
            Data::Banner(banner) => Some(banner.name.as_deref()),
            _ => None,
        }
    }

}

fn horizontal_front(state: BlockState) -> bool {
    interaction::orientation_front(state).is_some_and(|front| !matches!(front, Direction::Up | Direction::Down))
}

pub fn int_or(tag: &Compound, key: &str, default: i32) -> i32 {
    tag.get(key).and_then(Tag::int_value).unwrap_or(default)
}

pub fn bool_or(tag: &Compound, key: &str, default: bool) -> bool {
    tag.get(key).and_then(Tag::byte_value).map_or(default, |value| value != 0)
}

pub fn decode_text(tag: &Tag) -> Option<Component> {
    component::decode(&Decoding::new(), tag).result_or_partial()
}

pub fn custom_name(tag: &Compound, key: &str) -> Option<Box<Component>> {
    tag.get(key).and_then(decode_text).map(Box::new)
}
