mod rays;
mod advancements;
mod bans;
mod fonts;
mod maps;
mod links;
mod datapacks;
mod angle;
pub(crate) mod transformation;
mod mth;
mod targeting;
mod damage;
pub(crate) mod commands;
pub(crate) mod internals;
pub(crate) mod worldedit;
mod permissions;
mod help;
pub(crate) mod brigadier;
pub(crate) mod config;
mod color;
mod profiles;
mod proxy;
mod players;
mod packets;
mod potions;
mod player_list;
mod metadata;
pub(crate) mod nbt;
mod tiles;
mod moonrise;
pub(crate) use moonrise::{CHUNK_POS,OPAQUE_PREDICATE};
pub(crate) use packets::channel::ACCEPTOR;
pub(crate) use recipes::ITERATOR as RECIPE_ITERATOR;
pub(crate) mod codecs;
mod performance;
mod spark;
mod conversations;
mod providers;
mod statics;
mod serialization;
mod adventure;
mod audience;
mod resource_packs;
mod dialogs;
mod events;
pub use events::world as world_events;
pub use events::player_inventory;
pub use events::smp as smp_events;
mod ping;
pub use ping::{PingQuery,PingReply,SampleEntry};
mod login;
pub use login::Login;
mod enums;
pub(crate) use enums::{BUNGEE_COLOR, CHAT_COLOR};
pub(crate) use proxy::V_PROTOCOL as VELOCITY_PROTOCOL;
mod lifecycle;
mod messaging;
mod recipes;
pub(crate) mod registry;
mod effects;
pub(crate) mod entities;
mod keys;
pub(crate) mod inventory;
pub use inventory::{InventoryClick,InventoryInput,MenuAction};
mod worlds;
mod structures;
mod scoreboards;
mod bossbars;
mod rules;
pub(crate) mod features;
mod snapshot;
mod block_data;
mod signs;
mod smp;
mod block_events;
pub use block_events::{BlockDrops,BlockHooks,Placement};
mod tags;
mod location;
mod bounds;
mod shapes;
mod attributes;
mod services;
pub(crate) mod settings;
pub(crate) mod scheduler;

pub use events::{Respawn,Motion,Change,ChatInput,ChatOutput};
mod interact;
mod loot;
mod enchantments;
pub use interact::{BlockHit,Interact,Interaction,Use};
pub(crate) use events::{base_event_field,has_event_handlers};

use std::collections::HashMap;

use crate::java::arg;
use crate::manifest::{strings, text};
use crate::vm::{Data, Execution, Fault, Member, Result, Value, reference_type};
use crate::Sender;
use commands::Command;

pub(crate) const CRAFT_SERVER:&str="org/bukkit/craftbukkit/CraftServer";
pub(crate) const MINECRAFT_SERVER:&str="net/minecraft/server/MinecraftServer";
const DEDICATED_SERVER:&str="net/minecraft/server/dedicated/DedicatedServer";
const SERVER: &str = "org/bukkit/Server";
const BUKKIT: &str = "org/bukkit/Bukkit";
const PLAYER: &str = "org/bukkit/craftbukkit/entity/CraftPlayer";
const PLAYER_API:&str="org/bukkit/entity/Player";
const PAPER_BUILD:u32=74;
const CONSOLE: &str = "org/bukkit/command/ConsoleCommandSender";
const REMOTE: &str = "org/bukkit/command/RemoteConsoleCommandSender";
pub(crate) const SIMPLE_MANAGER:&str="org/bukkit/plugin/SimplePluginManager";
const MANAGER: &str = "org/bukkit/plugin/PluginManager";
const METADATA: &str = "org/bukkit/plugin/PluginDescriptionFile";
const PAPER_META: &str = "io/papermc/paper/plugin/configuration/PluginMeta";
pub(crate) const PLUGIN: &str = "org/bukkit/plugin/Plugin";
pub(crate) const JAVA_PLUGIN: &str = "org/bukkit/plugin/java/JavaPlugin";
pub(crate) const PROXY_PLUGIN: &str = "net/md_5/bungee/api/plugin/Plugin";
const CONFIGURATION:&str="io/papermc/paper/configuration/ServerConfiguration";
const COMPONENT: &str = "net/kyori/adventure/text/Component";

#[derive(Default)]
pub(crate) struct Bindings {
    rendered_maps: HashMap<i32,(usize,Value)>,
    map_buffers: HashMap<i32,(Value,Vec<u8>)>,
    rendered_viewers: std::collections::HashSet<(i32,u128)>,
    bars: bossbars::Bars,
    pack_callbacks: HashMap<(u128, u128), (usize, Value)>,
    advancements: advancements::Advancements,
    material_ordinals: HashMap<&'static str,usize>,
    placement: Option<block_events::Placement>,
    messaging: messaging::Channels,
    channels: packets::channel::Channels,
    metadata:metadata::Metadata,
    permissions: permissions::Permissions,
    commands: HashMap<String, Command>,
    registered: HashMap<String, Value>,
    registering: bool,
    synced: bool,
    help:help::Help,
    command_updates: std::collections::HashSet<u128>,
    hidden_commands: HashMap<u128,std::collections::HashSet<String>>,
    lifecycle: Vec<lifecycle::Handler>,
    registrar:Option<usize>,
    reloading:bool,
    events: events::Events,
    scheduler: scheduler::Scheduler,
    chunks: worlds::ChunkQueue,
    rates: performance::TickRates,
    services: Vec<services::Registration>,
    windows: HashMap<u128, inventory::Window>,
    senders: HashMap<u128, Value>,
    cookies: smp::Cookies,
    recipes: HashMap<String,usize>,
    serializers: HashMap<String,(usize,String)>,
}

impl Bindings {
    pub fn remove(&mut self, owner: usize) -> bool {
        self.cookies.remove(owner);
        let mut recipes=false;
        self.recipes.retain(|name,id|{
            if *id!=owner{return true;}
            recipes|=calcite_data::RecipeData::remove(name);
            false
        });
        self.serializers.retain(|_,(id,_)|*id!=owner);
        self.services.retain(|s| s.owner != owner);
        self.bars.remove(owner);
        self.pack_callbacks.retain(|_, (plugin, _)| *plugin != owner);
        self.permissions.remove(owner);
        self.messaging.remove(owner);
        self.channels.remove(owner);
        self.metadata.remove(owner);
        self.scheduler.remove(owner);
        self.chunks.remove(owner);
        self.events.remove(owner);
        self.lifecycle.retain(|h| h.owner != owner);
        self.help.remove(owner);
        self.commands.retain(|_, command| command.owner != owner);
        self.registered.retain(|label, _| self.commands.contains_key(label));
        recipes
    }

    pub fn roots(&self, roots: &mut Vec<Value>) {
        roots.extend(self.services.iter().map(|s| s.object));
        roots.extend(self.map_buffers.values().map(|(array,_)| *array));
        self.bars.roots(roots);
        roots.extend(self.pack_callbacks.values().map(|&(_, callback)| callback));
        self.permissions.roots(roots);
        self.messaging.roots(roots);
        self.channels.roots(roots);
        self.metadata.roots(roots);
        self.scheduler.roots(roots);
        self.chunks.roots(roots);
        self.events.roots(roots);
        roots.extend(self.lifecycle.iter().map(|h| h.handler));
        self.help.roots(roots);
        roots.extend(self.commands.values().map(|c| c.object));
        roots.extend(self.registered.values().copied());
        roots.extend(self.senders.values().copied());
        self.cookies.roots(roots);
        for window in self.windows.values(){window.roots(roots);}
    }
}

pub(crate) fn enum_class(class:&str)->bool{matches!(class,inventory::MATERIAL|entities::ENTITY_TYPE|"org/bukkit/potion/PotionType"|"org/bukkit/Particle")||enums::variants(class).is_some()}

pub(crate) fn assignable(name: &str, target: &str) -> bool {
    if name == "org/bukkit/craftbukkit/command/BukkitCommandWrapper" && matches!(target,
        "com/destroystokyo/paper/brigadier/BukkitBrigadierCommand" | "com/mojang/brigadier/Command" | "com/mojang/brigadier/suggestion/SuggestionProvider" | "java/util/function/Predicate") { return true; }
    if target==enums::CLICK_ACTION&&name.strip_prefix(target).is_some_and(|suffix|suffix.starts_with('$')){return true;}
    if target==codecs::RESULT&&matches!(name,codecs::SUCCESS|codecs::ERROR){return true;}
    if codecs::records::assignable(name,target){return true;}
    if name==rays::ITERATOR&&target=="java/util/Iterator"{return true;}
    if fonts::assignable(name,target)||advancements::assignable(name,target){return true;}
    if proxy::assignable(name,target){return true;}
    if target=="java/util/Comparator"&&matches!(name,help::COMPARATOR|help::NAME_COMPARATOR){return true;}
    if spark::assignable(name,target)||conversations::assignable(name,target)||providers::assignable(name,target)||adventure::translator::assignable(name,target){return true;}
    if profiles::auth::assignable(name,target){return true;}
    if registry::blocks::assignable(name,target)||packets::assignable(name,target)||nbt::assignable(name,target)||internals::assignable(name,target){return true;}
    if worldedit::assignable(name,target)||bans::assignable(name,target)||adventure::json::assignable(name,target){return true;}
    match target {
        "com/google/common/collect/Multimap"=>name==profiles::auth::PROPERTY_MAP,
        "org/slf4j/Logger"=>name=="net/kyori/adventure/text/logger/slf4j/ComponentLogger",
        "net/kyori/adventure/text/serializer/ComponentSerializer"=>matches!(name,adventure::MINI|adventure::PLAIN|adventure::LEGACY|adventure::ANSI),
        maps::VIEW=>name==maps::CRAFT_VIEW,
        maps::RENDERER=>name==maps::DEFAULT,
        "org/bukkit/map/MapCanvas"=>name==maps::CANVAS,
        "net/kyori/adventure/text/event/HoverEventSource"=>name=="net/kyori/adventure/text/event/HoverEvent",
        registry::game::HOLDER=>name==registry::game::REFERENCE,
        registry::game::ACCESS=>name==registry::game::FROZEN,
        registry::game::PROVIDER=>matches!(name,registry::game::ACCESS|registry::game::FROZEN),
        registry::game::LOOKUP|registry::game::HOLDER_LOOKUP=>matches!(name,registry::game::REGISTRY|registry::game::DEFAULTED)||(target==registry::game::HOLDER_LOOKUP&&name==registry::game::LOOKUP),
        registry::game::REGISTRY=>matches!(name,registry::game::DEFAULTED|registry::game::MAPPED|registry::game::DEFAULTED_MAPPED),
        registry::game::MAPPED=>matches!(name,registry::game::REGISTRY|registry::game::DEFAULTED|registry::game::DEFAULTED_MAPPED),
        registry::game::WRITABLE|registry::game::GETTER=>matches!(name,registry::game::REGISTRY|registry::game::DEFAULTED|registry::game::MAPPED|registry::game::DEFAULTED_MAPPED),
        registry::game::DEFAULTED|registry::game::DEFAULTED_MAPPED=>matches!(name,registry::game::DEFAULTED|registry::game::DEFAULTED_MAPPED),
        bossbars::BUKKIT=>name==bossbars::KEYED,
        audience::SENDER_SPIGOT=>name==audience::PLAYER_SPIGOT,
        "java/lang/Iterable" => matches!(name,registry::REGISTRY|registry::game::REGISTRY|registry::game::DEFAULTED),
        SERVER=>name==CRAFT_SERVER,
        tags::TAG|"io/papermc/paper/tag/BaseTag"|"java/util/function/Predicate" if name==tags::SET_TAG=>true,
        help::MAP=>name==help::SIMPLE,
        profiles::API_PROFILE=>name==profiles::PROFILE,
        keys::ADVENTURE_KEY => name == keys::KEY,
        _ if recipes::assignable(name,target)=>true,
        "java/util/Iterator" if name==recipes::ITERATOR=>true,
        recipes::CHOICE=>matches!(name,recipes::MATERIAL_CHOICE|recipes::EXACT_CHOICE),
        serialization::SERIALIZABLE => matches!(name,location::LOCATION|location::VECTOR|color::COLOR|inventory::STACK|inventory::CRAFT_STACK|inventory::FIREWORK)||inventory::assignable(name,target),
        "java/lang/Enum" => enum_class(name),
        "io/papermc/paper/entity/TeleportFlag"=>matches!(name,"io/papermc/paper/entity/TeleportFlag$EntityState"|"io/papermc/paper/entity/TeleportFlag$Relative"),
        "org/bukkit/entity/Entity" => entities::is_entity(name),
        features::HOLDER=>features::holder(name),
        features::DEPENDENT=>features::dependent(name),
        "org/bukkit/Keyed" => name==features::FLAG||name==rules::RULE||registry::entry_type(name) || matches!(name,worlds::WORLD|worlds::WORLD_API),
        PLUGIN => matches!(name, JAVA_PLUGIN | "org/bukkit/plugin/PluginBase"),
        "org/bukkit/command/CommandExecutor" | "org/bukkit/command/TabCompleter"
        | "org/bukkit/command/TabExecutor" => name == JAVA_PLUGIN,
        "org/bukkit/entity/LivingEntity" | "org/bukkit/entity/Damageable" => name == entities::MOB,
        audience::AUDIENCE=>matches!(name,SERVER|CRAFT_SERVER|worlds::WORLD|worlds::WORLD_API|audience::FORWARDING|audience::FORWARDING_SINGLE),
        audience::FORWARDING=>name==audience::FORWARDING_SINGLE,
        "org/bukkit/command/Command" => matches!(name,commands::FORMATTED|commands::PLUGIN_COMMAND|"org/bukkit/command/defaults/BukkitCommand"),
        MANAGER=>name==SIMPLE_MANAGER,
        messaging::MESSENGER=>name==messaging::STANDARD,
        "org/bukkit/command/CommandMap"=>matches!(name,"org/bukkit/command/SimpleCommandMap"|commands::CRAFT_MAP),
        "org/bukkit/command/PluginIdentifiableCommand"=>name==commands::PLUGIN_COMMAND,
        adventure::OBJECT_CONTENTS=>name==adventure::SPRITE,
        adventure::CLICK_PAYLOAD=>name==adventure::CLICK_TEXT,
        resource_packs::INFO_LIKE=>matches!(name,adventure::PACK_INFO|adventure::PACK_BUILDER),
        resource_packs::REQUEST_LIKE=>matches!(name,adventure::PACK_REQUEST|adventure::REQUEST_BUILDER),
        "net/kyori/adventure/text/ComponentBuilder"=>name.starts_with("net/kyori/adventure/text/")&&name.ends_with("Component$Builder"),
        "net/kyori/adventure/text/ComponentLike" if name=="net/kyori/adventure/text/TranslationArgument"=>true,
        "net/kyori/adventure/text/ComponentLike"|"net/kyori/adventure/text/ComponentBuilderApplicable" if name.starts_with("net/kyori/adventure/text/")&&name.ends_with("Component$Builder")=>true,
        "net/kyori/adventure/text/format/TextFormat"=>matches!(name,adventure::NAMED_COLOR|adventure::DECORATION|"net/kyori/adventure/text/format/TextColor"),
        COMPONENT | "net/kyori/adventure/text/ComponentLike" | "net/kyori/adventure/text/BuildableComponent" =>
            name.ends_with("Component"),
        "net/kyori/adventure/text/minimessage/tag/resolver/TagResolver" => name.ends_with("TagResolver$Single"),
        "net/kyori/adventure/text/format/StyleBuilderApplicable"=>matches!(name,adventure::DECORATION|adventure::DECORATION_STATE|adventure::NAMED_COLOR|"net/kyori/adventure/text/format/TextColor"|"net/kyori/adventure/text/format/Style"|"net/kyori/adventure/text/event/ClickEvent"|"net/kyori/adventure/text/event/HoverEvent"),
        "net/kyori/adventure/text/format/TextColor" => name.ends_with("NamedTextColor"),
        "org/bukkit/event/Event" => name.ends_with("Event"),
        _ => moonrise::assignable(name,target)||dialogs::assignable(name,target)||lifecycle::assignable(name,target)||block_data::assignable(name,target)||metadata::assignable(name,target)||brigadier::assignable(name, target) || worlds::assignable(name, target) || inventory::assignable(name, target) || config::assignable(name, target) || events::assignable(name, target),
    }
}

impl Execution<'_> {
    pub(crate) fn native_class(&self, class: &str) -> bool {
        if proxy::hidden(self,class){return false;}
        if smp_events::native(class) { return true; }
        if world_events::cancellable(class) || class == "com/destroystokyo/paper/brigadier/BukkitBrigadierCommand" { return true; }
        crate::sponge::visible(self,class)||bans::native(class)||advancements::native(class)||class.starts_with("net/minecraft/")&&calcite_data::vanilla_class(class).is_some()||fonts::native(class)||maps::native(class)||spark::native(class)||conversations::native(class)||moonrise::native(class)||dialogs::native(class)||config::configuration_class(class)||effects::particles::native(class)||lifecycle::native(class)||block_data::native(class)||signs::native(class)||rays::native(class)||damage::native(class)||matches!(class,adventure::DECORATION_STATE|adventure::CLICK_PAYLOAD|adventure::CLICK_TEXT)||adventure::pointers::native(class)||events::chat::native(class)||codecs::native(class)||inventory::vanilla::native(class)||adventure::json::native(class)||ping::native(class)||proxy::native(class)||attributes::native(class)||matches!(class,angle::ANGLE|transformation::TRANSFORMATION|inventory::book::BOOK|inventory::book::BOOK_BUILDER|effects::STOP)||transformation::native(class)||matches!(class,bounds::BOX|bounds::SHAPE|features::FLAG|features::HOLDER|features::DEPENDENT)||matches!(class,scheduler::TASK|scheduler::PAPER_TASK|scheduler::WORKER|scheduler::RUNNABLE|scheduler::SCHEDULER|scheduler::GLOBAL_REGION)||bossbars::native(class)||scoreboards::native(class)||profiles::auth::native(class)||registry::blocks::native(class)||packets::native(class)||!self.data_accessors(class).is_empty()||nbt::native(class)||registry::game::native(class)||self.is_entity_class(class) || internals::superclass(class).is_some() || crate::java::native_class(class) || brigadier::native(class) || registry::entry_type(class) || registry::tags::native(class) || recipes::native(class) || inventory::native(class) || enums::variants(class).is_some() || matches!(class, worldedit::ADAPTER | CRAFT_SERVER | MINECRAFT_SERVER | SERVER | BUKKIT | PLAYER | PLAYER_API | permissions::BASE | "org/bukkit/permissions/Permissible" | "org/bukkit/permissions/ServerOperator" | profiles::storage::LIST | profiles::storage::STORAGE | rules::RULE | rules::RULES | profiles::TEXTURES | profiles::PROFILE | profiles::API_PROFILE | profiles::PROPERTY | profiles::OFFLINE | profiles::OFFLINE_API | JAVA_PLUGIN | PLUGIN | COMPONENT | audience::AUDIENCE | audience::FORWARDING | audience::FORWARDING_SINGLE | MANAGER | SIMPLE_MANAGER
            | enums::BUNGEE_COLOR | commands::tab::STRING_UTIL | commands::tab::ASYNC | commands::tab::COMPLETE | commands::tab::ENTRY | events::PAPER_CHAT | events::INITIAL_SPAWN | events::LEGACY_SPAWN | events::INTERACT | events::AT | events::CONFIGURATION | events::OPEN_SIGN | events::ADVANCEMENT_GRANT | events::PRE_CREATURE_SPAWN | events::PLAYER_SET_SPAWN | events::PLAYER_SPAWN_CHANGE | events::ENTITY_PORTAL_READY | audience::PLAYER_SPIGOT | audience::SENDER_SPIGOT | settings::GLOBAL | settings::PROXIES | settings::BUNGEE_CONFIG | settings::VELOCITY_CONFIG | settings::EXTENSIONS | settings::PAPER | settings::SPIGOT | events::MOUNT | events::DISMOUNT | events::SNEAK | events::SWIM | events::HANDLERS | events::REGISTERED | interact::EVENT | events::FOOD | events::REGAIN | potions::EFFECT | potions::MOB_EFFECT | potions::EFFECTS | potions::INSTANCE | tags::TAG | tags::SET_TAG | tags::MATERIAL_TAGS | "org/bukkit/UnsafeValues" | color::AWT | color::COLOR | effects::SOUND_GROUP | location::BLOCK | location::CRAFT_BLOCK | worlds::ACCESSOR | worlds::WORLD_API | worlds::WORLD | worlds::LEVEL | worlds::LEVEL_DATA | worlds::RESPAWN_DATA | worlds::PALETTES | worlds::STRATEGY | "org/bukkit/Material" | "org/bukkit/Location" | "org/bukkit/ChatColor"
            | "org/bukkit/command/Command" | commands::FORMATTED | commands::PLUGIN_COMMAND | commands::PROXIED | "org/bukkit/command/SimpleCommandMap"
            | help::MAP | help::SIMPLE | "org/bukkit/help/HelpTopic" | "org/bukkit/help/HelpTopicFactory" | "org/bukkit/Keyed" | "org/bukkit/event/Listener" | "org/bukkit/event/server/ServerLoadEvent"
            | registry::KEY | registry::TAG | registry::TYPED | registry::ACCESS | registry::REGISTRY | registry::SOUND | keys::CRAFT_KEY | keys::KEY | keys::ADVENTURE_KEY
            | "io/papermc/paper/event/packet/PlayerChunkLoadEvent"
            | "com/destroystokyo/paper/event/entity/EntityAddToWorldEvent" | "com/destroystokyo/paper/event/entity/EntityRemoveFromWorldEvent"
            | "com/destroystokyo/paper/event/brigadier/CommandRegisteredEvent" | "org/bukkit/craftbukkit/command/BukkitCommandWrapper"
            | "net/kyori/adventure/Adventure"
            | "com/destroystokyo/paper/event/server/ServerTickEndEvent"
            | "io/papermc/paper/configuration/PaperConfigurations" | "io/papermc/paper/configuration/Configuration"
            | "io/papermc/paper/threadedregions/scheduler/RegionScheduler"
            | adventure::MINI | adventure::PLAIN | adventure::PLAIN_BUILDER | adventure::PACK_INFO
            | adventure::PACK_REQUEST | adventure::PACK_BUILDER | adventure::REQUEST_BUILDER
            | resource_packs::INFO_LIKE | resource_packs::REQUEST_LIKE | resource_packs::CALLBACK
            | resource_packs::EVENT | resource_packs::SERVER_PACK
            | "org/bukkit/generator/ChunkGenerator" | "org/bukkit/generator/BlockPopulator" | "org/bukkit/generator/BiomeProvider" | mth::CONVERSIONS
            | "org/bukkit/plugin/PluginLoader" | structures::MANAGER | structures::STRUCTURE | structures::LEGACY
            | CONFIGURATION | keys::BUILD_INFO | PAPER_META | messaging::MESSENGER | messaging::STANDARD | "org/bukkit/command/CommandMap" | "co/aikar/timings/TimingsManager"
            | worlds::BORDER | worlds::SNAPSHOT | worlds::TILE | worlds::spawner::SPAWNER | worlds::BASE_SPAWNER | worlds::SPAWNER
            | entities::FACTORY | entities::SNAPSHOT | entities::TRANSFORMATION | "org/bukkit/entity/Display$Brightness" | "org/bukkit/event/Event" | "org/bukkit/entity/Entity" | "org/bukkit/entity/LivingEntity")
    }

    pub fn api_field(&mut self, field: Member<'_>) -> Result<Option<Value>> {
        if field.class==inventory::stations::MENU {return self.menu_constant(field.name).map(Some);}
        if (field.class==registry::blocks::MAP_COLOR||field.class.starts_with("net/minecraft/world/level/block/"))&&let Some(value)=self.block_constant(field)?{return Ok(Some(value));}
        if let Some(value)=self.codec_field(field)?{return Ok(Some(value));}
        if let Some(value)=self.proxy_field(field)?{return Ok(Some(value));}
        if let Some(value)=self.font_field(field)?{return Ok(Some(value));}
        if inventory::vanilla::native(field.class)&&let Some(value)=self.vanilla_field(field)?{return Ok(Some(value));}
        if let Some(value) = self.packet_field(field)? { return Ok(Some(value)); }
        if let Some(value) = self.moonrise_field(field)? { return Ok(Some(value)); }
        if let Some(value) = self.vanilla_static(field)? { return Ok(Some(value)); }
        let value = match field.class {
            class if field.name=="LOGGER"&&field.descriptor=="Lorg/slf4j/Logger;"&&class.starts_with("net/minecraft/")
                =>self.named("org/slf4j/Logger",class.rsplit(['/','$']).next().unwrap_or(class))?,
            "co/aikar/timings/TimingsManager" if field.name == "hiddenConfigs" => self.list(Vec::new())?,
            packets::position::BLOCK if field.name=="ZERO"=>self.native_block_pos([0,0,0])?,
            "com/velocitypowered/proxy/network/ConnectionManager" if field.name=="SERVER_WRITE_MARK"=>self.server_write_mark()?,
            "net/md_5/bungee/netty/PipelineUtils" if field.name=="LISTENER"=>{
                let name=self.string("ListerInfo")?;
                self.invoke(Member::new("io/netty/util/AttributeKey","valueOf","(Ljava/lang/String;)Lio/netty/util/AttributeKey;"),None,&[name],true)?
            }
            "net/md_5/bungee/protocol/ProtocolConstants" if field.name=="SUPPORTED_VERSIONS"=>{
                let current=self.string(self.vm.environment.version)?;
                self.list(vec![current])?
            }
            "net/md_5/bungee/protocol/ProtocolConstants" if field.name=="SUPPORTED_VERSION_IDS"=>{
                let supported=self.proxy_protocols()?.into_iter().map(|id|self.boxed("java/lang/Integer",Value::Int(id))).collect::<Result<_>>()?;
                self.list(supported)?
            }
            worlds::LEVEL if field.name=="ENTITY_COUNTER"=>self.entity_counter()?,
            attributes::GROUP=>self.slot_group(field.name)?,
            features::FLAG=>self.feature_constant(field.name)?,
            settings::SPIGOT if field.name=="bungee"=>settings::BUNGEE.into(),
            settings::PAPER if field.name=="velocitySupport"=>settings::VELOCITY.into(),
            settings::PAPER|settings::SPIGOT if field.name=="config"=>self.legacy_configuration(field.class)?,
            enums::CHAT_COLOR|enums::BUNGEE_COLOR if field.name=="COLOR_CHAR"=>Value::Int('§' as i32),
            class if field.name=="NAMES"&&field.descriptor=="Lnet/kyori/adventure/util/Index;"&&class.starts_with("net/kyori/adventure/")
                =>self.named(adventure::INDEX,class)?,
            class if enums::variants(class).is_some() => self.enum_value(class, field.name)?,
            brigadier::RESULT_CALLBACK if field.name=="EMPTY"=>self.named(brigadier::RESULT_CALLBACK,"EMPTY")?,
            potions::EFFECTS=>{
                let key=format!("minecraft:{}",field.name.to_ascii_lowercase());
                if (self.vm.environment.entry_id)("minecraft:mob_effect",&key).is_none(){return Err(Fault::new("java/lang/NoSuchFieldError",field.name));}
                self.effect_holder(&key)?
            }
            inventory::components::TYPES=>self.registry_constant(inventory::components::TYPE,field.name)?,
            potions::TYPE=>self.registry_constant(field.class,potions::legacy(field.name))?,
            "net/minecraft/tags/ItemTags" if field.descriptor=="Lnet/minecraft/tags/TagKey;"=>{
                let name=format!("minecraft:{}",field.name.to_ascii_lowercase());
                self.tag_key("minecraft:item",&name)?
            }
            "net/minecraft/world/level/Level"|"net/minecraft/world/level/dimension/LevelStem"|"net/minecraft/world/level/dimension/BuiltinDimensionTypes"
                if matches!(field.name,"OVERWORLD"|"NETHER"|"END")||field.name=="OVERWORLD_CAVES"&&field.class.ends_with("Types")=>{
                let registry=if field.class.ends_with("Types"){"minecraft:dimension_type"}else{"minecraft:dimension"};
                let key=match field.name{"NETHER"=>"minecraft:the_nether","END"=>"minecraft:the_end","OVERWORLD_CAVES"=>"minecraft:overworld_caves",_=>"minecraft:overworld"};
                self.resource_key(registry,key)?
            }
            "net/minecraft/world/level/biome/Biomes" if field.descriptor=="Lnet/minecraft/resources/ResourceKey;"=>{
                let key=format!("minecraft:{}",field.name.to_ascii_lowercase());
                if (self.vm.environment.entry_id)("minecraft:worldgen/biome",&key).is_none(){return Err(Fault::new("java/lang/NoSuchFieldError",field.name));}
                self.resource_key("minecraft:worldgen/biome",&key)?
            }
            worlds::LEVEL|"net/minecraft/world/level/Level" if field.name=="RESOURCE_KEY_CODEC"=>{
                let registry=self.string("minecraft:dimension")?;
                self.resource_key_codec(registry)?
            }
            tags::TAG|tags::SET_TAG=>self.tag_constant(field.name)?,
            tags::MATERIAL_TAGS=>self.material_tag_constant(field.name)?,
            brigadier::registry::INFOS if field.name=="BY_CLASS"=>self.argument_types()?,
            registry::game::BUILTIN|registry::game::REGISTRIES|registry::game::ITEMS|registry::game::ENTITY_TYPE|registry::game::ENTITY_TYPES|registry::game::BLOCK_ENTITY_TYPES|registry::game::ATTRIBUTES|registry::game::GAME_EVENT=>self.built_in_registry(field)?,
            registry::REGISTRY => self.registry(field.name)?,
            registry::KEY=> self.registry_key(field.name)?,
            class if registry::tags::native(class)=>self.tag_key_constant(class,field.name)?,
            scoreboards::CRITERIA=>self.criteria_constant(field.name)?,
            rules::RULE|rules::RULES=>self.rule_constant(field.name)?,
            damage::EFFECT if calcite_data::damage_effect_sound(&field.name.to_ascii_lowercase()).is_some()=>self.named(field.class,field.name)?,
            adventure::pointers::IDENTITY=>self.identity_pointer(field.name)?,
            class if registry::entry_type(class)&&!matches!(class,"org/bukkit/Material"|"org/bukkit/entity/EntityType") => self.registry_constant(field.class, field.name)?,
            brigadier::SYNTAX if field.name == "BUILT_IN_EXCEPTIONS" => self.named(brigadier::EXCEPTIONS, "exceptions")?,
            brigadier::PERMISSION_PREDICATE if field.name=="ALWAYS_PASS"=>self.boxed(brigadier::PERMISSION_PREDICATE,Value::Int(0))?,
            lifecycle::REGISTRY_EVENTS=>{
                let registry=self.registry_key(field.name)?;
                self.named(lifecycle::PROVIDER_TYPE,&self.text(registry)?.to_owned())?
            }
            worlds::LEVEL if field.name=="END_SPAWN_POINT"=>self.native_block_pos([100,50,0])?,
            worlds::LEVEL|"net/minecraft/world/level/Level" if field.name=="DEFAULT_EXPLOSION_BLOCK_PARTICLES"=>self.named("net/minecraft/util/random/WeightedList",field.name)?,
            "net/minecraft/world/flag/FeatureFlags" if matches!(field.name,"VANILLA_SET"|"DEFAULT_FLAGS")=>self.feature_set(&["minecraft:vanilla"])?,
            "net/minecraft/commands/CommandPermissionLevels"=>{
                let level=match field.name{
                    "LEVEL_ALL"=>0,"LEVEL_MODERATORS"=>1,"LEVEL_GAMEMASTERS"=>2,
                    "LEVEL_ADMINS"=>3,"LEVEL_OWNERS"=>4,_=>return Ok(None)
                };
                self.boxed("net/minecraft/server/permissions/PermissionCheck",Value::Int(level))?
            }
            keys::BUILD_INFO if field.name == "BRAND_PAPER_ID" => self.key("papermc:paper")?,
            keys::BUILD_INFO if field.name == "BRAND_FOLIA_ID" => self.key("papermc:folia")?,
            lifecycle::TYPES if matches!(field.name, "DATAPACK_DISCOVERY" | "COMMANDS" | "TAGS") => {
                let ty = reference_type(field.descriptor).ok_or_else(|| Fault::missing(&field))?;
                self.named(ty, field.name)?
            }
            enums::BUNGEE_COLOR=>self.bungee_color(field.name)?,
            "net/kyori/adventure/text/minimessage/tag/ParserDirective" if field.name=="RESET"=>self.named(adventure::TAG,"reset")?,
            adventure::ORDER if matches!(field.name,"DEPTH_FIRST"|"BREADTH_FIRST")=>self.named(field.class,field.name)?,
            "net/minecraft/world/inventory/InventoryMenu" if field.name.starts_with("EMPTY_")=>{
                let icon=format!("minecraft:container/{}",field.name.to_ascii_lowercase());
                self.named(keys::IDENTIFIER,&icon)?
            }
            inventory::MENU_TYPE if matches!(field.name,"GENERIC_9x1"|"GENERIC_9x2"|"GENERIC_9x3"|"GENERIC_9x4"|"GENERIC_9x5"|"GENERIC_9x6")=>self.named(field.class,field.name)?,
            inventory::NMS_STACK if field.name=="EMPTY"=>self.empty_native_stack()?,
            angle::ANGLE if field.name=="ZERO"=>self.euler_angle([0.;3])?,
            transformation::TRANSFORMATION if field.name=="IDENTITY"=>self.identity_transformation()?,
            color::COLOR|color::AWT=>self.color_constant(field.class,field.name)?,
            structures::LEGACY=>return self.legacy_structure_type(field.name),
            inventory::MATERIAL=>self.material_constant(field.name)?,
            inventory::DATA_TYPE=>self.data_type(field.name)?,
            entities::ENTITY_TYPE=>{
                let key=inventory::material_id(field.name);
                if self.vm.classes.entities.entity_class(&key).is_some(){self.registry_entry(field.class,&key)?}
                else{self.named(field.class,field.name)?}
            }
            adventure::render::FORMAT=>self.standard_format(field.name)?,
            adventure::NAMED_COLOR=>self.named(field.class,&field.name.to_ascii_lowercase())?,
            _ => return Ok(None),
        };
        Ok(Some(value))
    }

    pub(crate) fn module(&self, this: Value) -> usize {
        self.object(this).map_or(self.owner, |o| o.owner)
    }

    fn is_plugin(&self, this: Value) -> bool {
        this != Value::Null && self.vm.plugins.get(self.module(this)).is_some_and(|p|p.instance == this)
    }

    fn plugin_metadata(&mut self, m: Member<'_>, this: Value) -> Result<Option<Value>> {
        let id = self.module(this);
        let plugin = &self.vm.plugins[id];
        let info = &plugin.info;
        let result = match m.name {
            "getName" | "getDisplayName" => self.string(info.name.clone())?,
            "getVersion" => self.string(info.version.clone())?,
            "getLoad"|"getLoadOrder"=>self.enum_value("org/bukkit/plugin/PluginLoadOrder",if info.metadata["load"]=="STARTUP"{"STARTUP"}else{"POSTWORLD"})?,
            "getMain" | "getMainClass" => self.string(info.main.replace('/', "."))?,
            "getFullName" => self.string(format!("{} v{}", info.name, info.version))?,
            "getDescription" | "getWebsite" | "getAPIVersion" | "getApiVersion" | "getPrefix" => {
                let key = match m.name {
                    "getDescription" => "description",
                    "getWebsite" => "website",
                    "getPrefix" => "prefix",
                    _ => "api-version",
                };
                if let Some(s) = text(&info.metadata[key]) { self.string(s)? } else { Value::Null }
            }
            "getCommands" => {
                if let Some(value) = self.object(this)?.get("commands") {
                    value
                } else {
                    let declared = serde_json::Value::Object(info.metadata["commands"].as_object().cloned().unwrap_or_default());
                    let commands = self.decode_data(declared, "java/util/LinkedHashMap")?;
                    self.put(commands, "immutable", true.into())?;
                    self.put(this, "commands", commands)?;
                    commands
                }
            }
            "getPermissions" => {
                if let Some(value) = self.object(this)?.get("permissions") { value } else {
                    let declared = self.declared_permissions(id)?;
                    let permissions = self.list(declared)?;
                    self.put(this, "permissions", permissions)?;
                    permissions
                }
            }
            "getPluginDependencies" | "getPluginSoftDependencies" | "getLoadBeforePlugins" | "getProvidedPlugins" => {
                let (field, wanted): (&str, fn(&serde_json::Value) -> bool) = match m.name {
                    "getPluginDependencies" => ("depend", |entry| entry["required"].as_bool().unwrap_or(true)),
                    "getPluginSoftDependencies" => ("softdepend", |entry| !entry["required"].as_bool().unwrap_or(true)),
                    "getLoadBeforePlugins" => ("loadbefore", |entry| entry["load"].as_str() == Some("AFTER")),
                    _ => ("provides", |_| false),
                };
                let mut values = strings(&info.metadata[field]);
                for (name, entry) in info.metadata["dependencies"]["server"].as_object().into_iter().flatten() {
                    if wanted(entry) && !values.contains(name) { values.push(name.clone()); }
                }
                let list = values.into_iter().map(|v| self.string(v)).collect::<Result<Vec<_>>>()?;
                self.list(list)?
            }
            "getLibraries" | "getAuthors" | "getContributors" | "getDepend" | "getSoftDepend" | "getLoadBefore" | "getProvides" => {
                let field = m.name[3..].to_ascii_lowercase();
                let mut values = strings(&info.metadata[&field]);
                if field == "authors" { values.extend(strings(&info.metadata["author"])); }
                let list = values.into_iter().map(|v| self.string(v)).collect::<Result<Vec<_>>>()?;
                self.list(list)?
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    pub fn api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        if matches!(m.name,"getHealth"|"getMaxHealth"|"getAbsorptionAmount"|"setHealth"|"setMaxHealth"|"resetMaxHealth"|"setAbsorptionAmount"|"damage"|"getKiller"|"getLastDamageCause"|"clearLastDamageCause"|"setLastDamageCause")&&m.class.starts_with("org/bukkit/entity/")&&let Some(value)=self.entity_combat_api(m,this,args)?{return Ok(Some(value));}
        if matches!(m.name,"test"|"run"|"getSuggestions") && self.vm.heap.class(this).ok()==Some("org/bukkit/craftbukkit/command/BukkitCommandWrapper") {
            let command=self.field(this,"bukkitCommand");
            let value=first()?;
            if m.name=="run" { return self.run_wrapper(this,value).map(Some); }
            if m.name=="test" {
                let from=self.as_sender(self.field(value,"sender")).ok_or_else(Fault::null)?;
                return Ok(Some(self.can_execute(command,from)?.into()));
            }
            let input=self.field(value,"input");
            let sender=self.field(self.field(value,"source"),"sender");
            let line=self.text(input)?.to_owned();
            let (label,rest)=line.split_once(' ').unwrap_or((&line,""));
            let suggestions=self.bukkit_suggestions(command,sender,label,rest,&line)?;
            return self.java_suggestions(input,suggestions).map(Some);
        }
        if rays::applies(m)&&let Some(value)=self.ray_api(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=crate::sponge::dispatch(self,m,this,args)?{return Ok(Some(value));}
        if fonts::native(m.class)&&let Some(value)=self.font_api(m,this,args)?{return Ok(Some(value));}
        if m.name=="sendMap"&&m.descriptor=="(Lorg/bukkit/map/MapView;)V" {
            self.send_map_view(this,arg(args,0)?)?;
            return Ok(Some(Null));
        }
        if (maps::native(m.class)||matches!(m.class,BUKKIT|SERVER|CRAFT_SERVER)&&matches!(m.name,"createMap"|"getMap"))&&let Some(value)=self.map_api(m,this,args)?{return Ok(Some(value));}
        if (datapacks::native(m.class)||matches!(m.class,BUKKIT|SERVER|CRAFT_SERVER)&&m.name=="getDatapackManager")&&let Some(value)=self.datapack_api(m,this,args)?{return Ok(Some(value));}
        if (links::native(m.class)||matches!(m.class,BUKKIT|SERVER|CRAFT_SERVER)&&m.name=="getServerLinks")&&let Some(value)=self.links_api(m,this,args)?{return Ok(Some(value));}
        if damage::native(m.class)&&let Some(value)=self.damage_api(m,this,args)?{return Ok(Some(value));}
        if (events::chat::native(m.class)||matches!(m.class,events::PAPER_CHAT|"org/bukkit/event/player/AsyncPlayerChatEvent"|"org/bukkit/event/player/PlayerChatEvent"))&&let Some(result)=self.chat_method(m,this,args)?{return Ok(Some(result));}
        if m.class.starts_with("net/kyori/option/"){return self.option_api(m,this,args);}
        if spark::native(m.class)&&let Some(value)=self.spark_api(m,this,args)?{return Ok(Some(value));}
        if conversations::native(m.class)&&let Some(value)=self.conversation_api(m,this,args)?{return Ok(Some(value));}
        if providers::native(m.class)&&let Some(value)=self.int_provider_api(m,this,args)?{return Ok(Some(value));}
        if adventure::json::native(m.class)&&let Some(value)=self.component_codec(m,this,args)?{return Ok(Some(value));}
        if ping::applies(m.class)&&let Some(value)=self.ping_api(m,this,args)?{return Ok(Some(value));}
        if proxy::applies(m.class)&&let Some(value)=self.proxy_server_api(m,this,args)?{return Ok(Some(value));}
        if matches!(m.name,"isEnabled"|"requiredFeatures"|"getFeatureFlags"|"getKey"|"key")&&let Some(value)=self.feature_api(m,this,args)?{return Ok(Some(value));}
        if (registry::blocks::native(m.class)||matches!(m.name,"getBlockState"|"getChunkIfLoaded"))&&let Some(value)=self.native_blocks(m,this,args)?{return Ok(Some(value));}
        let m=if m.class==SIMPLE_MANAGER{Member::new(MANAGER,m.name,m.descriptor)}else{m};
        let id = self.module(this);
        let ty = self.vm.heap.class(this).unwrap_or_default().to_owned();
        if (moonrise::native(m.class)||moonrise::native(&ty)||matches!(m.class,MINECRAFT_SERVER|worlds::LEVEL|registry::blocks::SECTION|registry::blocks::CHUNK))&&let Some(value)=self.moonrise_api(m,this,args)?{return Ok(Some(value));}
        if ty==effects::SOUND_BUILDER&&m.name=="build"{return self.effects(m,this,args);}
        if (attributes::native(m.class)||matches!(m.name,"getAttribute"|"getAttributes"|"getAttributeBaseValue"|"getAttributeValue"))&&let Some(value)=self.attribute_api(m,this,args)?{return Ok(Some(value));}
        if matches!(m.class,shapes::SHAPES|shapes::VOXEL){return self.shape_api(m,this,args);}
        if matches!(m.class,bounds::BOX|bounds::SHAPE){return self.bounds_api(m,this,args);}
        if matches!(m.class,commands::tab::STRING_UTIL|commands::tab::ASYNC|commands::tab::COMPLETE|commands::tab::ENTRY)&&let Some(value)=self.tab_api(m,this,args)?{return Ok(Some(value));}
        if matches!(m.class,CRAFT_SERVER|MINECRAFT_SERVER|profiles::storage::LIST|profiles::storage::DEDICATED|profiles::storage::STORAGE)
            &&let Some(value)=self.player_storage(m,args)?{return Ok(Some(value));}
        if profiles::auth::native(m.class) {return self.auth_profile(m,this,args);}
        if (packets::native(m.class)||m.class==worlds::LEVEL||ty==packets::CONNECTION) && let Some(value)=self.packet_api(m,this,args)? {
            return Ok(Some(value));
        }
        if inventory::vanilla::native(m.class)&&let Some(value)=self.vanilla_value_api(m,this,args)?{return Ok(Some(value));}
        if (codecs::native(m.class)||m.class==MINECRAFT_SERVER&&matches!(m.name,"getDataStorage"|"getWorldPath")||ty==inventory::NMS_STACK||m.name=="createSerializationContext")
            &&let Some(value)=self.codec_api(m,this,args)?{return Ok(Some(value));}
        if tiles::applies(m.class)&&let Some(value)=self.tile_api(m,this,args)?{return Ok(Some(value));}
        if nbt::native(m.class)||nbt::native(&ty){return self.nbt_api(m,this,args);}
        if ty.starts_with("io/calcite/worldedit/"){return self.worldedit_api(m,this,args);}
        if m.class==events::CONFIGURATION{
            if m.name=="getProfile"{return Ok(Some(self.field(this,"profile")));}
            if let Some(value)=self.dialog_api(m,this,args)?{return Ok(Some(value));}
        }
        if (dialogs::native(m.class) || dialogs::native(&ty)) && let Some(value) = self.dialog_api(m, this, args)? { return Ok(Some(value)); }
        if matches!(ty.as_str(),login::PRE|login::LOGIN)&&let Some(v)=self.login_api(m,this,args)?{return Ok(Some(v));}
        let server = matches!(m.class, BUKKIT | SERVER | CRAFT_SERVER) || matches!(ty.as_str(),SERVER|CRAFT_SERVER);
        if bans::native(m.class) || server && matches!(m.name,"getBanList"|"banIP"|"unbanIP"|"getIPBans"
            |"getBannedPlayers"|"getOperators"|"getWhitelistedPlayers")
            || matches!(ty.as_str(),PLAYER|profiles::OFFLINE) && matches!(m.name,"ban"|"banIp") {
            return self.ban_api(m,this,args);
        }
        if advancements::handles(m.class,m.name)&&let Some(value)=self.advancement_api(m,this,args,server)?{return Ok(Some(value));}
        if recipes::native(m.class)||ty==recipes::ITERATOR||server&&matches!(m.name,"addRecipe"|"removeRecipe"|"getRecipe"|"getRecipesFor"|"recipeIterator"|"updateRecipes"){
            return self.recipe_api(m,this,args);
        }
        if bossbars::native(m.class)||server&&matches!(m.name,"createBossBar"|"getBossBar"|"getBossBars"|"removeBossBar")||m.name=="getKey"&&ty==bossbars::KEYED {
            return self.boss_bar_api(m,this,args,server);
        }
        if scoreboards::native(m.class)||server&&m.name=="getScoreboardManager"||ty==PLAYER&&matches!(m.name,"setScoreboard"|"getScoreboard")
            ||m.name=="getScoreboardEntryName"&&self.is_entity_class(&ty){
            return self.scoreboard_api(m,this,args);
        }
        if (server || matches!(m.class,settings::GLOBAL|settings::PROXIES|settings::EXTENSIONS)) && let Some(value)=self.settings_api(m)? {return Ok(Some(value));}
        let plugin = self.is_plugin(this) || matches!(m.class, JAVA_PLUGIN | PLUGIN | PROXY_PLUGIN);
        if m.class==angle::ANGLE||ty==angle::ANGLE{return self.euler_angle_api(m,this,args);}
        if transformation::native(m.class)||transformation::native(&ty){return self.transformation_api(m,this,args);}
        if m.class==targeting::CONDITIONS&&let Some(value)=self.targeting_api(m,this,args)?{return Ok(Some(value));}
        if m.class==mth::MTH{return self.mth_api(m,args);}
        if m.class==mth::CONVERSIONS{return self.number_conversions(m,args);}
        if matches!(m.class,color::COLOR|color::DYE|color::AWT)||matches!(ty.as_str(),color::COLOR|color::AWT){
            if let Some(value)=self.color_api(m,this,args)?{return Ok(Some(value));}
        }
        if resource_packs::applies(m, &ty) && let Some(value) = self.resource_pack_api(m, this, args, server)? {
            return Ok(Some(value));
        }
        if audience::applies(m)&&let Some(value)=self.audience_api(m,this,args,server)?{return Ok(Some(value));}
        if matches!(m.name,"createBlockData"|"sendBlockChange"|"sendMultiBlockChange")||block_data::native(&ty)||block_data::native(m.class)&&this==Null||ty==inventory::MATERIAL{
            if let Some(value)=self.block_data_api(m,this,args,server)?{return Ok(Some(value));}
        }
        if (m.class==enchantments::ENCHANTMENT||ty==enchantments::ENCHANTMENT)&&let Some(value)=self.enchantment_api(m,this,args)?{return Ok(Some(value));}
        if m.class==loot::LOOT_TABLES&&let Some(value)=self.loot_tables_api(m,this,args)?{return Ok(Some(value));}
        if let Some(variants) = enums::variants(m.class)
            && let Some(value) = self.enum_api(m, this, args, variants)?
        { return Ok(Some(value)); }
        if (m.class.starts_with("org/bukkit/permissions/")||matches!(m.class,MANAGER|permissions::DEFAULTS)||self.as_sender(this).is_some())
            && let Some(value)=self.permissions_api(m,this,args)? {return Ok(Some(value));}
        if m.class.starts_with("org/bukkit/help/")||matches!(m.class,help::SIMPLE|help::CUSTOM)||server&&m.name=="getHelpMap"{
            return self.help_api(m,this,args);
        }
        let result = match (m.class, m.name) {
            ("net/minecraft/util/RandomSource","createThreadSafe"|"create")=>{
                let source=self.new_object("net/minecraft/util/RandomSource")?;
                let rng=self.new_object("java/util/Random")?;
                let descriptor=if args.is_empty(){"()V"}else{"(J)V"};
                self.library(Member::new("java/util/Random","<init>",descriptor),rng,args)?;
                self.put(source,"random",rng)?;
                source
            }
            ("net/minecraft/util/RandomSource","nextInt"|"nextLong"|"nextFloat"|"nextDouble"|"nextBoolean"|"setSeed")=>{
                return self.library(Member::new("java/util/Random",if m.name=="setSeed"{"<init>"}else{m.name},m.descriptor),self.field(this,"random"),args)
            }
            (structures::MANAGER|structures::STRUCTURE|structures::LEGACY,_)=>return self.structure_api(m,this,args),
            (rules::RULE,_)=>return self.rule_api(m,this,args),
            (tags::SET_TAG,_)=>return self.set_tag_api(m,this,args),
            (_,_) if ty==tags::SET_TAG=>return self.set_tag_api(m,this,args),
            (tags::TAG,_)=>return self.tag_api(m,this,args),
            (_,"getTag"|"getTags") if server=>return self.tag_api(m,this,args),
            (class,_) if class.starts_with("org/bukkit/metadata/")&&class!="org/bukkit/metadata/Metadatable"=>return self.metadata_value(m,this,args),
            (_,"getMetadata"|"hasMetadata"|"setMetadata"|"removeMetadata") if this!=Null=>return self.metadata_api(m,this,args),
            (serialization::REGISTRY | serialization::SERIALIZABLE,_) |
            (location::LOCATION | location::VECTOR | inventory::STACK | inventory::CRAFT_STACK, "serialize" | "deserialize")=>return self.serialization_api(m,this,args),
            (class, _) if class.starts_with("org/bukkit/configuration/") =>
                return self.configuration(m, this, args),
            (JAVA_PLUGIN | PROXY_PLUGIN, "<init>") => {
                self.vm.plugins[id].instance = this;
                Null
            }
            (JAVA_PLUGIN | PROXY_PLUGIN, "onLoad" | "onEnable" | "onDisable") => Null,
            (JAVA_PLUGIN | PLUGIN, "getDefaultWorldGenerator" | "getDefaultBiomeProvider") if plugin => Null,
            (JAVA_PLUGIN, "getProvidingPlugin" | "getPlugin") => {
                let name = self.text(first()?)?.to_owned();
                let ty = self.vm.classes.required(self.owner, &name)?;
                self.vm.plugins[ty.owner].instance
            }
            (worlds::LEVEL,"sendParticles")=>return self.send_level_particles(this,m,args),
            ("org/bukkit/Particle","builder")=>return self.particle_builder(this).map(Some),
            (ty,_) if effects::particles::native(ty)||m.name=="spawnParticle"=>return self.particles_api(m,this,args),
            (effects::STOP | effects::SOUND_GROUP | effects::EMITTER | effects::EFFECT | effects::ADVENTURE_SOUND | effects::SOUND_BUILDER, _) | (_, "playEffect" | "playSound") => return self.effects(m, this, args),
            (entities::ENTITY_TYPE,"getEntityClass"|"getName"|"fromName"|"isAlive"|"isSpawnable")=>return self.entity_type_api(m,this,args).map(Some),
            (class,"create") if registry::tags::native(class)&&args.len()==1=>return self.registry_keys_create(class,first()?),
            _ if registry::tags::handles(m.class,&ty)=>return self.tag_set_api(m,this,args),
            (class,_) if matches!(class,registry::REGISTRY|registry::KEY|registry::TAG|registry::TYPED|registry::ACCESS) || (registry::entry_type(class) && class!="org/bukkit/Material" && matches!(m.name,"name"|"getKey"|"getDataType"|"key"|"values"|"valueOf"|"ordinal"|"compareTo"|"translationKey"|"getTranslationKey")) => return self.registry_api(m, this, args),
            (_, "selectEntities") if server=>{
                let sender=self.as_sender(first()?).ok_or_else(Fault::null)?;
                self.select_entities(sender,arg(args,1)?,false,false,false)?
            }
            (_, "getRegistry") if server => return self.registry_api(m, this, args),
            (registry::game::BIOME|registry::game::EFFECTS|registry::game::CLIMATE,_)=>return self.biome_api(m,this),
            (registry::game::ENTITY_TYPE,"getCategory")=>self.entity_category(this)?,
            (registry::game::BLOCK_ENTITY_TYPE,"isValid")=>self.block_entity_type_valid(this,first()?)?,
            (registry::game::CRAFT_SPAWN_CATEGORY,"toBukkit"|"toNMS")=>self.convert_spawn_category(arg(args,0)?,m.name=="toBukkit")?,
            (registry::game::CRAFT_REGISTRY,"getMinecraftRegistry")|(MINECRAFT_SERVER|inventory::NMS_PLAYER,"registryAccess")|(registry::game::VANILLA,"createLookup")=>self.named(registry::game::FROZEN,"server")?,
            (registry::game::FROZEN|registry::game::ACCESS|registry::game::PROVIDER,_)=>return self.registry_lookup(m,args),
            (registry::game::RESOURCE_KEY,_)=>return self.resource_key_api(m,this,args),
            (registry::game::HOLDER|registry::game::REFERENCE,_)=>return self.holder_api(m,this,args),
            (registry::game::TAG_KEY|registry::game::NAMED_SET,_)=>return self.holder_tag_api(m,this,args),
            (registry::game::REGISTRY|registry::game::DEFAULTED|registry::game::MAPPED|registry::game::DEFAULTED_MAPPED|registry::game::WRITABLE|registry::game::GETTER|registry::game::LOOKUP|registry::game::HOLDER_LOOKUP,_)=>return self.game_registry_api(m,this,args),
            (keys::KEY | keys::CRAFT_KEY | keys::ADVENTURE_KEY | keys::BUILD_INFO | keys::IDENTIFIER | keys::RESOURCE_LOCATION, _) => return self.keys(m, this, args),
            (services::MANAGER | services::REGISTRATION, _) => return self.services(m, this, args),
            (METADATA | PAPER_META, _) => return self.plugin_metadata(m, this),
            (_, "getDescription" | "getPluginMeta") if plugin => {
                let class = reference_type(m.result()).ok_or_else(|| Fault::missing(&m))?;
                self.vm.heap.allocate(id, class, Data::Empty)?
            }
            (_, "namespace") if plugin => self.string(self.vm.plugins[id].info.name.to_ascii_lowercase())?,
            (_, "getName") if plugin => self.string(self.vm.plugins[id].info.name.clone())?,
            (_, "isEnabled") if plugin => self.vm.plugins[id].enabled.into(),
            (_, "getFile" | "getDataFolder" | "getDataPath") if plugin => {
                let path = if m.name == "getFile" {
                    &self.vm.classes.loaders[id].jar.path
                } else { &self.vm.plugins[id].data_dir };
                let ty=if m.name=="getDataPath"{"java/nio/file/Path"}else{"java/io/File"};
                self.allocate(ty, Data::Text(path.to_string_lossy().into_owned()))?
            }
            (_, "getResource") if plugin => self.resource(id, &self.text(first()?)?.to_owned())?,
            (_, "getTextResource") if plugin => match self.vm.classes.loaders[id].read(&self.text(first()?)?.to_owned())? {
                Some(bytes) => self.allocate("java/io/InputStreamReader", Data::Bytes(String::from_utf8_lossy(&bytes).into_owned().into_bytes()))?,
                None => Null,
            },
            (_, "getClassLoader") if plugin => self.loader_object(id)?,
            (_, "getLogger") if plugin && self.field(this, "org/bukkit/plugin/java/JavaPlugin.logger") != Null =>
                self.field(this, "org/bukkit/plugin/java/JavaPlugin.logger"),
            (_, "getLogger" | "getSLF4JLogger" | "getComponentLogger") if plugin || server => {
                let class = reference_type(m.result()).ok_or_else(|| Fault::missing(&m))?;
                let name = if plugin { self.vm.plugins[id].info.name.clone() } else { "Calcite".into() };
                self.named(class, &name)?
            }
            (MINECRAFT_SERVER|CRAFT_SERVER,"getServer") if matches!(m.result(),"Lnet/minecraft/server/MinecraftServer;"|"Lnet/minecraft/server/dedicated/DedicatedServer;")=>
                self.named(MINECRAFT_SERVER, "Calcite")?,
            (_,"getTPS") if server=>self.tps()?,
            (_,"getAverageTickTime") if server=>Value::Double(self.server()?.average_tick_ms()),
            (_,"getTickTimes") if server=>self.tick_times()?,
            (_, "getServer") if server || plugin || this != Null && self.as_sender(this).is_some() =>
                self.named(CRAFT_SERVER, "Calcite")?,
            (_,"reloadData") if server=>{self.reload_data()?;Null},
            (_,"isStopping") if server=>(self.vm.stopping||self.server()?.is_stopping()).into(),
            (_,"isPaused") if server=>self.server()?.is_paused().into(),
            (_,"getVersionMessage") if server=>{
                let version=self.vm.environment.version;
                let (full,api)=(server_version(version,"getVersion"),server_version(version,"getBukkitVersion"));
                self.string(format!("This server is running Calcite version {full} (Implementing API version {api})"))?
            }
            (_,"shutdown") if server=>{self.server_mut()?.shutdown();Value::Null}
            (_,"savePlayers") if server=>{self.server()?.save_players();Value::Null}
            ("net/minecraft/SharedConstants","getCurrentVersion")=>self.named("net/minecraft/WorldVersion",self.vm.environment.version)?,
            ("net/minecraft/SharedConstants","getProtocolVersion")|("net/minecraft/WorldVersion","protocolVersion"|"getProtocolVersion")|("org/bukkit/UnsafeValues","getProtocolVersion")=>Int(self.vm.environment.protocol),
            ("net/minecraft/WorldVersion","id"|"name")=>self.string(self.vm.environment.version)?,
            ("net/minecraft/WorldVersion","packVersion")=>{
                let version = match self.text(first()?)? {
                    "SERVER_DATA" => calcite_data::DATA_PACK_VERSION,
                    "CLIENT_RESOURCES" => calcite_data::RESOURCE_PACK_VERSION,
                    _ => return Err(Fault::invalid("unknown pack type")),
                };
                self.named("net/minecraft/server/packs/metadata/pack/PackFormat",version)?
            }
            ("net/minecraft/server/packs/metadata/pack/PackFormat","major"|"minor")=>{
                let (major,minor)=self.text(this)?.split_once('.').ok_or_else(||Fault::invalid("invalid pack version"))?;
                let part=if m.name=="major"{major}else{minor};
                Int(if part=="*"{i32::MAX}else{part.parse().map_err(|_|Fault::invalid("invalid pack format"))?})
            }
            ("net/minecraft/WorldVersion","dataVersion")=>self.named("net/minecraft/world/level/storage/DataVersion","server")?,
            ("net/minecraft/world/level/storage/DataVersion","version"|"getVersion")=>Int(self.vm.environment.data_version),
            ("net/minecraft/world/level/storage/DataVersion","series"|"getSeries")=>self.string("main")?,
            (MINECRAFT_SERVER,"getConnection")=>self.server_listener()?,
            (MINECRAFT_SERVER,"isDedicatedServer")=>true.into(),
            (MINECRAFT_SERVER|DEDICATED_SERVER,"getServerVersion")=>self.string(self.vm.environment.version.to_owned())?,
            (MINECRAFT_SERVER|DEDICATED_SERVER,"getServerModName")=>self.string("Paper")?,
            (MINECRAFT_SERVER,"isRunning")=>(!self.vm.stopping).into(),
            (MINECRAFT_SERVER|DEDICATED_SERVER,"getTickCount")=>self.current_tick(),
            (MINECRAFT_SERVER|DEDICATED_SERVER,"getAverageTickTimeNanos")=>Value::Long((self.server()?.average_tick_ms()*1e6) as i64),
            (_, "getName") if server => self.string("Calcite")?,
            (_, "getUnsafe") if server=>self.named("org/bukkit/UnsafeValues","server")?,
            ("org/bukkit/UnsafeValues","nextEntityId")=>{
                if let Some(&world)=args.first(){self.level_index(world)?;}
                Int(self.server_mut()?.next_entity_id())
            }
            ("org/bukkit/UnsafeValues","getDataVersion")=>Int(self.vm.environment.data_version),
            ("org/bukkit/UnsafeValues","serializeItem")=>self.serialize_item(first()?)?,
            ("org/bukkit/UnsafeValues","deserializeItem")=>self.deserialize_item(first()?)?,
            (_, "getVersion" | "getBukkitVersion" | "getMinecraftVersion") if server =>
                self.string(server_version(self.vm.environment.version, m.name))?,
            (_, "getUpdateFolder") if server=>self.string("update")?,
            (_, "getUpdateFolderFile" | "getPluginsFolder") if server=>{
                let path=self.vm.plugins[self.owner].data_dir.parent().ok_or_else(Fault::null)?;
                let path=if m.name=="getUpdateFolderFile"{path.join("update")}else{path.to_owned()};
                self.allocate("java/io/File",Data::Text(path.to_string_lossy().into_owned()))?
            }
            (_, "getPluginManager") if server => self.named(SIMPLE_MANAGER, "plugins")?,
            (_, "getStructureManager" | "getServicesManager" | "getScheduler" | "getGlobalRegionScheduler" | "getRegionScheduler"
                | "getAsyncScheduler" | "getMessenger") if server => {
                let class = if m.name=="getGlobalRegionScheduler"{scheduler::GLOBAL_REGION}
                    else if m.name=="getMessenger"{messaging::STANDARD}
                    else{reference_type(m.result()).ok_or_else(|| Fault::missing(&m))?};
                self.named(class, m.name)?
            }
            (_, "getCurrentTick") if server => self.current_tick(),
            (_, "getDefaultGameMode") if server => {
                let mode=self.server()?.default_game_mode().to_ascii_uppercase();
                self.enum_value("org/bukkit/GameMode",&mode)?
            }
            (_, "getSpawnRadius") if server=>Int(self.server()?.spawn_radius()),
            (_, "setSpawnRadius") if server=>{self.server_mut()?.set_spawn_radius(arg(args,0)?.int()?);Null}
            (_, "getMaxPlayers") if server => Int(self.server()?.max_players()),
            (_,"getServerConfig") if server=>self.named(CONFIGURATION,"server")?,
            (CONFIGURATION,"isProxyEnabled")=>false.into(),
            (CONFIGURATION,"isProxyOnlineMode")=>self.server()?.online_mode().into(),
            (_, "getOnlineMode") if server => self.server()?.online_mode().into(),
            (_, "isPrimaryThread") if server => (!self.background && self.active_worker().is_none()).into(),
            (_, "createCommandSender") if server=>{
                let sender=self.allocate(CONSOLE,Data::Text("CONSOLE".into()))?;
                self.put(sender,"consumer",first()?)?;
                sender
            }
            ("org/bukkit/generator/ChunkGenerator"|"org/bukkit/generator/BlockPopulator"|"org/bukkit/generator/BiomeProvider","<init>")=>Null,
            (conversations::CONVERSABLE|PLAYER_API|CONSOLE|REMOTE,"isConversing")=>(self.field(this,"conversation")!=Null).into(),
            (_, "getConsoleSender") if server => self.sender(Sender::Console)?,
            (_, "getOnlinePlayers") if server => {
                let online = self.server()?.online().into_iter()
                    .map(|uuid| self.sender(Sender::Player(uuid))).collect::<Result<Vec<_>>>()?;
                self.list(online)?
            }
            (_, "setWhitelist" | "reloadWhitelist") if server => {
                let command = if m.name == "reloadWhitelist" { "whitelist reload" } else if first()?.truth() { "whitelist on" } else { "whitelist off" };
                self.server_mut()?.dispatch(Sender::Console, command);
                Null
            }
            (_, "dispatchCommand") if server => {
                let sender = self.as_sender(first()?).ok_or_else(|| Fault::missing(&m))?;
                let command = self.text(arg(args, 1)?)?.to_owned();
                self.dispatch_as(sender,&command,Some(first()?))?.into()
            }
            (PLAYER,"addChannel"|"removeChannel")|(messaging::MESSENGER | messaging::STANDARD | messaging::REGISTRATION, _) | (_, "sendPluginMessage" | "getListeningPluginChannels") =>
                return self.messaging(m, this, args),
            (MANAGER, "isPluginEnabled" | "getPlugin") => {
                let input = first()?;
                let plugin = if input == Null { None } else if self.is_plugin(input) {
                    Some(&self.vm.plugins[self.module(input)])
                } else {
                    let key = self.text(input)?.to_ascii_lowercase();
                    self.vm.names.get(&key).map(|&i| &self.vm.plugins[i])
                };
                if m.name == "isPluginEnabled" {
                    plugin.is_some_and(|p| p.enabled).into()
                } else {
                    plugin.map_or(Null, |p| p.instance)
                }
            }
            (MANAGER, "getPlugins") => {
                let plugins = self.vm.plugins.iter().filter(|p|!p.info.platform.proxy()).map(|p| p.instance).filter(|&v| v != Null).collect();
                self.allocate("[Lorg/bukkit/plugin/Plugin;", Data::Values(plugins))?
            }
            (MANAGER,"loadPlugin")=>self.load_plugin(first()?)?,
            (_, "getPluginLoader") if plugin=>self.named("org/bukkit/plugin/PluginLoader","java")?,
            (MANAGER|"org/bukkit/plugin/PluginLoader","disablePlugin"|"enablePlugin")=>{
                let plugin=first()?;
                if !self.is_plugin(plugin){return Err(Fault::new("java/lang/IllegalArgumentException","not a plugin"));}
                self.change_enabled(self.module(plugin),m.name=="enablePlugin")?;
                Null
            }
            (_,"setEnabled") if plugin=>{self.change_enabled(id,first()?.truth())?;Null}
            (enums::CHAT_COLOR | enums::BUNGEE_COLOR, "translateAlternateColorCodes" | "stripColor") => {
                let translate = m.name.starts_with("translate");
                let prefix = if translate { char::from_u32(first()?.int()? as u32).ok_or_else(|| Fault::missing(&m))? }
                    else { '§' };
                let input=arg(args,usize::from(translate))?;
                if input==Null&&!translate{return Ok(Some(Null));}
                let source = self.text(input)?;
                self.string(colors(source, prefix, translate))?
            }
            (enums::CHAT_COLOR,"getLastColors")=>{
                let colors=last_colors(self.text(first()?)?);
                self.string(colors)?
            }
            (enums::BUNGEE_COLOR,_)=>return self.bungee_color_api(m,this,args),
            ("io/papermc/paper/text/PaperComponents","flattener") => self.named(adventure::FLATTENER,adventure::render::PAPER_FLATTENER)?,
            (class, _) if class.starts_with("net/kyori/adventure/") && self.as_sender(this).is_none() =>
                return self.adventure(m, this, args),
            (_, "getKey" | "key") if registry::entry_type(&ty) => return self.registry_api(m, this, args),
            (_, "name") if ty.starts_with("org/bukkit/") && self.object(this)?.string().is_some() =>
                self.string(self.text(this)?.to_owned())?,
            _ => {
                if plugin && let Some(value) = self.plugin_configuration(id, m.name, args)? {
                    return Ok(Some(value));
                }
                if let Some(value) = self.brigadier(m, this, args, plugin)? { return Ok(Some(value)); }
                if ty==PLAYER && let Some(value)=self.smp_player(m,this,args)? { return Ok(Some(value)); }
                if let Some(value) = self.player_list(m,this,args)? { return Ok(Some(value)); }
                if let Some(value) = self.profiles(m,this,args,server)? {return Ok(Some(value));}
                if (matches!(m.class,potions::TYPE|potions::EFFECT|potions::INSTANCE|potions::POTION|potions::BREWER)||server&&m.name=="getPotionBrewer"||matches!(ty.as_str(),PLAYER|inventory::NMS_PLAYER)||matches!(m.name,"hasPotionEffect"|"getPotionEffect"|"getActivePotionEffects")&&self.is_entity_class(&ty))&&let Some(value)=self.potions(m,this,args)?{return Ok(Some(value));}
                if let Some(value)=self.player_state(m,this,args)?{return Ok(Some(value));}
                if let Some(value) = self.entities(m, this, args, server)? { return Ok(Some(value)); }
                if let Some(value) = self.worlds(m, this, args, server)? { return Ok(Some(value)); }
                if let Some(value) = self.inventory_api(m, this, args)? { return Ok(Some(value)); }
                if let Some(value) = self.scheduler_api(m, this, args)? { return Ok(Some(value)); }
                if let Some(value) = self.event_api(m, this, args)? { return Ok(Some(value)); }
                if let Some(value) = self.lifecycle_api(m, this, args, plugin)? { return Ok(Some(value)); }
                return self.command_api(m, this, args, plugin, server);
            }
        };
        Ok(Some(result))
    }
}

fn server_version(version: &str, kind: &str) -> String {
    match kind {
        "getVersion" => format!("{version}-Calcite-{} (MC: {version})", env!("CARGO_PKG_VERSION")),
        "getBukkitVersion" => format!("{version}.build.{PAPER_BUILD}-alpha"),
        _ => version.to_owned(),
    }
}

fn last_colors(text:&str)->String{
    let chars:Vec<char>=text.chars().collect();
    let mut result=String::new();
    for index in (0..chars.len().saturating_sub(1)).rev(){
        if chars[index]!='§'{continue;}
        if index>11&&chars[index-12]=='§'&&matches!(chars[index-11],'x'|'X')
            &&(0..6).all(|n|chars[index-10+n*2]=='§'&&chars[index-9+n*2].is_ascii_hexdigit()){
            result.insert_str(0,&chars[index-12..index+2].iter().collect::<String>());
            break;
        }
        let code=chars[index+1];
        if !"0123456789abcdefklmnor".contains(code){continue;}
        result.insert(0,code);
        result.insert(0,'§');
        if !"klmno".contains(code){break;}
    }
    result
}

fn colors(text: &str, prefix: char, translate: bool) -> String {
    let mut result = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == prefix && let Some(&code) = chars.peek()
            && "0123456789abcdefklmnorx".contains(code.to_ascii_lowercase())
        {
            chars.next();
            if translate {
                result.push('§');
                result.push(code.to_ascii_lowercase());
            }
        } else {
            result.push(c);
        }
    }
    result
}
