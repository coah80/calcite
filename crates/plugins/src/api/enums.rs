use std::collections::HashMap;
use std::sync::{Mutex,OnceLock,PoisonError};

use ristretto_classfile::{ClassAccessFlags,FieldAccessFlags};

use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const CLICK_ACTION:&str="net/kyori/adventure/text/event/ClickEvent$Action";
pub(crate) const BUNGEE_COLOR:&str="net/md_5/bungee/api/ChatColor";
pub(crate) const CHAT_COLOR:&str="org/bukkit/ChatColor";
const CHAT_FORMATTING:&str="net/minecraft/ChatFormatting";

fn formatting_code(ordinal:i32)->char{
    usize::try_from(ordinal).ok().and_then(|index|"0123456789abcdefklmnor".chars().nth(index)).unwrap_or('r')
}

pub(super) const SLOT: &str = "org/bukkit/inventory/EquipmentSlot";

fn vanilla_variants(ty:&str)->Option<&'static [&'static str]>{
    static CACHE:OnceLock<Mutex<HashMap<String,Option<&'static [&'static str]>>>>=OnceLock::new();
    if !ty.starts_with("net/minecraft/"){return None;}
    let mut cache=CACHE.get_or_init(Default::default).lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(names)=cache.get(ty){return *names;}
    let names=calcite_data::vanilla_class(ty).and_then(|location|{
        let bytes=calcite_data::read_game_entry(location).ok()?;
        let class=crate::vm::Class::parse(usize::MAX,0,ty,&bytes).ok()?;
        if !class.file.access_flags.contains(ClassAccessFlags::ENUM){return None;}
        let names=class.file.fields.iter().filter(|field|field.access_flags.contains(FieldAccessFlags::ENUM))
            .map(|field|class.utf8(field.name_index).map(|name|&*Box::leak(name.into())))
            .collect::<Result<Vec<&'static str>>>().ok()?;
        Some(&*Box::leak(names.into_boxed_slice()))
    });
    cache.insert(ty.to_owned(),names);
    names
}

pub(super) fn variants(ty: &str) -> Option<&'static [&'static str]> {
    if ty==super::loot::LOOT_TABLES{return Some(super::loot::names());}
    listed_variants(ty).or_else(||vanilla_variants(ty))
}

fn listed_variants(ty: &str) -> Option<&'static [&'static str]> {
    const SPELLS:&[&str]=&["NONE","SUMMON_VEX","FANGS","WOLOLO","DISAPPEAR","BLINDNESS"];
    Some(match ty {
        "org/bukkit/Chunk$LoadLevel"=>&["INACCESSIBLE","BORDER","TICKING","ENTITY_TICKING","UNLOADED"],
        super::block_data::THICKNESS=>&["TIP_MERGE","TIP","FRUSTUM","MIDDLE","BASE"],
        super::block_data::HALF=>&["TOP","BOTTOM"],
        "java/lang/invoke/MethodHandles$Lookup$ClassOption"=>&["NESTMATE","STRONG"],
        "java/lang/management/MemoryType"=>&["HEAP","NON_HEAP"],
        "java/lang/Thread$State"=>&["NEW","RUNNABLE","BLOCKED","WAITING","TIMED_WAITING","TERMINATED"],
        super::moonrise::HEIGHTMAP_TYPES=>&["WORLD_SURFACE_WG","WORLD_SURFACE","OCEAN_FLOOR_WG","OCEAN_FLOOR","MOTION_BLOCKING","MOTION_BLOCKING_NO_LEAVES"],
        super::moonrise::PRIORITY=>&["IDLE","LOWEST","LOW","NORMAL","HIGH","HIGHER","HIGHEST","BLOCKING","COMPLETING"],
        super::moonrise::REGION_TYPE=>&["CHUNK_DATA","POI_DATA","ENTITY_DATA"],
        "io/papermc/paper/datacomponent/item/consumable/ItemUseAnimation"=>&["NONE","EAT","DRINK","BLOCK","BOW","TRIDENT","CROSSBOW","SPYGLASS","TOOT_HORN","BRUSH","BUNDLE","SPEAR"],
        "com/velocitypowered/proxy/network/TransportType"=>&["NIO","EPOLL","KQUEUE","IO_URING"],
        "com/velocitypowered/api/network/ListenerType"=>&["MINECRAFT","QUERY"],
        "net/md_5/bungee/api/ChatMessageType"=>&["CHAT","SYSTEM","ACTION_BAR"],
        "net/md_5/bungee/api/chat/ClickEvent$Action"|CLICK_ACTION=>&["OPEN_URL","OPEN_FILE","RUN_COMMAND","SUGGEST_COMMAND","CHANGE_PAGE","COPY_TO_CLIPBOARD","SHOW_DIALOG","CUSTOM"],
        "net/md_5/bungee/api/chat/HoverEvent$Action"|"net/kyori/adventure/text/event/HoverEvent$Action"=>&["SHOW_TEXT","SHOW_ITEM","SHOW_ENTITY","SHOW_ACHIEVEMENT"],
        "org/bukkit/inventory/meta/BookMeta$Generation"=>&["ORIGINAL","COPY_OF_ORIGINAL","COPY_OF_COPY","TATTERED"],
        "com/google/common/base/CaseFormat"=>&["LOWER_HYPHEN","LOWER_UNDERSCORE","LOWER_CAMEL","UPPER_CAMEL","UPPER_UNDERSCORE"],
        "com/google/gson/stream/JsonToken"=>&["BEGIN_ARRAY","END_ARRAY","BEGIN_OBJECT","END_OBJECT","NAME","STRING","NUMBER","BOOLEAN","NULL","END_DOCUMENT"],
        "com/google/gson/ToNumberPolicy"=>&["DOUBLE","LAZILY_PARSED_NUMBER","LONG_OR_DOUBLE","BIG_DECIMAL"],
        "com/google/gson/FieldNamingPolicy"=>&["IDENTITY","UPPER_CAMEL_CASE","UPPER_CAMEL_CASE_WITH_SPACES","UPPER_CASE_WITH_UNDERSCORES","LOWER_CASE_WITH_UNDERSCORES","LOWER_CASE_WITH_DASHES","LOWER_CASE_WITH_DOTS"],
        "com/google/gson/Strictness"=>&["LENIENT","LEGACY_STRICT","STRICT"],
        "com/google/common/cache/RemovalCause"=>&["EXPLICIT","REPLACED","COLLECTED","EXPIRED","SIZE"],
        "org/sqlite/SQLiteConfig$Encoding"=>&["UTF8","UTF16","UTF16_LITTLE_ENDIAN","UTF16_BIG_ENDIAN"],
        "org/sqlite/SQLiteConfig$SynchronousMode"=>&["OFF","NORMAL","FULL"],
        "org/sqlite/SQLiteConfig$JournalMode"=>&["DELETE","TRUNCATE","PERSIST","MEMORY","WAL","OFF"],
        super::proxy::scheduler::STATUS=>&["SCHEDULED","CANCELLED","FINISHED"],
        "io/papermc/paper/command/brigadier/CommandRegistrationFlag"=>&["FLATTEN_ALIASES"],
        super::lifecycle::CAUSE=>&["INITIAL","RELOAD"],
        super::attributes::OPERATION=>&["ADD_NUMBER","ADD_SCALAR","MULTIPLY_SCALAR_1"],
        super::attributes::NATIVE_OPERATION=>&["ADD_VALUE","ADD_MULTIPLIED_BASE","ADD_MULTIPLIED_TOTAL"],
        "org/bukkit/Axis"=>&["X","Y","Z"],
        "org/bukkit/entity/AbstractArrow$PickupStatus"=>&["DISALLOWED","ALLOWED","CREATIVE_ONLY"],
        super::spark::TPS=>super::spark::TPS_WINDOWS,
        super::spark::MSPT=>super::spark::MSPT_WINDOWS,
        super::spark::CPU=>super::spark::CPU_WINDOWS,
        super::inventory::vanilla::RARITY=>&["COMMON","UNCOMMON","RARE","EPIC"],
        super::inventory::vanilla::UNIT=>&["INSTANCE"],
        "org/bukkit/Effect$Type"=>&["SOUND","VISUAL"],
        super::effects::EFFECT=>&super::effects::EFFECT_NAMES,
        "org/bukkit/event/entity/EntityDamageEvent$DamageCause"=>&["KILL","WORLD_BORDER","CONTACT","ENTITY_ATTACK","ENTITY_SWEEP_ATTACK","PROJECTILE","SUFFOCATION","FALL","FIRE","FIRE_TICK","MELTING","LAVA","DROWNING","BLOCK_EXPLOSION","ENTITY_EXPLOSION","VOID","LIGHTNING","SUICIDE","STARVATION","POISON","MAGIC","WITHER","FALLING_BLOCK","THORNS","DRAGON_BREATH","FLY_INTO_WALL","HOT_FLOOR","CAMPFIRE","CRAMMING","DRYOUT","FREEZE","SONIC_BOOM","CUSTOM"],
        "org/bukkit/event/entity/CreatureSpawnEvent$SpawnReason"=>&["NATURAL","JOCKEY","CHUNK_GEN","SPAWNER","TRIAL_SPAWNER","EGG","SPAWNER_EGG","LIGHTNING","BUILD_SNOWMAN","BUILD_IRONGOLEM","BUILD_COPPERGOLEM","BUILD_WITHER","VILLAGE_DEFENSE","VILLAGE_INVASION","BREEDING","SLIME_SPLIT","REINFORCEMENTS","NETHER_PORTAL","DISPENSE_EGG","INFECTION","CURED","OCELOT_BABY","SILVERFISH_BLOCK","MOUNT","TRAP","ENDER_PEARL","SHOULDER_ENTITY","DROWNED","SHEARED","EXPLOSION","RAID","PATROL","BEEHIVE","PIGLIN_ZOMBIFIED","SPELL","FROZEN","METAMORPHOSIS","DUPLICATION","COMMAND","ENCHANTMENT","OMINOUS_ITEM_SPAWNER","BUCKET","POTION_EFFECT","REANIMATE","REHYDRATION","CUSTOM","DEFAULT"],
        "org/bukkit/event/player/PlayerKickEvent$Cause"=>&["PLUGIN","WHITELIST","BANNED","IP_BANNED","KICKED","FLYING_PLAYER","FLYING_VEHICLE","TIMEOUT","IDLING","INVALID_VEHICLE_MOVEMENT","INVALID_PLAYER_MOVEMENT","INVALID_ENTITY_ATTACKED","INVALID_PAYLOAD","INVALID_COOKIE","SPAM","ILLEGAL_ACTION","ILLEGAL_CHARACTERS","OUT_OF_ORDER_CHAT","UNSIGNED_CHAT","CHAT_VALIDATION_FAILED","EXPIRED_PROFILE_PUBLIC_KEY","INVALID_PUBLIC_KEY_SIGNATURE","TOO_MANY_PENDING_CHATS","SELF_INTERACTION","DUPLICATE_LOGIN","RESOURCE_PACK_REJECTION","RESTART_COMMAND","UNKNOWN","KICK_COMMAND"],
        "org/bukkit/event/player/PlayerRespawnEvent$RespawnFlag"=>&["BED_SPAWN","ANCHOR_SPAWN","END_PORTAL"],
        "io/papermc/paper/event/player/PlayerOpenSignEvent$Cause"=>&["PLACE","INTERACT","PLUGIN","UNKNOWN"],
        "org/bukkit/event/player/PlayerRespawnEvent$RespawnReason"=>&["DEATH","END_PORTAL","PLUGIN"],
        "org/bukkit/event/player/PlayerResourcePackStatusEvent$Status"=>&["SUCCESSFULLY_LOADED","DECLINED","FAILED_DOWNLOAD","ACCEPTED","DOWNLOADED","INVALID_URL","FAILED_RELOAD","DISCARDED"],
        "net/kyori/adventure/resource/ResourcePackStatus"=>&["ACCEPTED","DECLINED","INVALID_URL","FAILED_DOWNLOAD","DOWNLOADED","FAILED_RELOAD","DISCARDED","SUCCESSFULLY_LOADED"],
        "io/papermc/paper/event/entity/EntityKnockbackEvent$Cause"=>&["DAMAGE","ENTITY_ATTACK","EXPLOSION","SHIELD_BLOCK","SWEEP_ATTACK","PUSH","UNKNOWN"],
        "io/papermc/paper/event/player/PlayerFailMoveEvent$FailReason"=>&["MOVED_INTO_UNLOADED_CHUNK","MOVED_TOO_QUICKLY","MOVED_WRONGLY","CLIPPED_INTO_BLOCK"],
        "org/bukkit/event/entity/EntityRemoveEvent$Cause"=>&["DEATH","DESPAWN","DROP","ENTER_BLOCK","EXPLODE","HIT","MERGE","OUT_OF_WORLD","PICKUP","PLAYER_QUIT","PLUGIN","TRANSFORMATION","UNLOAD","DISCARD"],
        "org/bukkit/HeightMap"=>&["MOTION_BLOCKING","MOTION_BLOCKING_NO_LEAVES","OCEAN_FLOOR","OCEAN_FLOOR_WG","WORLD_SURFACE","WORLD_SURFACE_WG"],
        "org/bukkit/entity/FishHook$HookState"=>&["UNHOOKED","HOOKED_ENTITY","BOBBING"],
        "org/bukkit/entity/Armadillo$State"=>&["IDLE","ROLLING","SCARED","UNROLLING"],
        "org/bukkit/entity/EnderDragon$Phase"=>&["CIRCLING","STRAFING","FLY_TO_PORTAL","LAND_ON_PORTAL","LEAVE_PORTAL","BREATH_ATTACK","SEARCH_FOR_BREATH_ATTACK_TARGET","ROAR_BEFORE_ATTACK","CHARGE_PLAYER","DYING","HOVER"],
        "com/destroystokyo/paper/event/entity/EndermanEscapeEvent$Reason"=>&["RUNAWAY","INDIRECT","CRITICAL_HIT","STARE","DROWN"],
        "org/bukkit/block/structure/Mirror"=>&["NONE","LEFT_RIGHT","FRONT_BACK"],
        "io/papermc/paper/entity/LookAnchor"=>&["FEET","EYES"],
        CHAT_FORMATTING=>&["BLACK","DARK_BLUE","DARK_GREEN","DARK_AQUA","DARK_RED","DARK_PURPLE","GOLD","GRAY","DARK_GRAY","BLUE","GREEN","AQUA","RED","LIGHT_PURPLE","YELLOW","WHITE","OBFUSCATED","BOLD","STRIKETHROUGH","UNDERLINE","ITALIC","RESET"],
        "io/papermc/paper/threadedregions/scheduler/ScheduledTask$ExecutionState"=>&["IDLE","RUNNING","CANCELLED_RUNNING","CANCELLED","FINISHED"],
        "io/papermc/paper/threadedregions/scheduler/ScheduledTask$CancelledState"=>&["CANCELLED_BY_CALLER","CANCELLED_ALREADY","RUNNING","ALREADY_EXECUTED","NEXT_RUNS_CANCELLED","NEXT_RUNS_CANCELLED_ALREADY"],
        "org/bukkit/Rotation"=>&["NONE","CLOCKWISE_45","CLOCKWISE","CLOCKWISE_135","FLIPPED","FLIPPED_45","COUNTER_CLOCKWISE","COUNTER_CLOCKWISE_45"],
        "org/bukkit/event/hanging/HangingBreakEvent$RemoveCause"=>&["ENTITY","EXPLOSION","OBSTRUCTION","PHYSICS","DEFAULT"],
        "org/bukkit/block/structure/StructureRotation"=>&["NONE","CLOCKWISE_90","CLOCKWISE_180","COUNTERCLOCKWISE_90"],
        "io/papermc/paper/world/MoonPhase"=>&["FULL_MOON","WANING_GIBBOUS","LAST_QUARTER","WANING_CRESCENT","NEW_MOON","WAXING_CRESCENT","FIRST_QUARTER","WAXING_GIBBOUS"],
        "org/bukkit/event/player/PlayerQuitEvent$QuitReason"=>&["DISCONNECTED","KICKED","TIMED_OUT","ERRONEOUS_STATE"],
        "org/bukkit/event/entity/EntityTransformEvent$TransformReason"=>&["CURED","FROZEN","INFECTION","DROWNED","SHEARED","LIGHTNING","SPLIT","PIGLIN_ZOMBIFIED","METAMORPHOSIS","UNKNOWN"],
        "org/bukkit/event/entity/EntityUnleashEvent$UnleashReason"=>&["HOLDER_GONE","PLAYER_UNLEASH","DISTANCE","LEASHED_GONE","UNKNOWN"],
        "org/bukkit/event/player/PlayerExpCooldownChangeEvent$ChangeReason"=>&["PICKUP_ORB","PLUGIN"],
        "org/bukkit/event/block/BlockIgniteEvent$IgniteCause"=>&["LAVA","FLINT_AND_STEEL","SPREAD","LIGHTNING","FIREBALL","ENDER_CRYSTAL","EXPLOSION","ARROW"],
        "org/bukkit/ExplosionResult" => &["KEEP", "DESTROY", "DESTROY_WITH_DECAY", "TRIGGER_BLOCK"],
        "org/bukkit/event/entity/EntityTargetEvent$TargetReason" => &["TARGET_DIED","CLOSEST_PLAYER","TARGET_ATTACKED_ENTITY","PIG_ZOMBIE_TARGET","FORGOT_TARGET","TARGET_ATTACKED_OWNER","OWNER_ATTACKED_TARGET","RANDOM_TARGET","DEFEND_VILLAGE","TARGET_ATTACKED_NEARBY_ENTITY","REINFORCEMENT_TARGET","COLLISION","CUSTOM","CLOSEST_ENTITY","FOLLOW_LEADER","TEMPT","TARGET_OTHER_LEVEL","TARGET_INVALID","UNKNOWN"],
        "org/bukkit/event/entity/VillagerCareerChangeEvent$ChangeReason"=>&["LOSING_JOB","EMPLOYED"],
        super::profiles::MODEL=>&["CLASSIC","SLIM"],
        super::scoreboards::SLOT=>super::scoreboards::SLOTS,
        super::scoreboards::RENDER=>&["INTEGER","HEARTS"],
        super::scoreboards::OPTION=>&["NAME_TAG_VISIBILITY","DEATH_MESSAGE_VISIBILITY","COLLISION_RULE"],
        super::scoreboards::STATUS=>&["ALWAYS","NEVER","FOR_OTHER_TEAMS","FOR_OWN_TEAM"],
        super::scoreboards::VISIBILITY=>&["ALWAYS","NEVER","HIDE_FOR_OTHER_TEAMS","HIDE_FOR_OWN_TEAM"],
        super::effects::SOURCE=>&super::effects::SOURCES,
        "org/bukkit/Instrument"=>&["PIANO","BASS_DRUM","SNARE_DRUM","STICKS","BASS_GUITAR","FLUTE","BELL","GUITAR","CHIME","XYLOPHONE","IRON_XYLOPHONE","COW_BELL","DIDGERIDOO","BIT","BANJO","PLING","TRUMPET","TRUMPET_EXPOSED","TRUMPET_OXIDIZED","TRUMPET_WEATHERED","ZOMBIE","SKELETON","CREEPER","DRAGON","WITHER_SKELETON","PIGLIN","CUSTOM_HEAD"],
        "org/bukkit/inventory/recipe/CraftingBookCategory"=>&["BUILDING","REDSTONE","EQUIPMENT","MISC"],
        "org/bukkit/inventory/recipe/CookingBookCategory"=>&["FOOD","BLOCKS","MISC"],
        "org/bukkit/PortalType"=>&["NETHER","ENDER","END_GATEWAY","CUSTOM"],
        "org/bukkit/entity/SpawnCategory"=>&["MONSTER","ANIMAL","WATER_ANIMAL","WATER_AMBIENT","WATER_UNDERGROUND_CREATURE","AMBIENT","AXOLOTL","MISC"],
        "org/bukkit/boss/BarColor"=>&["PINK","BLUE","RED","GREEN","YELLOW","PURPLE","WHITE"],
        "org/bukkit/boss/BarStyle"=>&["SOLID","SEGMENTED_6","SEGMENTED_10","SEGMENTED_12","SEGMENTED_20"],
        "org/bukkit/boss/BarFlag"=>&["DARKEN_SKY","PLAY_BOSS_MUSIC","CREATE_FOG"],
        "io/papermc/paper/entity/TeleportFlag$EntityState"=>&["RETAIN_PASSENGERS","RETAIN_VEHICLE","RETAIN_OPEN_INVENTORY"],
        "io/papermc/paper/entity/TeleportFlag$Relative"=>&["VELOCITY_X","VELOCITY_Y","VELOCITY_Z","VELOCITY_ROTATION","POSITION_X","POSITION_Y","POSITION_Z","X","Y","Z","YAW","PITCH"],
        "org/bukkit/WorldType"=>&["NORMAL","FLAT","LARGE_BIOMES","AMPLIFIED"],
        "org/bukkit/EntityEffect"=>&["ARROW_PARTICLES","RABBIT_JUMP","RESET_SPAWNER_MINECART_DELAY","HIT","HURT","DEATH","EGG_BREAK","SNOWBALL_BREAK","PROJECTILE_CRACK","ENTITY_DEATH","FANG_ATTACK","HOGLIN_ATTACK","IRON_GOLEN_ATTACK","RAVAGER_ATTACK","WARDEN_ATTACK","ZOGLIN_ATTACK","ENTITY_ATTACK","WOLF_SMOKE","WOLF_HEARTS","TAMING_FAILED","TAMING_SUCCEEDED","WOLF_SHAKE","SHEEP_EAT","SHEEP_EAT_GRASS","TNT_MINECART_IGNITE","IRON_GOLEM_ROSE","VILLAGER_HEART","VILLAGER_ANGRY","VILLAGER_HAPPY","WITCH_MAGIC","ZOMBIE_TRANSFORM","FIREWORK_EXPLODE","LOVE_HEARTS","SQUID_ROTATE","ENTITY_POOF","GUARDIAN_TARGET","SHIELD_BLOCK","SHIELD_BREAK","ARMOR_STAND_HIT","THORNS_HURT","IRON_GOLEM_SHEATH","TOTEM_RESURRECT","PROTECTED_FROM_DEATH","HURT_DROWN","HURT_EXPLOSION","DOLPHIN_FED","RAVAGER_STUNNED","CAT_TAME_FAIL","CAT_TAME_SUCCESS","TRUSTING_FAILED","TRUSTING_SUCCEEDED","VILLAGER_SPLASH","PLAYER_BAD_OMEN_RAID","HURT_BERRY_BUSH","FOX_CHEW","TELEPORT_ENDER","BREAK_EQUIPMENT_MAIN_HAND","BREAK_EQUIPMENT_OFF_HAND","BREAK_EQUIPMENT_HELMET","BREAK_EQUIPMENT_CHESTPLATE","BREAK_EQUIPMENT_LEGGINGS","BREAK_EQUIPMENT_BOOTS","HONEY_BLOCK_SLIDE_PARTICLES","HONEY_BLOCK_FALL_PARTICLES","SWAP_HAND_ITEMS","WOLF_SHAKE_STOP","GOAT_LOWER_HEAD","GOAT_RAISE_HEAD","SPAWN_DEATH_SMOKE","WARDEN_TENDRIL_SHAKE","WARDEN_SONIC_ATTACK","SNIFFER_DIG","ARMADILLO_PEEK","BODY_BREAK","BREAK_EQUIPMENT_BODY","SHAKE","DROWN_PARTICLES","BREAK_EQUIPMENT_SADDLE","RAVAGER_ROARED"],
        "org/bukkit/event/entity/EntityPotionEffectEvent$Action"=>&["ADDED","CHANGED","CLEARED","REMOVED"],
        "org/bukkit/event/entity/EntityPotionEffectEvent$Cause"=>&["AREA_EFFECT_CLOUD","ARROW","ATTACK","AXOLOTL","BEACON","COMMAND","CONDUIT","CONVERSION","DEATH","DOLPHIN","EXPIRATION","FOOD","ILLUSION","MILK","NAUTILUS","PATROL_CAPTAIN","PLUGIN","POTION_DRINK","POTION_SPLASH","SPIDER_SPAWN","TOTEM","TURTLE_HELMET","UNKNOWN","VILLAGER_TRADE","WARDEN","WITHER_ROSE"],
        "org/bukkit/inventory/ItemRarity"=>&["COMMON","UNCOMMON","RARE","EPIC"],
        "org/bukkit/potion/PotionEffectTypeCategory"|"org/bukkit/potion/PotionEffectType$Category"=>&["BENEFICIAL","HARMFUL","NEUTRAL"],
        "org/bukkit/event/player/PlayerFishEvent$State"=>&["FISHING","CAUGHT_FISH","CAUGHT_ENTITY","IN_GROUND","FAILED_ATTEMPT","REEL_IN","BITE","LURED"],
        "org/bukkit/entity/Pose"=>&["STANDING","FALL_FLYING","SLEEPING","SWIMMING","SPIN_ATTACK","SNEAKING","LONG_JUMPING","DYING","CROAKING","USING_TONGUE","SITTING","ROARING","SNIFFING","EMERGING","DIGGING","SLIDING","SHOOTING","INHALING"],
        "org/bukkit/event/entity/EntityDamageEvent$DamageModifier"=>&["BASE","INVULNERABILITY_REDUCTION","FREEZING","HARD_HAT","BLOCKING","ARMOR","RESISTANCE","MAGIC","ABSORPTION"],
        "org/bukkit/damage/DamageScaling"=>&["NEVER","WHEN_CAUSED_BY_LIVING_NON_PLAYER","ALWAYS"],
        "org/bukkit/damage/DeathMessageType"=>&["DEFAULT","FALL_VARIANTS","INTENTIONAL_GAME_DESIGN"],
        "org/bukkit/FluidCollisionMode"=>&["NEVER","SOURCE_ONLY","ALWAYS"],
        "com/destroystokyo/paper/block/TargetBlockInfo$FluidMode"=>&["NEVER","SOURCE_ONLY","ALWAYS"],
        "org/bukkit/block/sign/Side"=>&["FRONT","BACK"],
        "org/bukkit/Particle$RandomizationType"=>&["DEFAULT","ALTERNATIVE","ALTERNATIVE_WITH_SPEED"],
        "net/kyori/adventure/bossbar/BossBar$Color"=>&["PINK","BLUE","RED","GREEN","YELLOW","PURPLE","WHITE"],
        "net/kyori/adventure/bossbar/BossBar$Overlay"=>&["PROGRESS","NOTCHED_6","NOTCHED_10","NOTCHED_12","NOTCHED_20"],
        "net/kyori/adventure/bossbar/BossBar$Flag"=>&["DARKEN_SCREEN","PLAY_BOSS_MUSIC","CREATE_WORLD_FOG"],
        "org/bukkit/event/block/CauldronLevelChangeEvent$ChangeReason"=>&["BUCKET_FILL","BUCKET_EMPTY","BOTTLE_FILL","BOTTLE_EMPTY","BANNER_WASH","ARMOR_WASH","SHULKER_WASH","EXTINGUISH","EVAPORATE","NATURAL_FILL","UNKNOWN"],
        "net/minecraft/network/protocol/PacketFlow"=>&["SERVERBOUND","CLIENTBOUND"],
        "net/minecraft/network/ConnectionProtocol"=>&["HANDSHAKING","PLAY","STATUS","LOGIN","CONFIGURATION"],
        "net/minecraft/world/scores/Team$Visibility"=>&["ALWAYS","NEVER","HIDE_FOR_OTHER_TEAMS","HIDE_FOR_OWN_TEAM"],
        "net/minecraft/world/scores/Team$CollisionRule"=>&["ALWAYS","NEVER","PUSH_OTHER_TEAMS","PUSH_OWN_TEAM"],
        "net/minecraft/world/InteractionHand"=>&["MAIN_HAND","OFF_HAND"],
        "net/minecraft/world/entity/player/ChatVisiblity"=>&["FULL","SYSTEM","HIDDEN"],
        "net/minecraft/server/level/ParticleStatus"=>&["ALL","DECREASED","MINIMAL"],
        "net/minecraft/world/entity/HumanoidArm"=>&["LEFT","RIGHT"],
        "net/minecraft/world/entity/Pose"=>&["STANDING","FALL_FLYING","SLEEPING","SWIMMING","SPIN_ATTACK","CROUCHING","LONG_JUMPING","DYING","CROAKING","USING_TONGUE","SITTING","ROARING","SNIFFING","EMERGING","DIGGING","SLIDING","SHOOTING","INHALING"],
        "net/minecraft/world/entity/EquipmentSlot"=>&["MAINHAND","OFFHAND","FEET","LEGS","CHEST","HEAD","BODY","SADDLE"],
        "net/minecraft/network/protocol/game/ClientboundPlayerInfoUpdatePacket$Action"=>&["ADD_PLAYER","INITIALIZE_CHAT","UPDATE_GAME_MODE","UPDATE_LISTED","UPDATE_LATENCY","UPDATE_DISPLAY_NAME","UPDATE_LIST_ORDER","UPDATE_HAT"],
        "net/minecraft/world/level/block/state/properties/BedPart"=>&["HEAD","FOOT"],
        "net/minecraft/core/Direction"=>&["DOWN","UP","NORTH","SOUTH","WEST","EAST"],
        "net/minecraft/world/entity/Relative"=>&["X","Y","Z","Y_ROT","X_ROT","DELTA_X","DELTA_Y","DELTA_Z","ROTATE_DELTA"],
        "net/kyori/adventure/text/PatternReplacementResult"=>&["REPLACE","CONTINUE","STOP"],
        "net/kyori/adventure/text/ComponentIteratorFlag"=>&["INCLUDE_HOVER_SHOW_ENTITY_NAME","INCLUDE_HOVER_SHOW_TEXT_COMPONENT","INCLUDE_TRANSLATABLE_COMPONENT_ARGUMENTS"],
        "net/kyori/adventure/util/TriState" | "net/kyori/adventure/text/format/TextDecoration$State" => &["NOT_SET", "FALSE", "TRUE"],
        "net/kyori/adventure/text/format/Style$Merge$Strategy"=>&["ALWAYS","NEVER","IF_ABSENT_ON_TARGET"],
        super::adventure::MERGE=>&super::adventure::MERGES,
        super::maps::SCALE=>&super::maps::SCALES,
        super::links::TYPE=>&super::links::TYPES,
        super::datapacks::COMPATIBILITY=>&super::datapacks::COMPATIBILITIES,
        super::effects::ADVENTURE_SOURCE=>&["MASTER","MUSIC","RECORD","WEATHER","BLOCK","HOSTILE","NEUTRAL","PLAYER","AMBIENT","VOICE","UI"],
        "org/bukkit/BanList$Type"=>&["NAME","IP","PROFILE"],
        "org/bukkit/block/data/type/Chest$Type"=>&["SINGLE","LEFT","RIGHT"],
        "net/kyori/adventure/text/format/TextDecoration" => &["OBFUSCATED", "BOLD", "STRIKETHROUGH", "UNDERLINED", "ITALIC"],
        "org/apiguardian/api/API$Status"=>&["INTERNAL","DEPRECATED","EXPERIMENTAL","MAINTAINED","STABLE"],
        "net/minecraft/world/entity/animal/sniffer/Sniffer$State"|"org/bukkit/entity/Sniffer$State"=>&["IDLING","FEELING_HAPPY","SCENTING","SNIFFING","SEARCHING","DIGGING","RISING"],
        "net/minecraft/world/entity/animal/fish/TropicalFish$Pattern"|"org/bukkit/entity/TropicalFish$Pattern"=>&["KOB","SUNSTREAK","SNOOPER","DASHER","BRINELY","SPOTTY","FLOPPER","STRIPEY","GLITTER","BLOCKFISH","BETTY","CLAYFISH"],
        "net/minecraft/world/entity/animal/cow/MushroomCow$Variant"|"org/bukkit/entity/MushroomCow$Variant"=>&["RED","BROWN"],
        "net/minecraft/world/entity/animal/axolotl/Axolotl$Variant"|"org/bukkit/entity/Axolotl$Variant"=>&["LUCY","WILD","GOLD","CYAN","BLUE"],
        "net/minecraft/world/entity/animal/rabbit/Rabbit$Variant"=>&["BROWN","WHITE","BLACK","WHITE_SPLOTCHED","GOLD","SALT","EVIL"],
        "org/bukkit/entity/Rabbit$Type"=>&["BROWN","WHITE","BLACK","BLACK_AND_WHITE","GOLD","SALT_AND_PEPPER","THE_KILLER_BUNNY"],
        "net/minecraft/world/entity/animal/parrot/Parrot$Variant"=>&["RED_BLUE","BLUE","GREEN","YELLOW_BLUE","GRAY"],
        "org/bukkit/entity/Parrot$Variant"=>&["RED","BLUE","GREEN","CYAN","GRAY"],
        "org/bukkit/entity/Display$Billboard"|"net/minecraft/world/entity/Display$BillboardConstraints"=>&["FIXED","VERTICAL","HORIZONTAL","CENTER"],
        "org/bukkit/entity/TextDisplay$TextAlignment"|"net/minecraft/world/entity/Display$TextDisplay$Align"=>&["CENTER","LEFT","RIGHT"],
        "org/bukkit/entity/ArmorStand$LockType"=>&["ADDING_OR_CHANGING","REMOVING_OR_CHANGING","ADDING"],
        "org/bukkit/entity/ItemDisplay$ItemDisplayTransform"|"net/minecraft/world/item/ItemDisplayContext"=>&["NONE","THIRDPERSON_LEFTHAND","THIRDPERSON_RIGHTHAND","FIRSTPERSON_LEFTHAND","FIRSTPERSON_RIGHTHAND","HEAD","GUI","GROUND","FIXED","ON_SHELF"],
        "net/minecraft/world/entity/animal/fox/Fox$Variant"|"net/minecraft/world/entity/animal/fox/Fox$Type"|"org/bukkit/entity/Fox$Type"=>&["RED","SNOW"],
        "net/minecraft/world/entity/animal/panda/Panda$Gene"|"org/bukkit/entity/Panda$Gene"=>&["NORMAL","LAZY","WORRIED","PLAYFUL","BROWN","WEAK","AGGRESSIVE"],
        "net/minecraft/world/entity/animal/equine/Variant"|"org/bukkit/entity/Horse$Color"=>&["WHITE","CREAMY","CHESTNUT","BROWN","BLACK","GRAY","DARK_BROWN"],
        "net/minecraft/world/entity/animal/equine/Markings"=>&["NONE","WHITE","WHITE_FIELD","WHITE_DOTS","BLACK_DOTS"],
        "org/bukkit/entity/Horse$Style"=>&["NONE","WHITE","WHITEFIELD","WHITE_DOTS","BLACK_DOTS"],
        "net/minecraft/world/entity/animal/equine/Llama$Variant"|"org/bukkit/entity/Llama$Color"=>&["CREAMY","WHITE","BROWN","GRAY"],
        "net/minecraft/world/entity/monster/illager/SpellcasterIllager$IllagerSpell"|"org/bukkit/entity/Spellcaster$Spell"=>SPELLS,
        "org/bukkit/event/inventory/InventoryType"=>&["CHEST","DISPENSER","DROPPER","FURNACE","WORKBENCH","CRAFTING","ENCHANTING","BREWING","PLAYER","CREATIVE","MERCHANT","ENDER_CHEST","ANVIL","SMITHING","BEACON","HOPPER","SHULKER_BOX","BARREL","BLAST_FURNACE","LECTERN","SMOKER","LOOM","CARTOGRAPHY","GRINDSTONE","STONECUTTER","COMPOSTER","CHISELED_BOOKSHELF","SHELF","JUKEBOX","DECORATED_POT","CRAFTER","SMITHING_NEW"],
        "org/bukkit/event/inventory/ClickType"=>&["LEFT","SHIFT_LEFT","RIGHT","SHIFT_RIGHT","WINDOW_BORDER_LEFT","WINDOW_BORDER_RIGHT","MIDDLE","NUMBER_KEY","DOUBLE_CLICK","DROP","CONTROL_DROP","CREATIVE","SWAP_OFFHAND","UNKNOWN"],
        "org/bukkit/event/inventory/InventoryAction"=>&["NOTHING","PICKUP_ALL","PICKUP_SOME","PICKUP_HALF","PICKUP_ONE","PLACE_ALL","PLACE_SOME","PLACE_ONE","SWAP_WITH_CURSOR","DROP_ALL_CURSOR","DROP_ONE_CURSOR","DROP_ALL_SLOT","DROP_ONE_SLOT","MOVE_TO_OTHER_INVENTORY","HOTBAR_MOVE_AND_READD","HOTBAR_SWAP","CLONE_STACK","COLLECT_TO_CURSOR","UNKNOWN","PICKUP_FROM_BUNDLE","PICKUP_ALL_INTO_BUNDLE","PICKUP_SOME_INTO_BUNDLE","PLACE_FROM_BUNDLE","PLACE_ALL_INTO_BUNDLE","PLACE_SOME_INTO_BUNDLE"],
        "org/bukkit/event/inventory/InventoryCloseEvent$Reason"=>&["UNKNOWN","TELEPORT","CANT_USE","UNLOADED","OPEN_NEW","PLAYER","DISCONNECT","DEATH","PLUGIN"],
        "org/bukkit/event/inventory/InventoryType$SlotType"=>&["RESULT","CRAFTING","ARMOR","CONTAINER","QUICKBAR","OUTSIDE","FUEL"],
        "org/bukkit/event/inventory/DragType"=>&["SINGLE","EVEN"],
        "net/minecraft/world/inventory/Slot$Section"=>&["CONTAINER","INVENTORY","HOTBAR","EQUIPMENT"],
        "net/minecraft/world/inventory/ContainerInput"=>&["PICKUP","QUICK_MOVE","SWAP","CLONE","THROW","QUICK_CRAFT","PICKUP_ALL"],
        super::login::ASYNC_RESULT|super::login::RESULT|super::login::OLD_RESULT=>&["ALLOWED","KICK_FULL","KICK_BANNED","KICK_WHITELIST","KICK_OTHER"],
        CHAT_COLOR=>&["BLACK","DARK_BLUE","DARK_GREEN","DARK_AQUA","DARK_RED","DARK_PURPLE","GOLD","GRAY","DARK_GRAY","BLUE","GREEN","AQUA","RED","LIGHT_PURPLE","YELLOW","WHITE","MAGIC","BOLD","STRIKETHROUGH","UNDERLINE","ITALIC","RESET"],
        super::players::STAT=>&["ANIMALS_BRED","ARMOR_CLEANED","AVIATE_ONE_CM","BANNER_CLEANED","BEACON_INTERACTION","BELL_RING","BOAT_ONE_CM","BREAK_ITEM","BREWINGSTAND_INTERACTION","CAKE_SLICES_EATEN","CAULDRON_FILLED","CAULDRON_USED","CHEST_OPENED","CLEAN_SHULKER_BOX","CLIMB_ONE_CM","CRAFT_ITEM","CRAFTING_TABLE_INTERACTION","CROUCH_ONE_CM","DAMAGE_ABSORBED","DAMAGE_BLOCKED_BY_SHIELD","DAMAGE_DEALT","DAMAGE_DEALT_ABSORBED","DAMAGE_DEALT_RESISTED","DAMAGE_RESISTED","DAMAGE_TAKEN","DEATHS","DISPENSER_INSPECTED","DROP","DROP_COUNT","DROPPER_INSPECTED","ENDERCHEST_OPENED","ENTITY_KILLED_BY","FALL_ONE_CM","FISH_CAUGHT","FLOWER_POTTED","FLY_ONE_CM","FURNACE_INTERACTION","HAPPY_GHAST_ONE_CM","HOPPER_INSPECTED","HORSE_ONE_CM","INTERACT_WITH_ANVIL","INTERACT_WITH_BLAST_FURNACE","INTERACT_WITH_CAMPFIRE","INTERACT_WITH_CARTOGRAPHY_TABLE","INTERACT_WITH_GRINDSTONE","INTERACT_WITH_LECTERN","INTERACT_WITH_LOOM","INTERACT_WITH_SMITHING_TABLE","INTERACT_WITH_SMOKER","INTERACT_WITH_STONECUTTER","ITEM_ENCHANTED","JUMP","KILL_ENTITY","LEAVE_GAME","MINE_BLOCK","MINECART_ONE_CM","MOB_KILLS","NAUTILUS_ONE_CM","NOTEBLOCK_PLAYED","NOTEBLOCK_TUNED","OPEN_BARREL","PICKUP","PIG_ONE_CM","PLAY_ONE_MINUTE","PLAYER_KILLS","RAID_TRIGGER","RAID_WIN","RECORD_PLAYED","SHULKER_BOX_OPENED","SLEEP_IN_BED","SNEAK_TIME","SPRINT_ONE_CM","STRIDER_ONE_CM","SWIM_ONE_CM","TALKED_TO_VILLAGER","TARGET_HIT","TIME_SINCE_DEATH","TIME_SINCE_REST","TOTAL_WORLD_TIME","TRADED_WITH_VILLAGER","TRAPPED_CHEST_TRIGGERED","USE_ITEM","WALK_ON_WATER_ONE_CM","WALK_ONE_CM","WALK_UNDER_WATER_ONE_CM"],
        "org/bukkit/Statistic$Type"=>&["UNTYPED","ITEM","BLOCK","ENTITY"],
        super::metadata::STRATEGY=>&["CACHE_AFTER_FIRST_EVAL","NEVER_CACHE","CACHE_ETERNALLY"],
        "java/math/RoundingMode"=>&crate::java::ROUNDING_MODES,
        "java/text/NumberFormat$Style"=>&["SHORT","LONG"],
        "java/time/format/FormatStyle"=>&["FULL","LONG","MEDIUM","SHORT"],
        "java/util/concurrent/TimeUnit"=>&["NANOSECONDS","MICROSECONDS","MILLISECONDS","SECONDS","MINUTES","HOURS","DAYS"],
        "java/nio/file/FileVisitResult"=>&["CONTINUE","TERMINATE","SKIP_SUBTREE","SKIP_SIBLINGS"],
        "java/nio/file/FileVisitOption"=>&["FOLLOW_LINKS"],
        "java/lang/annotation/ElementType"=>&["TYPE","FIELD","METHOD","PARAMETER","CONSTRUCTOR","LOCAL_VARIABLE","ANNOTATION_TYPE","PACKAGE","TYPE_PARAMETER","TYPE_USE","MODULE","RECORD_COMPONENT"],
        "java/lang/annotation/RetentionPolicy"=>&["SOURCE","CLASS","RUNTIME"],
        "java/time/temporal/ChronoUnit"=>&["NANOS","MICROS","MILLIS","SECONDS","MINUTES","HOURS","HALF_DAYS","DAYS","WEEKS","MONTHS","YEARS","DECADES","CENTURIES","MILLENNIA","ERAS","FOREVER"],
        "java/time/Month"=>&["JANUARY","FEBRUARY","MARCH","APRIL","MAY","JUNE","JULY","AUGUST","SEPTEMBER","OCTOBER","NOVEMBER","DECEMBER"],
        "java/time/DayOfWeek"=>&["MONDAY","TUESDAY","WEDNESDAY","THURSDAY","FRIDAY","SATURDAY","SUNDAY"],
        "org/bukkit/event/entity/EntityRegainHealthEvent$RegainReason"=>&["REGEN","SATIATED","EATING","ENDER_CRYSTAL","MAGIC","MAGIC_REGEN","WITHER_SPAWN","WITHER","CUSTOM"],
        "org/bukkit/FireworkEffect$Type"=>&["BALL","BALL_LARGE","STAR","BURST","CREEPER"],
        "org/bukkit/DyeColor"|"net/minecraft/world/item/DyeColor"=>&["WHITE","ORANGE","MAGENTA","LIGHT_BLUE","YELLOW","LIME","PINK","GRAY","LIGHT_GRAY","CYAN","PURPLE","BLUE","BROWN","GREEN","RED","BLACK"],
        "org/bukkit/inventory/ItemFlag"=>&["HIDE_ENCHANTS","HIDE_ATTRIBUTES","HIDE_UNBREAKABLE","HIDE_DESTROYS","HIDE_PLACED_ON","HIDE_ADDITIONAL_TOOLTIP","HIDE_DYE","HIDE_ARMOR_TRIM","HIDE_STORED_ENCHANTS"],
        SLOT => &["HAND","OFF_HAND","FEET","LEGS","CHEST","HEAD","BODY","SADDLE"],
        "org/bukkit/World$Environment" => &["NORMAL","NETHER","THE_END","CUSTOM"],
        "org/bukkit/event/block/TNTPrimeEvent$PrimeCause" => &["FIRE","REDSTONE","PLAYER","EXPLOSION","PROJECTILE","BLOCK_BREAK","DISPENSER"],
        "org/bukkit/event/world/PortalCreateEvent$CreateReason" => &["FIRE","NETHER_PAIR","END_PLATFORM"],
        "org/bukkit/event/weather/WeatherChangeEvent$Cause"|"org/bukkit/event/weather/ThunderChangeEvent$Cause" => &["COMMAND","NATURAL","SLEEP","PLUGIN","UNKNOWN"],
        "io/papermc/paper/block/bed/BedRuleResult" => &["ALLOWED","TOO_MUCH_LIGHT","NEVER"],
        "io/papermc/paper/block/bed/BedEnterProblem" => &["TOO_FAR_AWAY","OBSTRUCTED","NOT_SAFE","EXPLOSION","OTHER"],
        "org/bukkit/event/player/PlayerBedEnterEvent$BedEnterResult" => &["OK","NOT_POSSIBLE_HERE","NOT_POSSIBLE_NOW","TOO_FAR_AWAY","OBSTRUCTED","NOT_SAFE","OTHER_PROBLEM","EXPLOSION"],
        "org/bukkit/TreeType"=>&[
            "TREE","BIG_TREE","REDWOOD","TALL_REDWOOD","BIRCH","JUNGLE","SMALL_JUNGLE","COCOA_TREE","JUNGLE_BUSH",
            "RED_MUSHROOM","BROWN_MUSHROOM","SWAMP","ACACIA","DARK_OAK","MEGA_REDWOOD","MEGA_PINE","TALL_BIRCH",
            "CHORUS_PLANT","CRIMSON_FUNGUS","WARPED_FUNGUS","AZALEA","MANGROVE","TALL_MANGROVE","CHERRY","PALE_OAK",
            "PALE_OAK_CREAKING","RED_POPLAR","ORANGE_POPLAR","YELLOW_POPLAR",
        ],
        super::packets::entity::GAME_TYPE => &["SURVIVAL","CREATIVE","ADVENTURE","SPECTATOR"],
        "org/bukkit/GameMode" => &["CREATIVE","SURVIVAL","ADVENTURE","SPECTATOR"],
        "org/bukkit/WeatherType"=> &["CLEAR","DOWNFALL"],
        "org/bukkit/Difficulty" => &["PEACEFUL","EASY","NORMAL","HARD"],
        "java/util/Locale$Category"=>&["DISPLAY","FORMAT"],
        "org/bukkit/event/EventPriority" => &super::events::PRIORITIES,
        "org/bukkit/permissions/PermissionDefault" => &["TRUE","FALSE","OP","NOT_OP"],
        "org/bukkit/plugin/ServicePriority" => &super::services::PRIORITY,
        "org/bukkit/plugin/PluginLoadOrder" => &["STARTUP","POSTWORLD"],
        "org/bukkit/event/server/ServerLoadEvent$LoadType" => &["STARTUP","RELOAD"],
        super::events::RESULT => &["DENY","DEFAULT","ALLOW"],
        super::interact::ACTION => &["LEFT_CLICK_BLOCK","RIGHT_CLICK_BLOCK","LEFT_CLICK_AIR","RIGHT_CLICK_AIR","PHYSICAL"],
        "org/bukkit/event/player/PlayerTeleportEvent$TeleportCause" => &[
            "ENDER_PEARL","COMMAND","PLUGIN","NETHER_PORTAL","END_PORTAL","SPECTATE",
            "END_GATEWAY","CONSUMABLE_EFFECT","DISMOUNT","EXIT_BED","UNKNOWN","CHORUS_FRUIT",
        ],
        super::worlds::FACE => &[
            "NORTH","EAST","SOUTH","WEST","UP","DOWN","NORTH_EAST","NORTH_WEST","SOUTH_EAST","SOUTH_WEST",
            "WEST_NORTH_WEST","NORTH_NORTH_WEST","NORTH_NORTH_EAST","EAST_NORTH_EAST",
            "EAST_SOUTH_EAST","SOUTH_SOUTH_EAST","SOUTH_SOUTH_WEST","WEST_SOUTH_WEST","SELF",
        ],
        super::dialogs::AFTER_ACTION => &["CLOSE","NONE","WAIT_FOR_RESPONSE"],
        "com/destroystokyo/paper/event/player/PlayerSetSpawnEvent$Cause" => &["BED","RESPAWN_ANCHOR","PLUGIN","COMMAND","UNKNOWN"],
        "org/bukkit/event/player/PlayerSpawnChangeEvent$Cause" => &["BED","RESPAWN_ANCHOR","PLUGIN","COMMAND","RESET","WORLD_DEFAULT","UNKNOWN"],
        "net/minecraft/world/level/biome/BiomeSpecialEffects$GrassColorModifier" => &["NONE","DARK_FOREST","SWAMP"],
        _ => return None,
    })
}

fn renamed<'a>(class:&str,name:&'a str)->&'a str{
    match (class,name){
        ("org/bukkit/inventory/ItemFlag","HIDE_POTION_EFFECTS"|"HIDE_ITEM_SPECIFICS")=>"HIDE_ADDITIONAL_TOOLTIP",
        (super::effects::EFFECT,_)=>super::effects::canonical(name),
        _=>name,
    }
}

impl Execution<'_> {
    pub(super) fn bungee_color(&mut self,key:&str)->Result<Value>{
        let invalid=||Fault::new("java/lang/IllegalArgumentException",format!("invalid color {key}"));
        let (code,name,ordinal)=if let Some(hex)=key.strip_prefix('#'){
            if hex.len()!=6||!hex.bytes().all(|ch|ch.is_ascii_hexdigit()){return Err(invalid());}
            (crate::message::legacy_hex(hex,'§'),key.to_owned(),None)
        }else{
            let name=key.to_ascii_uppercase();
            let code=crate::message::color_code(&name).ok_or_else(invalid)?;
            let index=variants(CHAT_COLOR).and_then(|v|v.iter().position(|&s|s==name)).ok_or_else(invalid)?;
            (format!("§{code}"),name.to_ascii_lowercase(),Some(index))
        };
        let color=self.named(BUNGEE_COLOR,&code)?;
        if self.field(color,"name")==Value::Null{
            let name=self.string(name)?;
            self.put(color,"name",name)?;
            if let Some(index)=ordinal{self.put(color,"ordinal",Value::Int(index as i32))?;}
        }
        Ok(color)
    }

    pub(super) fn bungee_color_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let result=match m.name{
            "of"|"valueOf" if self.vm.heap.class(first()?)?=="java/lang/String"=>self.bungee_color(&self.text(first()?)?.to_owned())?,
            "of" if self.vm.heap.class(first()?)?==super::color::AWT=>{
                let rgb=self.field(first()?,"value").int()?&0xffffff;
                self.bungee_color(&format!("#{rgb:06x}"))?
            }
            "getColor"=>{
                let name=self.text(self.field(this,"name"))?;
                if let Some(rgb)=crate::message::rgb(name){
                    self.boxed(super::color::AWT,Value::Int(rgb as i32|!0xffffff))?
                }else{Value::Null}
            }
            "getName"=>self.field(this,"name"),
            "name"=>self.string(self.text(self.field(this,"name"))?.to_ascii_uppercase())?,
            "ordinal"=>{
                let index=self.field(this,"ordinal");
                if index==Value::Null{return Err(Fault::new("java/lang/IllegalArgumentException","hex colors have no ordinal"));}
                index
            }
            "getByChar"=>{
                let code=char::from_u32(first()?.int()? as u32);
                if let Some(name)=variants(CHAT_COLOR).unwrap_or_default().iter().find(|&&n|crate::message::color_code(n)==code){
                    self.bungee_color(name)?
                }else{Value::Null}
            }
            "values"=>{
                let values=variants(CHAT_COLOR).unwrap_or_default().iter().map(|name|self.bungee_color(name)).collect::<Result<_>>()?;
                self.allocate(m.result(),Data::Values(values))?
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }

    pub(crate) fn enum_at(&mut self,class:&str,ordinal:i32)->Result<Value>{
        let name=variants(class).and_then(|names|names.get(ordinal as usize)).ok_or_else(||Fault::new("java/lang/IllegalArgumentException","invalid enum ordinal"))?;
        self.enum_value(class,name)
    }

    pub(crate) fn enum_value(&mut self, class: &str, name: &str) -> Result<Value> {
        let name=renamed(class,name);
        let index = variants(class).and_then(|values| values.iter().position(|&value| value == name))
            .ok_or_else(|| Fault::new("java/lang/IllegalArgumentException", format!("no constant {class}.{name}")))?;
        let value=if class==CLICK_ACTION{
            let kind=crate::java::case_format("UPPER_UNDERSCORE","UPPER_CAMEL",name);
            self.named(&format!("{class}${kind}"),name)?
        }else if class==CHAT_COLOR{
            let color=crate::message::color_code(name).ok_or_else(||Fault::new("java/lang/IllegalArgumentException",name))?;
            self.named(class,&format!("§{color}"))?
        }else{self.named(class,name)?};
        self.set_enum_identity(value,name,index)?;
        Ok(value)
    }

    pub(super) fn set_enum_identity(&mut self,value:Value,name:&str,index:usize)->Result<()>{
        if self.field(value, "ordinal") == Value::Null {
            let text = self.string(name)?;
            self.put(value,"name",text)?;
            self.put(value,"ordinal",Value::Int(index as i32))?;
        }
        Ok(())
    }

    pub(super) fn enum_api(&mut self, m: Member<'_>, this: Value, args: &[Value], names: &[&str]) -> Result<Option<Value>> {
        let result = match m.name {
            "values" => {
                let entries = names.iter().map(|s| self.enum_value(m.class,s)).collect::<Result<_>>()?;
                self.allocate(m.result(),Data::Values(entries))?
            }
            "valueOf" if m.class==super::maps::SCALE&&matches!(arg(args,0)?,Value::Int(_)) =>{
                let scale=arg(args,0)?.int()?;
                names.get(scale as usize).map_or(Ok(Value::Null),|name|self.enum_value(m.class,name))?
            }
            "getValue" if m.class==super::maps::SCALE => self.field(this,"ordinal"),
            "rotateClockwise" | "rotateCounterClockwise" if m.class=="org/bukkit/Rotation" => {
                let step=if m.name=="rotateClockwise" {1} else {-1};
                self.enum_at(m.class,(self.field(this,"ordinal").int()?+step).rem_euclid(names.len() as i32))?
            }
            "valueOf" => self.enum_value(m.class,&self.text(arg(args,0)?)?.to_owned())?,
            "ordinal" if self.field(this,"ordinal")!=Value::Null=>self.field(this,"ordinal"),
            "ordinal" => Value::Int(names.iter().position(|&v| self.text(this).ok() == Some(v)).unwrap_or_default() as i32),
            "getName" if m.class=="org/bukkit/WorldType"=>self.field(this,"name"),
            "getByName" if m.class=="org/bukkit/WorldType"=>{
                let name=self.text(arg(args,0)?)?.to_ascii_uppercase();
                if names.contains(&name.as_str()){self.enum_value(m.class,&name)?}else{Value::Null}
            }
            "getChar" if m.class==CHAT_COLOR=>Value::Int(self.text(this)?.chars().nth(1).unwrap_or_default() as i32),
            "isColor" if matches!(m.class,CHAT_COLOR|CHAT_FORMATTING)=>(self.field(this,"ordinal").int()?<16).into(),
            "isFormat" if matches!(m.class,CHAT_COLOR|CHAT_FORMATTING)=>(16..21).contains(&self.field(this,"ordinal").int()?).into(),
            "getName"|"getSerializedName" if m.class==CHAT_FORMATTING=>self.string(self.text(this)?.to_ascii_lowercase())?,
            "getChar" if m.class==CHAT_FORMATTING=>Value::Int(formatting_code(self.field(this,"ordinal").int()?) as i32),
            "toString" if m.class==CHAT_FORMATTING=>self.string(format!("\u{a7}{}",formatting_code(self.field(this,"ordinal").int()?)))?,
            "asBungee" if m.class==CHAT_COLOR=>self.bungee_color(&self.text(self.field(this,"name"))?.to_owned())?,
            "getByChar" if m.class==CHAT_COLOR=>{
                let code=match arg(args,0)?{
                    Value::Int(n)=>char::from_u32(n as u32),
                    text=>self.text(text)?.chars().next(),
                }.map(|c|c.to_ascii_lowercase());
                if let Some(name)=names.iter().find(|&&name|crate::message::color_code(name)==code){self.enum_value(m.class,name)?}else{Value::Null}
            }
            "isRightClick" if m.class==super::interact::ACTION=>self.text(this)?.starts_with("RIGHT_CLICK_").into(),
            "isLeftClick" if m.class==super::interact::ACTION=>self.text(this)?.starts_with("LEFT_CLICK_").into(),
            "intermediate" if m.class=="net/kyori/adventure/resource/ResourcePackStatus"=>matches!(self.text(this)?,"ACCEPTED"|"DOWNLOADED").into(),
            "translationKey"|"getTranslationKey" if m.class=="org/bukkit/GameMode"=>self.string(format!("gameMode.{}",self.text(this)?.to_ascii_lowercase()))?,
            "translationKey"|"getTranslationKey" if m.class=="org/bukkit/Difficulty"=>self.string(format!("options.difficulty.{}",self.text(this)?.to_ascii_lowercase()))?,
            "isHand" if m.class == SLOT => matches!(self.text(this)?, "HAND" | "OFF_HAND").into(),
            "isArmor" if m.class == SLOT => matches!(self.text(this)?, "FEET" | "LEGS" | "CHEST" | "HEAD" | "BODY").into(),
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
