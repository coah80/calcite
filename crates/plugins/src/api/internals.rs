use super::profiles::storage;
use super::packets::channel::{HELLO,INTENTION,LISTENER,NETWORK};
use super::inventory::{NMS_PLAYER,HUMAN as PLAYER_HANDLE,MAIN,SLOT,ABSTRACT};
use super::{CRAFT_SERVER, JAVA_PLUGIN, MINECRAFT_SERVER, SIMPLE_MANAGER,brigadier,permissions};
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const HUMAN:&str="org/bukkit/craftbukkit/entity/CraftHumanEntity";
const LIVING:&str="org/bukkit/craftbukkit/entity/CraftLivingEntity";
const ENTITY:&str="org/bukkit/craftbukkit/entity/CraftEntity";

const PLAYER: &str = super::PLAYER_API;
const HUMAN_API: &str = "org/bukkit/entity/HumanEntity";
const LIVING_API: &str = "org/bukkit/entity/LivingEntity";
const DAMAGEABLE: &str = "org/bukkit/entity/Damageable";
const ENTITY_API: &str = "org/bukkit/entity/Entity";
const SENDER: &str = "org/bukkit/command/CommandSender";
const PERMISSIBLE: &str = "org/bukkit/permissions/Permissible";
const OPERATOR: &str = "org/bukkit/permissions/ServerOperator";

pub(crate) fn interfaces(class: &str) -> Option<&'static [&'static str]> {
    Some(match class {
        "io/papermc/paper/network/ChannelInitializeListener"|"io/netty/channel/Channel"|"io/netty/channel/ChannelHandler"
        |"io/netty/channel/ChannelHandlerContext"|"io/netty/channel/ChannelPipeline"=>&[],
        super::worlds::WORLD => &[super::worlds::WORLD_API],
        super::PLAYER => &[PLAYER],
        HUMAN => &[HUMAN_API],
        LIVING => &[LIVING_API],
        ENTITY => &[ENTITY_API],
        PLAYER => &[HUMAN_API, "org/bukkit/conversations/Conversable", super::profiles::OFFLINE_API,
            "org/bukkit/plugin/messaging/PluginMessageRecipient", "net/kyori/adventure/identity/Identified",
            "net/kyori/adventure/bossbar/BossBarViewer", "com/destroystokyo/paper/network/NetworkClient"],
        HUMAN_API => &[LIVING_API, "org/bukkit/entity/AnimalTamer", "org/bukkit/inventory/InventoryHolder"],
        "org/bukkit/projectiles/ProjectileSource" => &[],
        LIVING_API => &["org/bukkit/attribute/Attributable", DAMAGEABLE, "org/bukkit/projectiles/ProjectileSource",
            "io/papermc/paper/entity/Frictional"],
        DAMAGEABLE => &[ENTITY_API],
        ENTITY_API => &["org/bukkit/metadata/Metadatable", SENDER, "org/bukkit/Nameable",
            "org/bukkit/persistence/PersistentDataHolder",
            "net/kyori/adventure/text/event/HoverEventSource<Lnet/kyori/adventure/text/event/HoverEvent$ShowEntity;>",
            "net/kyori/adventure/sound/Sound$Emitter", "io/papermc/paper/datacomponent/DataComponentView"],
        super::profiles::OFFLINE => &[super::profiles::OFFLINE_API],
        super::profiles::OFFLINE_API => &[OPERATOR, "org/bukkit/entity/AnimalTamer", super::serialization::SERIALIZABLE,
            "io/papermc/paper/persistence/PersistentDataViewHolder",
            "net/kyori/adventure/text/object/PlayerHeadObjectContents$SkinSource"],
        SENDER => &[super::audience::AUDIENCE, PERMISSIBLE],
        PERMISSIBLE => &[OPERATOR],
        OPERATOR => &[],
        super::CONSOLE => &[SENDER, "org/bukkit/conversations/Conversable"],
        super::REMOTE | super::commands::PROXIED => &[SENDER],
        super::audience::AUDIENCE => &["net/kyori/adventure/pointer/Pointered"],
        _ => return None,
    })
}

pub(crate) fn interface(class: &str) -> bool {
    !matches!(class, super::profiles::OFFLINE | super::PLAYER | HUMAN | LIVING | ENTITY | super::worlds::WORLD) && interfaces(class).is_some()
}

fn inherits(class: &str, target: &str) -> bool {
    interfaces(class).is_some_and(|interfaces| interfaces.iter().any(|name| {
        let name = name.split('<').next().unwrap_or(name);
        name == target || inherits(name, target)
    }))
}

pub(crate) fn superclass(class:&str)->Option<&'static str>{
    Some(match class{
        "org/bukkit/configuration/file/YamlConstructor"=>"org/yaml/snakeyaml/constructor/SafeConstructor",
        "org/yaml/snakeyaml/constructor/SafeConstructor"=>"org/yaml/snakeyaml/constructor/BaseConstructor",
        REPRESENTER=>SAFE_REPRESENTER,
        SAFE_REPRESENTER=>BASE_REPRESENTER,
        "java/io/FilterReader"=>"java/io/Reader",
        "java/security/DigestInputStream"=>"java/io/FilterInputStream",
        "java/io/FilterInputStream"=>"java/io/InputStream",
        "java/io/FilterWriter"=>"java/io/Writer",
        "java/io/PrintStream"|"java/io/BufferedOutputStream"|"java/io/DataOutputStream"=>"java/io/FilterOutputStream",
        "java/io/FilterOutputStream"=>"java/io/OutputStream",
        super::worlds::LEVEL=>super::packets::spawn::BASE_LEVEL,
        super::location::BLOCK_VECTOR=>super::location::VECTOR,
        super::packets::spawn::CLOUD|super::packets::spawn::MARKER=>super::packets::entity::ENTITY,
        super::packets::spawn::ARMOR_STAND|super::packets::spawn::SHULKER=>super::packets::entity::LIVING,
        super::help::INDEX|super::help::GENERIC|super::help::CUSTOM=>super::help::TOPIC,
        super::packets::CONNECTION=>super::packets::channel::COMMON,
        NMS_PLAYER=>PLAYER_HANDLE,
        PLAYER_HANDLE=>super::packets::entity::AVATAR,
        super::packets::entity::AVATAR=>super::packets::entity::LIVING,
        super::packets::entity::LIVING=>super::packets::entity::ENTITY,
        super::packets::entity::ENTITY=>"java/lang/Object",
        storage::DEDICATED=>storage::LIST,
        super::commands::CRAFT_MAP=>COMMAND_MAP,
        brigadier::LITERAL_NODE|brigadier::ARGUMENT_NODE=>brigadier::COMMAND,
        super::PLAYER=>HUMAN,
        HUMAN=>LIVING,
        LIVING=>ENTITY,
        ENTITY=>"java/lang/Object",
        crate::java::loaders::PLUGIN_LOADER|crate::java::loaders::PAPER=>crate::java::loaders::URL_LOADER,
        crate::java::loaders::URL_LOADER=>"java/security/SecureClassLoader",
        "java/security/SecureClassLoader"=>"java/lang/ClassLoader",
        _=>return None,
    })
}

pub(super) fn assignable(mut name:&str,target:&str)->bool{
    if name==permissions::BASE && matches!(target,"org/bukkit/permissions/Permissible"|"org/bukkit/permissions/ServerOperator"){return true;}
    if (target.starts_with("org/bukkit/") || target.starts_with("net/kyori/") ||
        target.starts_with("io/papermc/") || target.starts_with("com/destroystokyo/"))
        && inherits(name, target) { return true; }
    while let Some(parent)=superclass(name){
        if target==parent{return true;}
        name=parent;
    }
    false
}

const COMMAND_MAP:&str="org/bukkit/command/SimpleCommandMap";
const REPRESENTER:&str="org/yaml/snakeyaml/representer/Representer";
const SAFE_REPRESENTER:&str="org/yaml/snakeyaml/representer/SafeRepresenter";
const BASE_REPRESENTER:&str="org/yaml/snakeyaml/representer/BaseRepresenter";

pub(crate) fn nested(class:&str)->&'static [&'static str]{
    match class{
        super::packets::SYNC=>&["net/minecraft/network/syncher/SynchedEntityData$DataItem","net/minecraft/network/syncher/SynchedEntityData$DataValue","net/minecraft/network/syncher/SynchedEntityData$Builder"],
        "net/minecraft/network/protocol/game/ClientboundPlayerInfoUpdatePacket"=>&[
            "net/minecraft/network/protocol/game/ClientboundPlayerInfoUpdatePacket$Entry",
            "net/minecraft/network/protocol/game/ClientboundPlayerInfoUpdatePacket$Action",
        ],
        "net/minecraft/world/scores/Team"=>&["net/minecraft/world/scores/Team$Visibility","net/minecraft/world/scores/Team$CollisionRule"],
        "java/util/Map"=>&["java/util/Map$Entry"],
        _=>&[]
    }
}

const REFERENCE_SET:&str="it/unimi/dsi/fastutil/objects/ReferenceOpenHashSet";
const SYNCHRONIZED_REFERENCES:&str="it/unimi/dsi/fastutil/objects/ReferenceCollections$SynchronizedCollection";

pub(crate) fn fields(class:&str)->&'static [(&'static str,&'static str,u16)]{
    match class{
        "java/io/ByteArrayOutputStream"=>&[("count","I",4)],
        super::maps::CRAFT_VIEW=>&[("worldMap","Lnet/minecraft/world/level/saveddata/maps/MapItemSavedData;",16)],
        super::maps::RENDER_DATA=>&[("buffer","[B",1),("cursors","Ljava/util/List;",17)],
        super::maps::INDEX=>&[("lastMapId","I",2),("TYPE","Lnet/minecraft/world/level/saveddata/SavedDataType;",25)],
        super::maps::SAVED_MAP=>&[("colors","[B",1),("carriedByPlayers","Ljava/util/Map;",17)],
        "com/velocitypowered/api/proxy/ProxyServer"=>&[("cm","Lcom/velocitypowered/proxy/network/ConnectionManager;",18)],
        "com/velocitypowered/proxy/network/ConnectionManager"=>&[
            ("SERVER_WRITE_MARK","Lio/netty/channel/WriteBufferWaterMark;",26),
            ("workerGroup","Lio/netty/channel/IoEventLoopGroup;",18),
            ("serverChannelInitializer","Lcom/velocitypowered/proxy/network/ServerChannelInitializerHolder;",18),("backendChannelInitializer","Lcom/velocitypowered/proxy/network/BackendChannelInitializerHolder;",18)],
        "com/velocitypowered/proxy/connection/client/InitialInboundConnection"=>&[("connection","Lcom/velocitypowered/proxy/connection/MinecraftConnection;",18),("handshake","Lcom/velocitypowered/proxy/protocol/packet/HandshakePacket;",18)],
        super::proxy::channels::LOGIN_INBOUND=>&[("delegate","Lcom/velocitypowered/proxy/connection/client/InitialInboundConnection;",18)],
        "com/velocitypowered/proxy/connection/MinecraftConnection"=>&[("channel","Lio/netty/channel/Channel;",18),("remoteAddress","Ljava/net/SocketAddress;",2)],
        "com/velocitypowered/proxy/connection/client/InitialLoginSessionHandler"=>&[("forceKeyAuthentication","Z",2)],
        "com/velocitypowered/proxy/protocol/packet/HandshakePacket"=>&[("serverAddress","Ljava/lang/String;",2)],
        "net/md_5/bungee/netty/HandlerBoss"=>&[("handler","Lnet/md_5/bungee/netty/PacketHandler;",2)],
        "net/md_5/bungee/connection/InitialHandler"=>&[("ch","Lnet/md_5/bungee/netty/ChannelWrapper;",2),("loginProfile","Lnet/md_5/bungee/connection/LoginResult;",2),("name","Ljava/lang/String;",2)],
        "net/md_5/bungee/BungeeCord"=>&[("eventLoops","Lio/netty/channel/MultiThreadIoEventLoopGroup;",17),("listeners","Ljava/util/Collection;",18)],
        "io/netty/channel/DefaultChannelConfig"=>&[("channel","Lio/netty/channel/Channel;",20)],
        super::registry::game::MAPPED=>&[("frozen","Z",2)],
        super::packets::protocol::PAYLOAD_CODEC=>&[("val$fallback","Lnet/minecraft/network/protocol/common/custom/CustomPacketPayload$FallbackProvider;",0x1000)],
        super::packets::channel::SERVER_ACCEPTOR=>&[("childHandler","Lio/netty/channel/ChannelHandler;",18)],
        REFERENCE_SET=>&[("key","[Ljava/lang/Object;",128)],
        SYNCHRONIZED_REFERENCES=>&[("collection","Lit/unimi/dsi/fastutil/objects/ReferenceCollection;",20)],
        brigadier::COMMANDS=>&[("invalid","Z",2),("buildContext","Lnet/minecraft/commands/CommandBuildContext;",18)],
        super::brigadier::registry::INFOS=>&[("BY_CLASS","Ljava/util/Map;",26)],
        "org/bukkit/inventory/meta/SkullMeta"=>&[("profile","Lcom/mojang/authlib/GameProfile;",2)],
        super::inventory::CRAFT_META=>&[
            ("unhandledTags","Ljava/util/Map;",18),("displayName","Lnet/minecraft/network/chat/Component;",2),
            ("lore","Ljava/util/List;",2),("customTag","Lnet/minecraft/nbt/CompoundTag;",2)],
        super::codecs::CUSTOM_DATA=>&[("tag","Lnet/minecraft/nbt/CompoundTag;",18)],
        super::registry::game::BIOME=>&[("climateSettings","Lnet/minecraft/world/level/biome/Biome$ClimateSettings;",18)],
        super::registry::game::CLIMATE=>&[("downfall","F",18),("temperature","F",18)],
        super::codecs::PATCHED=>&[("patch","Lit/unimi/dsi/fastutil/objects/Reference2ObjectMap;",2)],
        super::inventory::NMS_STACK=>&[("components","Lnet/minecraft/core/component/PatchedDataComponentMap;",18)],
        super::inventory::CRAFT_STACK=>&[("handle","Lnet/minecraft/world/item/ItemStack;",1)],
        super::inventory::CRAFT_INVENTORY=>&[("inventory","Lnet/minecraft/world/Container;",20)],
        super::inventory::MINECRAFT_INVENTORY=>&[("title","Ljava/lang/String;",2)],
        crate::java::loaders::URL_LOADER=>&[("ucp","Ljdk/internal/loader/URLClassPath;",18)],
        crate::java::loaders::URL_PATH=>&[("path","Ljava/util/ArrayList;",18),("unopenedUrls","Ljava/util/ArrayDeque;",18)],
        "java/lang/invoke/MethodHandles$Lookup"=>&[("IMPL_LOOKUP","Ljava/lang/invoke/MethodHandles$Lookup;",24)],
        super::profiles::auth::PROPERTY=>&[
            ("name","Ljava/lang/String;",18),("value","Ljava/lang/String;",18),("signature","Ljava/lang/String;",18),
        ],
        super::profiles::auth::PROPERTY_MAP=>&[("properties","Lcom/google/common/collect/Multimap;",18)],
        super::profiles::auth::GAME_PROFILE=>&[
            ("id","Ljava/util/UUID;",18),("name","Ljava/lang/String;",18),
            ("properties","Lcom/mojang/authlib/properties/PropertyMap;",18),
        ],
        "sun/misc/Unsafe"=>&[("theUnsafe","Lsun/misc/Unsafe;",26)],
        "org/yaml/snakeyaml/constructor/BaseConstructor"=>&[("yamlConstructors","Ljava/util/Map;",20)],
        BASE_REPRESENTER=>&[("representers","Ljava/util/Map;",20),("multiRepresenters","Ljava/util/Map;",20),
            ("nullRepresenter","Lorg/yaml/snakeyaml/representer/Represent;",4),("representedObjects","Ljava/util/Map;",20)],
        SAFE_REPRESENTER=>&[("classTags","Ljava/util/Map;",4)],
        "java/io/FilterReader"=>&[("in","Ljava/io/Reader;",4)],
        "java/io/FilterInputStream"=>&[("in","Ljava/io/InputStream;",68)],
        "java/io/FilterWriter"=>&[("out","Ljava/io/Writer;",4)],
        "java/io/FilterOutputStream"=>&[("out","Ljava/io/OutputStream;",4)],
        "java/io/Reader"|"java/io/Writer"=>&[("lock","Ljava/lang/Object;",4)],
        super::worlds::LEVEL=>&[("entityManager","Lnet/minecraft/world/level/entity/PersistentEntitySectionManager;",18)],
        super::packets::entity::ENTITY=>&[("vehicle","Lnet/minecraft/world/entity/Entity;",2),("passengers","Lcom/google/common/collect/ImmutableList;",1),("persist","Z",1),("yRotO","F",1),("xRotO","F",1)],
        super::help::TOPIC=>&[("name","Ljava/lang/String;",4),("shortText","Ljava/lang/String;",4),("fullText","Ljava/lang/String;",4),("amendedPermission","Ljava/lang/String;",4)],
        super::help::SIMPLE=>&[("helpTopics","Ljava/util/Map;",18)],
        super::help::INDEX=>&[("allTopics","Ljava/util/Collection;",4),("preamble","Ljava/lang/String;",4)],
        super::packets::channel::COMMON=>&[("connection","Lnet/minecraft/network/Connection;",20)],
        NETWORK=>&[("channel","Lio/netty/channel/Channel;",1),("address","Ljava/net/SocketAddress;",1),("spoofedUUID","Ljava/util/UUID;",1)],
        LISTENER=>&[("iKnowThisMayNotBeTheBestIdeaButPleaseDisableUsernameValidation","Z",1)],
        super::packets::SYNC=>&[("itemsById","[Lnet/minecraft/network/syncher/SynchedEntityData$DataItem;",18)],
        crate::java::vectors::VECTOR=>&[("x","F",1),("y","F",1),("z","F",1)],
        crate::java::vectors::QUATERNION=>&[("x","F",1),("y","F",1),("z","F",1),("w","F",1)],
        super::settings::GLOBAL=>&[("proxies","Lio/papermc/paper/configuration/GlobalConfiguration$Proxies;",1)],
        super::settings::PROXIES=>&[("velocity","Lio/papermc/paper/configuration/GlobalConfiguration$Proxies$Velocity;",1),("bungeeCord","Lio/papermc/paper/configuration/GlobalConfiguration$Proxies$BungeeCord;",1)],
        super::settings::VELOCITY_CONFIG=>&[("enabled","Z",1),("onlineMode","Z",1),("secret","Ljava/lang/String;",1)],
        super::settings::BUNGEE_CONFIG=>&[("enabled","Z",1),("onlineMode","Z",1)],
        super::settings::PAPER=>&[("config","Lorg/bukkit/configuration/file/YamlConfiguration;",9),("velocitySupport","Z",9)],
        super::settings::SPIGOT=>&[("config","Lorg/bukkit/configuration/file/YamlConfiguration;",9),("bungee","Z",9)],
        super::commands::FORMATTED=>&[("formatStrings","[Ljava/lang/String;",18)],
        storage::LIST=>&[
            ("playerIo","Lnet/minecraft/world/level/storage/PlayerDataStorage;",17),
            ("players","Ljava/util/List;",17),
        ],
        PLAYER_HANDLE=>&[
            ("gameProfile","Lcom/mojang/authlib/GameProfile;",1),
            ("inventoryMenu","Lnet/minecraft/world/inventory/InventoryMenu;",17),
            ("containerMenu","Lnet/minecraft/world/inventory/AbstractContainerMenu;",1),
        ],
        NMS_PLAYER=>&[
            ("containerSynchronizer","Lnet/minecraft/world/inventory/ContainerSynchronizer;",18),
            ("gameMode","Lnet/minecraft/server/level/ServerPlayerGameMode;",17),
            ("listName","Lnet/minecraft/network/chat/Component;",1),
            ("connection","Lnet/minecraft/server/network/ServerGamePacketListenerImpl;",1),
            ("server","Lnet/minecraft/server/MinecraftServer;",17),
        ],
        MAIN=>&[
            ("player","Lnet/minecraft/world/entity/player/Player;",17),
        ],
        MINECRAFT_SERVER=>&[
            ("server","Lorg/bukkit/craftbukkit/CraftServer;",17),
            ("recentTps","[D",17),
        ],
        HUMAN=>&[
            ("perm","Lorg/bukkit/permissions/PermissibleBase;",2),
        ],
        permissions::BASE=>&[
            ("opable","Lorg/bukkit/permissions/ServerOperator;",18),
            ("permissions","Ljava/util/Map;",18),
            ("attachments","Ljava/util/List;",18),
        ],
        SIMPLE_MANAGER=>&[
            ("permissions","Ljava/util/Map;",18),
            ("permSubs","Ljava/util/Map;",18),
            ("defaultPerms","Ljava/util/Map;",18),
            ("defSubs","Ljava/util/Map;",18),
            ("commandMap","Lorg/bukkit/command/SimpleCommandMap;",18),
        ],
        CRAFT_SERVER=>&[
            ("console","Lnet/minecraft/server/MinecraftServer;",18),
            ("commandMap","Lorg/bukkit/command/SimpleCommandMap;",18),
        ],
        COMMAND_MAP=>&[
            ("knownCommands","Ljava/util/Map;",20),
        ],
        JAVA_PLUGIN=>&[
            ("logger","Ljava/util/logging/Logger;",2),
        ],
        permissions::PERMISSION=>&[
            ("children","Ljava/util/Map;",18),
            ("name","Ljava/lang/String;",2),
            ("description","Ljava/lang/String;",2),
        ],
        brigadier::COMMAND=>&[
            ("children","Ljava/util/Map;",18),
            ("literals","Ljava/util/Map;",18),
            ("arguments","Ljava/util/Map;",18),
            ("command","Lcom/mojang/brigadier/Command;",2),
            ("requirement","Ljava/util/function/Predicate;",18),
            ("redirect","Lcom/mojang/brigadier/tree/CommandNode;",18),
            ("modifier","Lcom/mojang/brigadier/RedirectModifier;",18),
            ("fork","Z",18),
        ],
        brigadier::ARGUMENT_NODE=>&[
            ("type","Lcom/mojang/brigadier/arguments/ArgumentType;",18),
            ("customSuggestions","Lcom/mojang/brigadier/suggestion/SuggestionProvider;",18),
        ],
        SLOT=>&[
            ("container","Lnet/minecraft/world/Container;",17),
            ("index","I",1),
            ("slot","I",18),
            ("x","I",17),
            ("y","I",17),
        ],
        ABSTRACT=>&[
            ("containerId","I",17),
            ("slots","Lnet/minecraft/core/NonNullList;",17),
        ],
        super::moonrise::CHUNK_SCHEDULER=>&[
            ("schedulingLockArea","Lca/spottedleaf/concurrentutil/lock/ReentrantAreaLock;",18),
            ("chunkHolderManager","Lca/spottedleaf/moonrise/patches/chunk_system/scheduling/ChunkHolderManager;",18),
            ("loadExecutor","Lca/spottedleaf/concurrentutil/executor/thread/BalancedPrioritisedThreadPool$OrderedStreamGroup$Queue;",18),
        ],
        super::moonrise::CHUNK_CACHE=>&[
            ("chunkMap","Lnet/minecraft/server/level/ChunkMap;",18),
        ],
        _=>&[],
    }
}

impl Execution<'_>{
    pub(crate) fn inherited_field(&mut self,member:Member<'_>,this:Value,write:Option<Value>)->Result<Option<Value>>{
        let mut name=member.class.to_owned();
        let mut seen=std::collections::HashSet::new();
        let mut owner=self.owner;
        while seen.insert(name.clone()){
            if let Some(info)=self.vm.classes.find(owner,&name)?{
                let Some(parent)=&info.parent else{break;};
                owner=info.owner;
                name=parent.clone();
            }else if let Some(parent)=superclass(&name){name=parent.to_owned();}else{break;}
            if fields(&name).iter().any(|&(n,d,_)|n==member.name&&d==member.descriptor){
                return self.internal_field(Member::new(&name,member.name,member.descriptor),this,write);
            }
        }
        Ok(None)
    }

    pub(crate) fn internal_field(&mut self,m:Member<'_>,this:Value,write:Option<Value>)->Result<Option<Value>>{
        let readonly=||Fault::new("java/lang/IllegalAccessException","final field");
        Ok(Some(match (m.class,m.name){
            ("java/io/ByteArrayOutputStream","count")=>{
                if let Some(value)=write{
                    let count=value.int()? as usize;
                    let Data::Bytes(bytes)=&mut self.object_mut(this)?.data else{return Err(Fault::invalid("invalid output buffer"))};
                    if count>bytes.len(){return Err(Fault::invalid("invalid output count"));}
                    bytes.truncate(count);
                }
                Value::Int(self.bytes(this)?.len() as i32)
            }
            (super::maps::CRAFT_VIEW,"worldMap")|(super::maps::RENDER_DATA,"buffer"|"cursors")
            |(super::maps::INDEX,"lastMapId")|(super::maps::SAVED_MAP,"colors"|"carriedByPlayers")=>self.saved_map_field(m,this,write)?,
            (brigadier::COMMANDS,"buildContext")=>{
                if write.is_some(){return Err(readonly());}
                self.named(brigadier::BUILD_CONTEXT,"server")?
            }
            ("org/yaml/snakeyaml/constructor/BaseConstructor","yamlConstructors")=>{
                if self.vm.classes.find(self.owner,m.class)?.is_some(){return Ok(None);}
                if write.is_some(){return Err(readonly());}
                let map=self.field(this,m.name);
                if map!=Value::Null{return Ok(Some(map));}
                let mut entries=Vec::new();
                for name in ["MAP","SEQ","STR","INT","BOOL","FLOAT","NULL","TIMESTAMP","BINARY","SET"]{
                    let tag=self.named("org/yaml/snakeyaml/nodes/Tag",name)?;
                    let construct=self.named("org/yaml/snakeyaml/constructor/Construct",name)?;
                    entries.push((tag,construct));
                }
                let map=self.allocate("java/util/HashMap",crate::vm::Data::Map(entries))?;
                self.put(this,m.name,map)?;
                map
            }
            (BASE_REPRESENTER|SAFE_REPRESENTER,_)=>{
                if self.vm.classes.find(self.owner,m.class)?.is_some(){return Ok(None);}
                if let Some(value)=write{self.put(this,m.name,value)?;return Ok(Some(value));}
                let value=self.field(this,m.name);
                if value!=Value::Null||m.name=="nullRepresenter"{return Ok(Some(value));}
                let map=self.allocate("java/util/LinkedHashMap",crate::vm::Data::Map(Vec::new()))?;
                self.put(this,m.name,map)?;
                map
            }
            ("org/bukkit/inventory/meta/SkullMeta","profile")=>{
                if let Some(value)=write{
                    self.item_meta(Member::new(m.class,"setOwnerProfile","(Lorg/bukkit/profile/PlayerProfile;)V"),this,&[value])?;
                    Value::Null
                }else{
                    let profile=self.virtual_call(this,"getOwnerProfile","()Lorg/bukkit/profile/PlayerProfile;",&[])?;
                    if profile==Value::Null{Value::Null}else{
                        let id=self.field(profile,"uuid");
                        let id=if id==Value::Null{0}else{self.id(id)?};
                        let name=self.text(self.field(profile,"name")).unwrap_or_default().to_owned();
                        self.make_game_profile(id,name,self.profile_values(profile)?)?
                    }
                }
            }
            (super::inventory::CRAFT_META,"displayName"|"lore")=>return self.item_meta(m,this,write.as_slice()),
            ("com/velocitypowered/proxy/connection/MinecraftConnection","remoteAddress")=>self.connection_address(self.field(this,"network"),write)?,
            ("net/md_5/bungee/BungeeCord","eventLoops")|("com/velocitypowered/proxy/network/ConnectionManager","workerGroup")=>self.proxy_workers(this)?,
            ("com/velocitypowered/api/proxy/ProxyServer","cm")=>self.velocity_connections()?,
            (REFERENCE_SET,"key")|(SYNCHRONIZED_REFERENCES,"collection")=>{
                if write.is_some(){return Err(readonly());}
                if m.name=="collection"{this}else{
                    let items=self.iterable_items(this)?;
                    self.allocate("[Ljava/lang/Object;",crate::vm::Data::Values(items))?
                }
            }
            (super::packets::protocol::CODEC,"toId"|"byId")=>{
                if write.is_some(){return Err(readonly());}
                self.field(this,m.name)
            }
            (crate::java::loaders::URL_LOADER,"ucp")|(crate::java::loaders::URL_PATH,"path"|"unopenedUrls")=>{
                if write.is_some(){return Err(readonly());}
                if m.name=="ucp"{self.loader_path(this)?}else{self.field(this,m.name)}
            }
            (super::settings::GLOBAL|super::settings::PROXIES|super::settings::VELOCITY_CONFIG|super::settings::BUNGEE_CONFIG,_)
            |("java/io/FilterReader"|"java/io/FilterInputStream","in")|("java/io/FilterWriter","out")|("java/io/Reader"|"java/io/Writer","lock")=>{
                if let Some(value)=write{self.put(this,m.name,value)?;}
                self.field(this,m.name)
            }
            ("java/io/FilterOutputStream","out")=>{
                let field=if self.field(this,"out")==Value::Null&&self.field(this,"destination")!=Value::Null{"destination"}else{"out"};
                if let Some(value)=write{self.put(this,field,value)?;}
                self.field(this,field)
            }
            (super::codecs::CUSTOM_DATA,"tag")=>{
                if write.is_some(){return Err(readonly());}
                self.field(this,"tag")
            }
            (super::registry::game::BIOME,"climateSettings")=>{
                if write.is_some(){return Err(readonly());}
                self.named(super::registry::game::CLIMATE,&self.text(this)?.to_owned())?
            }
            (super::registry::game::CLIMATE,"temperature"|"downfall")=>{
                if write.is_some(){return Err(readonly());}
                return self.biome_api(m,this);
            }
            (super::codecs::PATCHED,"patch")=>{
                if write.is_some(){return Err(readonly());}
                self.component_patch(this)?
            }
            (super::inventory::NMS_STACK,"components")=>{
                if write.is_some(){return Err(readonly());}
                self.component_map(this)?
            }
            (super::inventory::CRAFT_INVENTORY|super::inventory::CUSTOM,"inventory")=>{
                if write.is_some(){return Err(readonly());}
                self.inventory_handle(this)?
            }
            (super::inventory::MINECRAFT_INVENTORY,"title")=>self.custom_title(this,write)?,
            (super::inventory::CRAFT_STACK,"handle")=>{
                if let Some(handle)=write{
                    let item=if handle==Value::Null{crate::Item::empty()}else{self.item_data(handle)?.clone()};
                    self.put(this,"handle",handle)?;
                    self.replace_item(this,item)?;
                }
                let handle=self.field(this,"handle");
                if handle==Value::Null{
                    let item=self.item_data(this)?.clone();
                    if item.is_empty(){return Ok(Some(Value::Null));}
                    let handle=self.native_stack(item)?;
                    if self.field(this,"source")!=Value::Null{
                        for name in ["source","slot"]{
                            self.put(handle,name,self.field(this,name))?;
                            self.put(this,name,Value::Null)?;
                        }
                    }
                    self.put(this,"handle",handle)?;
                    handle
                }else{handle}
            }
            (super::inventory::CRAFT_META,"unhandledTags")=>{
                let entries=self.field(this,m.name);
                if let Some(value)=write{self.put(this,m.name,value)?;value}
                else if entries!=Value::Null{entries}
                else{
                    let values=self.allocate("java/util/LinkedHashMap",crate::vm::Data::Map(Vec::new()))?;
                    self.put(this,m.name,values)?;
                    values
                }
            }
            (super::worlds::LEVEL,"entityManager")=>{
                if write.is_some(){return Err(readonly());}
                self.level_store(this)?
            }
            (super::packets::entity::ENTITY,"passengers") if write.is_none()=>self.passenger_list(this)?,
            (super::packets::entity::ENTITY,"vehicle") if write.is_none()=>self.native_vehicle(this)?,
            (super::packets::entity::ENTITY,"persist"|"yRotO"|"xRotO"|"vehicle"|"passengers")=>{
                if let Some(value)=write{self.put(this,m.name,value)?;}
                self.field(this,m.name)
            }
            (super::help::TOPIC|super::help::GENERIC|super::help::INDEX|super::help::CUSTOM,"name"|"shortText"|"fullText"|"amendedPermission"|"allTopics"|"preamble")=>{
                if let Some(value)=write{self.put(this,m.name,value)?;}
                self.field(this,m.name)
            }
            (super::help::SIMPLE,"helpTopics")=>{
                if write.is_some(){return Err(readonly());}
                self.help_topic_map()?
            }
            (super::profiles::auth::PROPERTY_MAP,"properties")=>{
                if write.is_some(){return Err(readonly());}
                self.copy_object(this,"com/google/common/collect/ImmutableMultimap")?
            }
            (super::profiles::auth::PROPERTY,"name"|"value"|"signature")|
            (super::profiles::auth::GAME_PROFILE,"id"|"name"|"properties")=>{
                if write.is_some(){return Err(readonly());}
                self.field(this,m.name)
            }
            (super::packets::channel::COMMON,"connection")=>{
                if write.is_some(){return Err(readonly());}
                self.network_connection(self.id(this)?)?
            }
            (NETWORK,"address")=>self.connection_address(this,write)?,
            (NETWORK,"packetListener"|"spoofedUUID")|(INTENTION,"hostName"|"port"|"protocolVersion"|"intention")
            |(HELLO,"name"|"profileId")|(LISTENER,"connection"|"resolvedUserProfile"|"iKnowThisMayNotBeTheBestIdeaButPleaseDisableUsernameValidation")=>{
                if let Some(value)=write{self.put(this,m.name,value)?;}
                self.object(this)?.get(m.name).unwrap_or_else(||Value::zero(m.descriptor))
            }
            (NETWORK,"channel")=>{
                if write.is_some(){return Err(readonly());}
                self.field(this,"channel")
            }
            (super::packets::SYNC,"itemsById")=>{
                if write.is_some(){return Err(readonly());}
                self.field(this,"itemsById")
            }
            (crate::java::vectors::VECTOR|crate::java::vectors::QUATERNION,"x"|"y"|"z"|"w")=>{
                if let Some(value)=write{self.put(this,m.name,value)?;}
                self.field(this,m.name)
            }
            (storage::LIST|storage::DEDICATED,"playerIo"|"players")=>{
                if write.is_some(){return Err(readonly());}
                if m.name=="players"{self.native_users()?}else{self.named(storage::STORAGE,"players")?}
            }
            (NMS_PLAYER|PLAYER_HANDLE,"gameProfile")=>{
                if let Some(value)=write{self.put(this,m.name,value)?;}
                self.game_profile(this)?
            }
            (NMS_PLAYER,"listName")=>{
                if let Some(value)=write{self.put(this,m.name,value)?;}
                self.field(this,m.name)
            }
            (NMS_PLAYER,"gameMode")=>{
                if write.is_some(){return Err(readonly());}
                let mode=self.field(this,m.name);
                if mode!=Value::Null{mode}else{
                    let value=self.new_object(super::packets::entity::MODE)?;
                    self.put(value,"player",this)?;
                    self.put(this,m.name,value)?;
                    value
                }
            }
            (NMS_PLAYER,"server")=>{
                if write.is_some(){return Err(readonly());}
                self.named(MINECRAFT_SERVER,"Calcite")?
            }
            (ABSTRACT,"containerId"|"slots")|(SLOT,"container"|"slot"|"index"|"x"|"y")=>{
                if let Some(value)=write{self.put(this,m.name,value)?;}
                self.field(this,m.name)
            }
            (CRAFT_SERVER,"console")=>{
                if write.is_some(){return Err(readonly());}
                self.named(MINECRAFT_SERVER,"Calcite")?
            }
            (MINECRAFT_SERVER,"storageSource")=>{
                if write.is_some(){return Err(readonly());}
                self.named(super::codecs::saved::ACCESS,"server")?
            }
            (MINECRAFT_SERVER,"connection")=>{
                if write.is_some(){return Err(readonly());}
                self.server_listener()?
            }
            ("io/netty/channel/DefaultChannelConfig","channel")|
            (super::packets::channel::SERVER_ACCEPTOR,"childHandler")|
            (super::packets::channel::ACCEPTOR,"channels"|"connections"|"running"|"server")=>{
                if let Some(value)=write{self.put(this,m.name,value)?;}
                self.field(this,m.name)
            }
            (MINECRAFT_SERVER,"server")=>{
                if write.is_some(){return Err(readonly());}
                self.named(CRAFT_SERVER,"Calcite")?
            }
            (NMS_PLAYER,"containerSynchronizer")=>{
                if write.is_some(){return Err(readonly());}
                self.container_synchronizer(this)?
            }
            (super::codecs::SYNCHRONIZER,"cache"|"this$0")=>{
                if write.is_some(){return Err(readonly());}
                self.field(this,m.name)
            }
            (NMS_PLAYER|PLAYER_HANDLE,"inventoryMenu"|"containerMenu"|"connection")|(MAIN,"player")=>{
                if let Some(value)=write{
                    if !matches!(m.name,"containerMenu"|"connection"){return Err(readonly());}
                    self.put(this,m.name,value)?;
                }
                if m.name=="containerMenu"&&write.is_none(){self.current_menu(this)?}else{self.field(this,m.name)}
            }
            (HUMAN,"perm")=>self.player_permissible(this,write)?,
            (permissions::BASE,"permissions")=>self.permission_map(this,write)?,
            (permissions::BASE,"opable"|"attachments")=>{
                if let Some(value)=write{self.put(this,m.name,value)?;}
                self.field(this,m.name)
            }
            (SIMPLE_MANAGER,"permissions"|"permSubs"|"defaultPerms"|"defSubs")=>self.manager_map(this,m.name,write)?,
            (SIMPLE_MANAGER|CRAFT_SERVER,"commandMap")=>{
                if write.is_some(){return Err(readonly());}
                self.command_map_object()?
            }
            (COMMAND_MAP,"knownCommands")=>{
                if write.is_some(){return Err(readonly());}
                self.virtual_call(this,"getKnownCommands","()Ljava/util/Map;",&[])?
            }
            (MINECRAFT_SERVER,"recentTps") if m.descriptor=="[D"=>{
                if write.is_some(){return Err(readonly());}
                self.tps()?
            }
            (permissions::PERMISSION,"name")=>{
                if write.is_some(){return Err(readonly());}
                self.string(self.text(this)?.to_owned())?
            }
            (brigadier::COMMAND,"requirement") if write.is_none()=>self.node_requirement(this)?,
            (brigadier::COMMAND,"children"|"literals"|"arguments")=>{
                if let Some(map)=write{self.put(this,m.name,map)?;}
                self.node_map(this,m.name)?
            }
            (brigadier::COMMANDS,"invalid")|(permissions::PERMISSION,"children"|"description")|(brigadier::ARGUMENT_NODE,"customSuggestions"|"type")
            |(brigadier::COMMAND,"command"|"requirement"|"redirect"|"modifier"|"fork")=>{
                let key=match m.name{"customSuggestions"=>"suggests","type"=>"parser","command"=>"executes","requirement"=>"requires",name=>name};
                if let Some(value)=write{self.put(this,key,value)?;}
                self.field(this,key)
            }
            _=>return Ok(None),
        }))
    }
}
