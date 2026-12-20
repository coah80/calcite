use super::PRIMITIVES;

pub(super) type Signature=(&'static str,String,u16);

use super::super::tick_data;
use crate::vm::{Data,Execution,Member,Result,Value};

pub(in crate::java) fn fields(class:&str)->&'static [(&'static str,&'static str,u16)]{
    match class{
        "com/mojang/authlib/minecraft/client/MinecraftClient" => &[("LOGGER", "Lorg/slf4j/Logger;", 26)],
        "net/minecraft/world/entity/Entity" => &[("bukkitEntity", "Lorg/bukkit/craftbukkit/entity/CraftEntity;", 2)],
        "org/bukkit/plugin/PluginDescriptionFile"=>&[("permissions","Ljava/util/List;",2)],
        crate::java::vectors::VECTOR=>&[("x","F",1),("y","F",1),("z","F",1)],
        crate::java::vectors::QUATERNION=>&[("x","F",1),("y","F",1),("z","F",1),("w","F",1)],
        crate::java::vectors::DOUBLE_VECTOR=>&[("x","D",1),("y","D",1),("z","D",1)],
        crate::api::JAVA_PLUGIN=>&[("description","Lorg/bukkit/plugin/PluginDescriptionFile;",2)],
        "java/util/Collections$UnmodifiableCollection"=>&[("c","Ljava/util/Collection;",16)],
        "org/bukkit/inventory/SmithingRecipe"=>&[
            ("result","Lorg/bukkit/inventory/ItemStack;",18),
            ("base","Lorg/bukkit/inventory/RecipeChoice;",18),
            ("addition","Lorg/bukkit/inventory/RecipeChoice;",18),
            ("template","Lorg/bukkit/inventory/RecipeChoice;",18)],
        "java/lang/reflect/AccessibleObject"=>&[("override","Z",0)],
        "java/lang/reflect/Field"=>&[("modifiers","I",2)],
        "io/papermc/paper/connection/PaperCommonConnection"=>&[("packetListener","Lnet/minecraft/server/network/ServerCommonPacketListenerImpl;",20)],
        "org/bukkit/plugin/RegisteredListener"=>&[("executor","Lorg/bukkit/plugin/EventExecutor;",18)],
        "org/bukkit/craftbukkit/scoreboard/CraftCriteria"=>&[("DEFAULTS","Ljava/util/Map;",26)],
        "net/minecraft/commands/Commands"=>&[("parseBox","Lnet/minecraft/commands/ParseBox;",18)],
        "net/minecraft/commands/ParseBox$Result"=>&[("parseResults","Lcom/mojang/brigadier/ParseResults;",17)],
        "org/bukkit/plugin/java/PluginClassLoader"=>&[("dataFolder","Ljava/io/File;",18),("description","Lorg/bukkit/plugin/PluginDescriptionFile;",18)],
        "org/bukkit/craftbukkit/map/RenderData"=>&[("cursors","Ljava/util/ArrayList;",17)],
        "org/bukkit/inventory/EquipmentSlotGroup"=>&[("ANY","Lorg/bukkit/inventory/EquipmentSlotGroup;",25)],
        "org/bukkit/inventory/SmithingTransformRecipe"=>&[("template","Lorg/bukkit/inventory/RecipeChoice;",18)],
        "io/papermc/paper/threadedregions/scheduler/FoliaGlobalRegionScheduler"=>&[("tasksByDeadline","Lit/unimi/dsi/fastutil/longs/Long2ObjectOpenHashMap;",18)],
        "net/minecraft/server/ServerFunctionLibrary"=>&[("dispatcher","Lcom/mojang/brigadier/CommandDispatcher;",18)],
        "com/velocitypowered/proxy/protocol/netty/MinecraftDecoder"=>&[("state","Lcom/velocitypowered/proxy/protocol/StateRegistry;",2)],
        "com/velocitypowered/proxy/VelocityServer"=>&[("cm","Lcom/velocitypowered/proxy/network/ConnectionManager;",18)],
        "com/velocitypowered/proxy/network/ServerChannelInitializerHolder"=>&[("initializer","Lio/netty/channel/ChannelInitializer;",2)],
        "com/velocitypowered/proxy/protocol/StateRegistry"=>&[
            ("clientbound","Lcom/velocitypowered/proxy/protocol/StateRegistry$PacketRegistry;",18),
            ("serverbound","Lcom/velocitypowered/proxy/protocol/StateRegistry$PacketRegistry;",18)],
        "com/velocitypowered/proxy/protocol/StateRegistry$PacketRegistry"=>&[
            ("versions","Ljava/util/Map;",18),
            ("direction","Lcom/velocitypowered/proxy/protocol/ProtocolUtils$Direction;",18),
            ("fallback","Z",2)],
        "com/velocitypowered/proxy/protocol/StateRegistry$PacketRegistry$ProtocolRegistry"=>&[
            ("packetClassToId","Lit/unimi/dsi/fastutil/objects/Object2IntMap;",18),
            ("packetIdToSupplier","Lio/netty/util/collection/IntObjectMap;",18),
            ("version","Lcom/velocitypowered/api/network/ProtocolVersion;",17)],
        "com/velocitypowered/proxy/network/ConnectionManager"=>&[
            ("bossGroup","Lio/netty/channel/IoEventLoopGroup;",18),
            ("transportType","Lcom/velocitypowered/proxy/network/TransportType;",18)],
        "com/velocitypowered/proxy/network/TransportType"=>&[("datagramChannelFactory","Lio/netty/channel/ChannelFactory;",18)],
        "com/velocitypowered/proxy/connection/client/ConnectedPlayer"=>&[
            ("connectionInFlight","Lcom/velocitypowered/proxy/connection/backend/VelocityServerConnection;",2),
            ("tabList","Lcom/velocitypowered/proxy/tablist/InternalTabList;",18)],
        "com/velocitypowered/proxy/connection/client/HandshakeSessionHandler"=>&[("connection","Lcom/velocitypowered/proxy/connection/MinecraftConnection;",18)],
        "com/velocitypowered/proxy/connection/client/AuthSessionHandler"=>&[
            ("mcConnection","Lcom/velocitypowered/proxy/connection/MinecraftConnection;",18),
            ("connectedPlayer","Lcom/velocitypowered/proxy/connection/client/ConnectedPlayer;",2)],
        "com/velocitypowered/proxy/connection/client/ClientPlaySessionHandler"=>&[("spawned","Z",2)],
        "com/velocitypowered/proxy/event/VelocityEventManager"=>&[("handlersByType","Lcom/google/common/collect/ListMultimap;",18)],
        "com/velocitypowered/proxy/event/VelocityEventManager$HandlerRegistration"=>&[("plugin","Lcom/velocitypowered/api/plugin/PluginContainer;",16)],
        "com/velocitypowered/proxy/event/VelocityEventManager$ContinuationTask"=>&[("future","Ljava/util/concurrent/CompletableFuture;",18)],
        "com/velocitypowered/proxy/connection/backend/BackendPlaySessionHandler"|"com/velocitypowered/proxy/connection/backend/ConfigSessionHandler"=>&[("serverConn","Lcom/velocitypowered/proxy/connection/backend/VelocityServerConnection;",18)],
        "com/velocitypowered/proxy/tablist/KeyedVelocityTabList"=>&[("entries","Ljava/util/Map;",20)],
        "com/velocitypowered/proxy/tablist/VelocityTabList"=>&[("entries","Ljava/util/Map;",18)],
        "com/velocitypowered/proxy/connection/backend/VelocityServerConnection"=>&[("registeredServer","Lcom/velocitypowered/proxy/server/VelocityRegisteredServer;",18)],
        "java/lang/Thread"=>&[("threadLocalRandomProbe","I",2),("contextClassLoader","Ljava/lang/ClassLoader;",2)],
        "sun/misc/Unsafe"=>&[("theInternalUnsafe","Ljdk/internal/misc/Unsafe;",26)],
        "org/bukkit/craftbukkit/map/CraftMapView"=>&[("worldMap","Lnet/minecraft/world/level/saveddata/maps/MapItemSavedData;",18)],
        "net/minecraft/world/entity/EntityType"=>&[("MARKER","Lnet/minecraft/world/entity/EntityType;",25)],
        "org/bukkit/Material"=>&[("BY_NAME","Ljava/util/Map;",26)],
        crate::api::MINECRAFT_SERVER=>tick_data::FIELDS,
        "org/bukkit/configuration/file/YamlConfiguration"=>&[("yamlOptions","Lorg/yaml/snakeyaml/DumperOptions;",18)],
        "org/bukkit/permissions/PermissionAttachment"=>&[("permissions","Ljava/util/Map;",18)],
        "com/mojang/brigadier/context/CommandContext"=>&[("arguments","Ljava/util/Map;",18)],
        _=>&[]
    }
}

impl Execution<'_>{
    pub(in crate::java) fn default_criteria(&mut self)->Result<Value>{
        let class=self.vm.heap.class_object(0,"org/bukkit/craftbukkit/scoreboard/CraftCriteria")?;
        if let Some(map)=self.object(class)?.get("DEFAULTS"){return Ok(map);}
        let mut entries=Vec::new();
        let mut add=|name:&str|->Result<()>{
            let criterion=self.static_field(Member::new("org/bukkit/scoreboard/Criteria",name,"Lorg/bukkit/scoreboard/Criteria;"),None)?;
            let key=self.string(self.text(criterion)?.to_owned())?;
            entries.push((key,criterion));
            Ok(())
        };
        for name in ["DUMMY","TRIGGER","DEATH_COUNT","PLAYER_KILL_COUNT","TOTAL_KILL_COUNT","HEALTH","FOOD","AIR","ARMOR","XP","LEVEL"]{add(name)?;}
        for color in ["BLACK","DARK_BLUE","DARK_GREEN","DARK_AQUA","DARK_RED","DARK_PURPLE","GOLD","GRAY","DARK_GRAY","BLUE","GREEN","AQUA","RED","LIGHT_PURPLE","YELLOW","WHITE"]{
            add(&format!("TEAM_KILL_{color}"))?;
            add(&format!("KILLED_BY_TEAM_{color}"))?;
        }
        let map=self.allocate("java/util/LinkedHashMap",Data::Map(entries))?;
        self.put(map,"immutable",true.into())?;
        self.put(class,"DEFAULTS",map)?;
        Ok(map)
    }

    pub(in crate::java) fn material_by_name(&mut self)->Result<Value>{
        let class=self.vm.heap.class_object(self.owner,"org/bukkit/Material")?;
        let cached=self.field(class,"BY_NAME");
        if cached!=Value::Null{return Ok(cached);}
        let values=self.virtual_call(class,"getEnumConstants","()[Ljava/lang/Object;",&[])?;
        let mut entries=Vec::new();
        for material in self.vm.heap.values(values)?.into_owned(){
            let name=self.virtual_call(material,"name","()Ljava/lang/String;",&[])?;
            entries.push((name,material));
        }
        let map=self.allocate("java/util/HashMap",Data::Map(entries))?;
        self.put(class,"BY_NAME",map)?;
        Ok(map)
    }

    pub(in crate::java) fn catalog_field(&mut self,m:Member<'_>,this:Value,write:Option<Value>)->Result<Option<Value>>{
        if !fields(m.class).iter().any(|entry|entry.0==m.name)
            ||crate::api::internals::fields(m.class).iter().any(|entry|entry.0==m.name){return Ok(None);}
        self.object(this)?;
        if m.class=="java/util/Collections$UnmodifiableCollection"{
            if let Some(value)=write{self.put(this,"collectionSource",value)?;}
            return Ok(Some(self.field(this,"collectionSource")));
        }
        if m.name=="initializer"{return self.velocity_initializer(this,write).map(Some);}
        if write.is_none()&&let Some(value)=self.velocity_event_field(m,this)?{return Ok(Some(value));}
        if m.name=="override"{
            if let Some(value)=write{self.put(this,"accessible",value.truth().into())?;}
            return Ok(Some(self.field(this,"accessible").truth().into()));
        }
        if m.name=="contextClassLoader"{
            if let Some(value)=write{
                self.virtual_call(this,"setContextClassLoader","(Ljava/lang/ClassLoader;)V",&[value])?;
                return Ok(Some(value));
            }
            return self.virtual_call(this,"getContextClassLoader","()Ljava/lang/ClassLoader;",&[]).map(Some);
        }
        if let Some(value)=write{self.put(this,m.name,value)?;return Ok(Some(value));}
        let existing=self.field(this,m.name);
        if existing!=Value::Null{return Ok(Some(existing));}
        let value=match m.name{
            "fuelValues"=>self.named("net/minecraft/world/level/block/entity/FuelValues","server")?,
            "base"=>self.virtual_call(this,"getBase","()Lorg/bukkit/inventory/RecipeChoice;",&[])?,
            "addition"=>self.virtual_call(this,"getAddition","()Lorg/bukkit/inventory/RecipeChoice;",&[])?,
            "dataFolder"=>{
                let owner=self.object(this)?.owner;
                let path=self.vm.plugins[owner].data_dir.to_string_lossy().into_owned();
                let folder=self.vm.heap.allocate(owner,"java/io/File",Data::Text(path))?;
                self.put(this,"dataFolder",folder)?;
                folder
            }
            "threadLocalRandomProbe"=>Value::Int(0),
            "worldMap"=>self.new_object("net/minecraft/world/level/saveddata/maps/MapItemSavedData")?,
            "yamlOptions"=>self.new_object("org/yaml/snakeyaml/DumperOptions")?,
            "permissions" if m.class=="org/bukkit/plugin/PluginDescriptionFile"=>self.virtual_call(this,"getPermissions","()Ljava/util/List;",&[])?,
            "description"=>{
                let plugin=self.vm.plugins[self.object(this)?.owner].instance;
                self.virtual_call(plugin,"getDescription","()Lorg/bukkit/plugin/PluginDescriptionFile;",&[])?
            }
            "cursors"=>self.list(Vec::new())?,
            "tasksByDeadline"=>self.allocate("it/unimi/dsi/fastutil/longs/Long2ObjectOpenHashMap",Data::Map(Vec::new()))?,
            "template"=>self.virtual_call(this,"getTemplate","()Lorg/bukkit/inventory/RecipeChoice;",&[])?,
            "state"=>self.static_field(Member::new("com/velocitypowered/proxy/protocol/StateRegistry","HANDSHAKE","Lcom/velocitypowered/proxy/protocol/StateRegistry;"),None)?,
            "dispatcher"=>self.new_object("com/mojang/brigadier/CommandDispatcher")?,
            "parseBox"=>{
                let parser=self.new_object("net/minecraft/commands/ParseBox")?;
                self.put(parser,"commands",this)?;
                parser
            }
            "cm"=>self.new_object("com/velocitypowered/proxy/network/ConnectionManager")?,
            "tabList"=>self.virtual_call(this,"getTabList","()Lcom/velocitypowered/api/proxy/player/TabList;",&[])?,
            "spawned"=>false.into(),
            "permissions"=>{
                let map=self.virtual_call(this,"getPermissions","()Ljava/util/Map;",&[])?;
                self.put(map,"permissionAttachment",this)?;
                map
            }
            "arguments"=>{
                let mut entries=Vec::new();
                for (key,value) in self.object(this)?.fields.clone(){
                    if let Some(name)=key.strip_prefix("arg."){
                        let arg=self.new_object("com/mojang/brigadier/context/ParsedArgument")?;
                        self.put(arg,"result",value)?;
                        self.put(arg,"range",self.field(this,"range"))?;
                        entries.push((self.string(name)?,arg));
                    }
                }
                self.allocate("java/util/LinkedHashMap",Data::Map(entries))?
            }
            _ if m.class==crate::api::MINECRAFT_SERVER=>self.named(tick_data::DATA,m.name)?,
            _=>return Ok(Some(Value::Null)),
        };
        self.put(this,m.name,value)?;
        Ok(Some(value))
    }
}

const PLUGIN_METHODS:&[(&str,&str,u16)]=&[
    ("getName","()Ljava/lang/String;",17),
    ("getDataFolder","()Ljava/io/File;",17),
    ("getFile","()Ljava/io/File;",20),
    ("getServer","()Lorg/bukkit/Server;",17),
    ("isEnabled","()Z",17),
    ("setEnabled","(Z)V",20),
    ("isNaggable","()Z",17),
    ("setNaggable","(Z)V",17),
    ("getDescription","()Lorg/bukkit/plugin/PluginDescriptionFile;",17),
    ("getPluginMeta","()Lio/papermc/paper/plugin/configuration/PluginMeta;",17),
    ("getPluginLoader","()Lorg/bukkit/plugin/PluginLoader;",17),
    ("getClassLoader","()Ljava/lang/ClassLoader;",20),
    ("getConfig","()Lorg/bukkit/configuration/file/FileConfiguration;",1),
    ("reloadConfig","()V",1),
    ("saveConfig","()V",1),
    ("saveDefaultConfig","()V",1),
    ("saveResource","(Ljava/lang/String;Z)V",1),
    ("getResource","(Ljava/lang/String;)Ljava/io/InputStream;",1),
    ("getTextResource","(Ljava/lang/String;)Ljava/io/Reader;",20),
    ("getCommand","(Ljava/lang/String;)Lorg/bukkit/command/PluginCommand;",1),
    ("getLogger","()Ljava/util/logging/Logger;",17),
    ("getSLF4JLogger","()Lorg/slf4j/Logger;",1),
    ("getComponentLogger","()Lnet/kyori/adventure/text/logger/slf4j/ComponentLogger;",1),
    ("getLifecycleManager","()Lio/papermc/paper/plugin/lifecycle/event/LifecycleEventManager;",17),
    ("onLoad","()V",1),
    ("onEnable","()V",1),
    ("onDisable","()V",1),
];

pub(crate) fn methods(class:&str)->Vec<Signature>{
    let mut entries=Vec::new();
    let mut add=|name,desc:&str,flags|entries.push((name,desc.to_owned(),flags));
    match class{
        "org/bukkit/craftbukkit/CraftServer"=>add("getHandle","()Lnet/minecraft/server/dedicated/DedicatedPlayerList;",1),
        crate::api::JAVA_PLUGIN=>for &(name,desc,flags) in PLUGIN_METHODS{add(name,desc,flags);},
        crate::api::MINECRAFT_SERVER=>{
            add("getServer","()Lnet/minecraft/server/MinecraftServer;",9);
            add("getServerConnection","()Lnet/minecraft/server/network/ServerConnectionListener;",1);
        }
        "java/lang/Enum"=>add("name","()Ljava/lang/String;",17),
        crate::java::vectors::VECTOR=>{
            add("<init>","()V",1);
            add("<init>","(FFF)V",1);
        }
        crate::java::vectors::QUATERNION=>{
            add("<init>","()V",1);
            add("<init>","(FFFF)V",1);
        }
        crate::api::transformation::BUKKIT=>{
            add("<init>","(Lorg/joml/Vector3f;Lorg/joml/Quaternionf;Lorg/joml/Vector3f;Lorg/joml/Quaternionf;)V",1);
            add("<init>","(Lorg/joml/Vector3f;Lorg/joml/AxisAngle4f;Lorg/joml/Vector3f;Lorg/joml/AxisAngle4f;)V",1);
            add("getTranslation","()Lorg/joml/Vector3f;",1);
            add("getLeftRotation","()Lorg/joml/Quaternionf;",1);
            add("getScale","()Lorg/joml/Vector3f;",1);
            add("getRightRotation","()Lorg/joml/Quaternionf;",1);
        }
        "org/bukkit/inventory/ShapedRecipe"|"org/bukkit/inventory/ShapelessRecipe"=>{
            add("<init>","(Lorg/bukkit/NamespacedKey;Lorg/bukkit/inventory/ItemStack;)V",1);
            add("<init>","(Lorg/bukkit/inventory/ItemStack;)V",1);
        }
        "org/sqlite/SQLiteDataSource"=>{
            add("<init>","()V",1);
            add("setUrl","(Ljava/lang/String;)V",1);
            add("getUrl","()Ljava/lang/String;",1);
        }
        "net/minecraft/world/entity/Marker"=>add("<init>","(Lnet/minecraft/world/entity/EntityType;Lnet/minecraft/world/level/Level;)V",1),
        "org/bukkit/attribute/AttributeModifier"=>add("<init>","(Lorg/bukkit/NamespacedKey;DLorg/bukkit/attribute/AttributeModifier$Operation;Lorg/bukkit/inventory/EquipmentSlotGroup;)V",1),
        "org/bukkit/entity/Cow"=>add("getVariant","()Lorg/bukkit/entity/Cow$Variant;",1025),
        "org/bukkit/craftbukkit/inventory/CraftMetaItem"=>add("equalsCommon","(Lorg/bukkit/craftbukkit/inventory/CraftMetaItem;)Z",0),
        "org/bukkit/craftbukkit/inventory/CraftMetaSkull"|"org/bukkit/inventory/meta/SkullMeta"=>add("setProfile","(Lcom/mojang/authlib/GameProfile;)V",1),
        "java/util/HashMap"|"java/util/LinkedHashMap"|"java/util/TreeMap"|"java/util/ArrayList"|"java/util/LinkedList"
        |"java/util/HashSet"|"java/util/LinkedHashSet"|"java/util/TreeSet"=>add("<init>","()V",1),
        "jdk/internal/misc/Unsafe"|"sun/misc/Unsafe"=>{
            add("allocateInstance","(Ljava/lang/Class;)Ljava/lang/Object;",1);
            for method in ["getObject","getObjectVolatile"]{add(method,"(Ljava/lang/Object;J)Ljava/lang/Object;",1);}
            for method in ["putObject","putObjectVolatile"]{add(method,"(Ljava/lang/Object;JLjava/lang/Object;)V",1);}
            add("objectFieldOffset","(Ljava/lang/reflect/Field;)J",1);
            add("staticFieldOffset","(Ljava/lang/reflect/Field;)J",1);
            add("staticFieldBase","(Ljava/lang/reflect/Field;)Ljava/lang/Object;",1);
        }
        "org/bukkit/craftbukkit/map/CraftMapView"=>add("isContextual","()Z",2),
        "java/lang/Thread"=>add("dumpStack","()V",9),
        "java/util/ServiceLoader"=>{
            add("load","(Ljava/lang/Class;Ljava/lang/ClassLoader;)Ljava/util/ServiceLoader;",9);
            add("load","(Ljava/lang/Class;)Ljava/util/ServiceLoader;",9);
        }
        "org/bukkit/Material"=>add("isItem","()Z",1),
        "org/bukkit/craftbukkit/util/CraftChatMessage"=>add("fromString","(Ljava/lang/String;)[Lnet/minecraft/network/chat/Component;",9),
        "com/destroystokyo/paper/event/server/AsyncTabCompleteEvent"|"org/bukkit/event/server/TabCompleteEvent"=>{
            add("getSender","()Lorg/bukkit/command/CommandSender;",1);
            add("getBuffer","()Ljava/lang/String;",1);
            add("isCommand","()Z",1);
            add("getLocation","()Lorg/bukkit/Location;",1);
            add("getCompletions","()Ljava/util/List;",1);
            add("setCompletions","(Ljava/util/List;)V",1);
            if class.ends_with("/AsyncTabCompleteEvent"){
                add("completions","()Ljava/util/List;",1);
                add("completions","(Ljava/util/List;)V",1);
                add("isHandled","()Z",1);
                add("setHandled","(Z)V",1);
            }
        }
        "com/destroystokyo/paper/event/server/AsyncTabCompleteEvent$Completion"=>{
            add("completion","(Ljava/lang/String;Lnet/kyori/adventure/text/Component;)Lcom/destroystokyo/paper/event/server/AsyncTabCompleteEvent$Completion;",9);
            add("completion","(Ljava/lang/String;)Lcom/destroystokyo/paper/event/server/AsyncTabCompleteEvent$Completion;",9);
            add("suggestion","()Ljava/lang/String;",1);
            add("tooltip","()Lnet/kyori/adventure/text/Component;",1);
        }
        "net/kyori/adventure/text/Component"=>add("text","(Ljava/lang/String;)Lnet/kyori/adventure/text/TextComponent;",9),
        "org/bukkit/event/server/ServerCommandEvent"|"org/bukkit/event/server/RemoteServerCommandEvent"
        |"com/destroystokyo/paper/event/brigadier/CommandRegisteredEvent"=>add("getSender","()Lorg/bukkit/command/CommandSender;",1),
        "org/bukkit/event/player/PlayerFishEvent"=>add("getHook","()Lorg/bukkit/entity/FishHook;",1),
        "com/velocitypowered/proxy/protocol/netty/MinecraftCompressorAndLengthEncoder"=>{
            add("encode","(Lio/netty/channel/ChannelHandlerContext;Lio/netty/buffer/ByteBuf;Lio/netty/buffer/ByteBuf;)V",4);
            add("allocateBuffer","(Lio/netty/channel/ChannelHandlerContext;Lio/netty/buffer/ByteBuf;Z)Lio/netty/buffer/ByteBuf;",4);
        }
        "org/spongepowered/api/event/network/ServerSideConnectionEvent$Auth"=>add("profile","()Lorg/spongepowered/api/profile/GameProfile;",1),
        "org/bukkit/inventory/meta/PotionMeta"=>add("setBasePotionType","(Lorg/bukkit/potion/PotionType;)V",1025),
        "org/bukkit/GameRule"=>add("getByName","(Ljava/lang/String;)Lorg/bukkit/GameRule;",9),
        "net/kyori/adventure/text/event/ClickEvent"=>add("clickEvent","(Lnet/kyori/adventure/text/event/ClickEvent$Action;Lnet/kyori/adventure/text/event/ClickEvent$Payload;)Lnet/kyori/adventure/text/event/ClickEvent;",9),
        "org/bukkit/plugin/SimplePluginManager"=>add("getEventListeners","(Ljava/lang/Class;)Lorg/bukkit/event/HandlerList;",2),
        "io/papermc/paper/adventure/PaperAdventure"=>add("asVanilla","(Lnet/kyori/adventure/text/Component;)Lnet/minecraft/network/chat/Component;",9),
        "net/minecraft/commands/ParseBox"=>add("parse","(Ljava/lang/String;Lnet/minecraft/commands/ParseContext;)Lnet/minecraft/commands/ParseBox$Result;",1),
        "net/minecraft/commands/ParseBox$Result"=>add("unpack","()Lcom/mojang/brigadier/context/ContextChain;",1),
        "net/minecraft/commands/ParseContext"=>add("of","(Lnet/minecraft/commands/CommandSourceStack;)Lnet/minecraft/commands/ParseContext;",9),
        "net/minecraft/server/network/ServerCommonPacketListenerImpl"
        | "net/minecraft/server/network/ServerGamePacketListenerImpl" => {
            add("send", "(Lnet/minecraft/network/protocol/Packet;)V", 1);
            if class.ends_with("/ServerGamePacketListenerImpl") { add("handleCommand", "(Ljava/lang/String;)V", 2); }
        }
        "org/bukkit/inventory/meta/Damageable" => {
            add("setDamage", "(I)V", 1025);
            add("getDamage", "()I", 1025);
            add("hasDamage", "()Z", 1025);
            add("hasMaxDamage", "()Z", 1025);
            add("getMaxDamage", "()I", 1025);
            add("setMaxDamage", "(Ljava/lang/Integer;)V", 1025);
        }
        "java/lang/invoke/MethodHandles$Lookup"=>{
            for name in ["findVarHandle","findStaticVarHandle"]{
                add(name,"(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/invoke/VarHandle;",1);
            }
        }
        "java/lang/invoke/VarHandle"=>{
            add("set","([Ljava/lang/Object;)V",0x191);
            add("get","([Ljava/lang/Object;)Ljava/lang/Object;",0x191);
        }
        "java/lang/Math"|"java/lang/StrictMath"=>{
            for (unary,binary) in [("(I)I","(II)I"),("(J)J","(JJ)J"),("(F)F","(FF)F"),("(D)D","(DD)D")]{
                add("abs",unary,9);
                add("min",binary,9);
                add("max",binary,9);
            }
            for name in ["sin","cos","tan","sqrt","floor","ceil","log","exp"]{add(name,"(D)D",9);}
            for name in ["pow","atan2"]{add(name,"(DD)D",9);}
            add("round","(F)I",9);
            add("round","(D)J",9);
        }
        "java/lang/Class"=>{
            for name in ["getMethod","getDeclaredMethod"]{
                add(name,"(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;",0x81);
            }
            for name in ["getField","getDeclaredField"]{add(name,"(Ljava/lang/String;)Ljava/lang/reflect/Field;",1);}
            for name in ["getMethods","getDeclaredMethods"]{add(name,"()[Ljava/lang/reflect/Method;",1);}
            for name in ["getFields","getDeclaredFields"]{add(name,"()[Ljava/lang/reflect/Field;",1);}
            add("getModule","()Ljava/lang/Module;",1);
            add("isRecord","()Z",1);
            add("getRecordComponents","()[Ljava/lang/reflect/RecordComponent;",1);
        }
        super::RECORD_COMPONENT=>{
            add("getType","()Ljava/lang/Class;",1);
            add("getName","()Ljava/lang/String;",1);
            add("getGenericType","()Ljava/lang/reflect/Type;",1);
            add("getAnnotatedType","()Ljava/lang/reflect/AnnotatedType;",1);
            add("getDeclaringRecord","()Ljava/lang/Class;",1);
            add("getAccessor","()Ljava/lang/reflect/Method;",1);
        }
        "net/minecraft/network/codec/IdDispatchCodec$Entry"=>{
            add("serializer","()Lnet/minecraft/network/codec/StreamCodec;",1);
            add("type","()Ljava/lang/Object;",1);
        }
        tick_data::DATA=>add("generateTickReport","(Lca/spottedleaf/moonrise/common/time/TickTime;JJ)Lca/spottedleaf/moonrise/common/time/TickData$TickReportData;",1),
        tick_data::REPORT=>add("timePerTickData","()Lca/spottedleaf/moonrise/common/time/TickData$SegmentedAverage;",1),
        tick_data::AVERAGE=>add("rawData","()[J",1),
        _=>{}
    }
    if class == super::super::variables::MEMORY {
        add("allocateInstance", "(Ljava/lang/Class;)Ljava/lang/Object;", 257);
    }
    if class == "com/google/common/cache/CacheBuilder" {
        add("build", "()Lcom/google/common/cache/Cache;", 1);
        add("build", "(Lcom/google/common/cache/CacheLoader;)Lcom/google/common/cache/LoadingCache;", 1);
    }
    if matches!(class, "com/google/common/cache/Cache" | "com/google/common/cache/LoadingCache") {
        add("asMap", "()Ljava/util/concurrent/ConcurrentMap;", 1025);
    }
    if class == crate::api::registry::game::CRAFT_SPAWN_CATEGORY {
        add("toBukkit", "(Lnet/minecraft/world/entity/MobCategory;)Lorg/bukkit/entity/SpawnCategory;", 9);
        add("toNMS", "(Lorg/bukkit/entity/SpawnCategory;)Lnet/minecraft/world/entity/MobCategory;", 9);
    }
    if class == "org/bukkit/entity/Projectile" {
        add("getShooter", "()Lorg/bukkit/projectiles/ProjectileSource;", 1025);
        add("setShooter", "(Lorg/bukkit/projectiles/ProjectileSource;)V", 1025);
        add("getOwnerUniqueId", "()Ljava/util/UUID;", 1025);
        for name in ["doesBounce", "hasLeftShooter", "hasBeenShot"] {
            add(name, "()Z", 1025);
        }
        for name in ["setBounce", "setHasLeftShooter", "setHasBeenShot"] {
            add(name, "(Z)V", 1025);
        }
    }
    if crate::api::has_event_handlers(class){
        add("getHandlerList","()Lorg/bukkit/event/HandlerList;",9);
        add("getHandlers","()Lorg/bukkit/event/HandlerList;",1);
    }
    if crate::api::config::configuration_class(class){
        add("getKeys","(Z)Ljava/util/Set;",1);
        add("getValues","(Z)Ljava/util/Map;",1);
        add("getConfigurationSection","(Ljava/lang/String;)Lorg/bukkit/configuration/ConfigurationSection;",1);
        add("get","(Ljava/lang/String;)Ljava/lang/Object;",1);
        add("get","(Ljava/lang/String;Ljava/lang/Object;)Ljava/lang/Object;",1);
        add("set","(Ljava/lang/String;Ljava/lang/Object;)V",1);
        for name in ["isSet","contains","isString","isBoolean","isInt","isLong","isDouble","isList","isConfigurationSection"]{
            add(name,"(Ljava/lang/String;)Z",1);
        }
        for (name,ty) in [("getString","Ljava/lang/String;"),("getBoolean","Z"),("getInt","I"),("getLong","J"),("getDouble","D")]{
            add(name,&format!("(Ljava/lang/String;){ty}"),1);
            add(name,&format!("(Ljava/lang/String;{ty}){ty}"),1);
        }
        for name in ["getList","getStringList","getIntegerList","getDoubleList","getBooleanList","getLongList","getMapList"]{
            add(name,"(Ljava/lang/String;)Ljava/util/List;",1);
        }
    }
    if crate::api::features::holder(class){
        add("isEnabled","(Lio/papermc/paper/world/flag/FeatureDependant;)Z",1);
        add("getFeatureFlags","()Ljava/util/Set;",1025);
    }
    if crate::api::features::dependent(class){
        add("requiredFeatures","()Ljava/util/Set;",1);
    }
    if crate::api::registry::entry_type(class)||matches!(class,"org/bukkit/Keyed"|crate::api::features::FLAG){
        add("getKey","()Lorg/bukkit/NamespacedKey;",1);
        add("key","()Lnet/kyori/adventure/key/Key;",1);
    }
    use crate::java::system_info as info;
    match class{
        "com/velocitypowered/proxy/connection/MinecraftConnection"=>add("getActiveSessionHandler","()Lcom/velocitypowered/proxy/connection/MinecraftSessionHandler;",1),
        info::SYSTEM|info::FFM=>{
            add("<init>","()V",1);
            add("getHardware","()Loshi/hardware/HardwareAbstractionLayer;",1);
            add("getOperatingSystem","()Loshi/software/os/OperatingSystem;",1);
        }
        info::HARDWARE=>add("getProcessor","()Loshi/hardware/CentralProcessor;",1025),
        info::CPU=>{
            add("getProcessorIdentifier","()Loshi/hardware/CentralProcessor$ProcessorIdentifier;",1025);
            add("getLogicalProcessorCount","()I",1025);
        }
        info::IDENTIFIER=>{
            add("getName","()Ljava/lang/String;",1);
            add("getVendor","()Ljava/lang/String;",1);
            add("isCpu64bit","()Z",1);
        }
        info::OS=>{
            add("getVersionInfo","()Loshi/software/os/OperatingSystem$OSVersionInfo;",1025);
            add("getFamily","()Ljava/lang/String;",1025);
        }
        info::VERSION=>add("getVersion","()Ljava/lang/String;",1),
        crate::api::scheduler::TASK=>{
            add("getTaskId","()I",1025);
            add("getOwner","()Lorg/bukkit/plugin/Plugin;",1025);
            add("isSync","()Z",1025);
            add("isCancelled","()Z",1025);
            add("cancel","()V",1025);
        }
        "org/bukkit/craftbukkit/CraftRegistry"=>add("getMinecraftRegistry","()Lnet/minecraft/core/RegistryAccess$Frozen;",9),
        "org/bukkit/UnsafeValues"=>{
            add("nextEntityId","(Lorg/bukkit/World;)I",1025);
            add("nextEntityId","()I",1025);
            add("getDataVersion","()I",1025);
            add("getProtocolVersion","()I",1025);
            add("serializeItem","(Lorg/bukkit/inventory/ItemStack;)[B",1025);
            add("deserializeItem","([B)Lorg/bukkit/inventory/ItemStack;",1025);
        }
        "io/papermc/paper/network/ChannelInitializeListenerHolder"=>{
            add("addListener","(Lnet/kyori/adventure/key/Key;Lio/papermc/paper/network/ChannelInitializeListener;)V",9);
            add("removeListener","(Lnet/kyori/adventure/key/Key;)Lio/papermc/paper/network/ChannelInitializeListener;",9);
            add("hasListener","(Lnet/kyori/adventure/key/Key;)Z",9);
            add("getListeners","()Ljava/util/Map;",9);
        }
        "io/papermc/paper/network/ChannelInitializeListener"=>add("afterInitChannel","(Lio/netty/channel/Channel;)V",1025),
        "io/netty/channel/socket/nio/NioDatagramChannel"=>add("<init>","()V",1),
        "io/netty/channel/DefaultChannelPipeline"=>{
            add("<init>","(Lio/netty/channel/Channel;)V",4);
            add("destroy","()V",2);
        }
        "com/destroystokyo/paper/event/server/PaperServerListPingEvent"=>{
            for preview in ["","Z"]{
                add("<init>",&format!("(Lcom/destroystokyo/paper/network/StatusClient;Lnet/kyori/adventure/text/Component;{preview}IILjava/lang/String;ILorg/bukkit/util/CachedServerIcon;)V"),1);
            }
        }
        "io/papermc/paper/threadedregions/scheduler/GlobalRegionScheduler"
        | "io/papermc/paper/threadedregions/scheduler/FoliaGlobalRegionScheduler"
        | "io/papermc/paper/threadedregions/scheduler/RegionScheduler" => {
            let regions: &[(&str, u16)] = if class.ends_with("/GlobalRegionScheduler") {
                &[("", 1025)]
            } else if class.ends_with("/FoliaGlobalRegionScheduler") {
                &[("", 1)]
            } else {
                &[("Lorg/bukkit/World;II", 1025), ("Lorg/bukkit/Location;", 1)]
            };
            for &(region, flags) in regions {
                let params = format!("(Lorg/bukkit/plugin/Plugin;{region}");
                add("execute", &format!("{params}Ljava/lang/Runnable;)V"), flags);
                for (name, ticks) in [("run", ""), ("runDelayed", "J"), ("runAtFixedRate", "JJ")] {
                    add(name, &format!("{params}Ljava/util/function/Consumer;{ticks})Lio/papermc/paper/threadedregions/scheduler/ScheduledTask;"), flags);
                }
            }
        }
        "io/papermc/paper/ServerBuildInfo"=>{
            add("buildInfo","()Lio/papermc/paper/ServerBuildInfo;",9);
            add("brandName","()Ljava/lang/String;",1025);
            add("minecraftVersionId","()Ljava/lang/String;",1025);
        }
        "org/bukkit/configuration/file/YamlConfiguration"=>{
            add("getComments","(Ljava/lang/String;)Ljava/util/List;",1);
            add("setComments","(Ljava/lang/String;Ljava/util/List;)V",1);
        }
        "org/bukkit/Bukkit"|"org/bukkit/Server"|"org/bukkit/event/server/ServerListPingEvent"=>{
            let flags=match class{"org/bukkit/Bukkit"=>9,"org/bukkit/Server"=>1025,_=>1};
            if class!="org/bukkit/event/server/ServerListPingEvent" {
                add("getEntityFactory","()Lorg/bukkit/entity/EntityFactory;",flags);
                add("spigot","()Lorg/bukkit/Server$Spigot;",flags);
                add("getStructureManager","()Lorg/bukkit/structure/StructureManager;",flags);
                for (method,scheduler) in [
                    ("getGlobalRegionScheduler","GlobalRegionScheduler"),
                    ("getRegionScheduler","RegionScheduler"),
                    ("getAsyncScheduler","AsyncScheduler"),
                ]{
                    add(method,&format!("()Lio/papermc/paper/threadedregions/scheduler/{scheduler};"),flags);
                }
            }
            add("motd","()Lnet/kyori/adventure/text/Component;",flags);
            add("getMotd","()Ljava/lang/String;",flags);
        }
        "org/bukkit/block/data/BlockData"=>{
            add("getAsString","()Ljava/lang/String;",1025);
            add("getAsString","(Z)Ljava/lang/String;",1025);
        }
        "org/sqlite/JDBC"=>add("<init>","()V",1),
        "io/netty/buffer/Unpooled"=>{
            add("wrappedBuffer","([B)Lio/netty/buffer/ByteBuf;",9);
            for descriptor in ["()Lio/netty/buffer/ByteBuf;","(I)Lio/netty/buffer/ByteBuf;","(II)Lio/netty/buffer/ByteBuf;"]{
                add("buffer",descriptor,9);
            }
        }
        "io/netty/buffer/ByteBuf"=>{
            for name in ["readBytes","writeBytes"]{add(name,"([B)Lio/netty/buffer/ByteBuf;",1025);}
            add("readerIndex","()I",1025);
            add("readerIndex","(I)Lio/netty/buffer/ByteBuf;",1025);
            add("readableBytes","()I",1025);
            for name in ["writeByte","writeShort","writeShortLE","writeMedium","writeMediumLE","writeInt","writeIntLE","writeChar"]{
                add(name,"(I)Lio/netty/buffer/ByteBuf;",1025);
            }
            for name in ["writeLong","writeLongLE"]{add(name,"(J)Lio/netty/buffer/ByteBuf;",1025);}
        }
        "io/netty/channel/ChannelInitializer"=>add("initChannel","(Lio/netty/channel/Channel;)V",1028),
        "io/netty/handler/codec/ByteToMessageDecoder"=>add("decode","(Lio/netty/channel/ChannelHandlerContext;Lio/netty/buffer/ByteBuf;Ljava/util/List;)V",1028),
        "io/netty/handler/codec/MessageToByteEncoder"=>add("encode","(Lio/netty/channel/ChannelHandlerContext;Ljava/lang/Object;Lio/netty/buffer/ByteBuf;)V",1028),
        "io/netty/handler/codec/MessageToMessageDecoder"=>add("decode","(Lio/netty/channel/ChannelHandlerContext;Ljava/lang/Object;Ljava/util/List;)V",1028),
        "io/netty/handler/codec/MessageToMessageEncoder"=>add("encode","(Lio/netty/channel/ChannelHandlerContext;Ljava/lang/Object;Ljava/util/List;)V",1028),
        "java/lang/Throwable"=>{
            add("addSuppressed","(Ljava/lang/Throwable;)V",49);
            add("getSuppressed","()[Ljava/lang/Throwable;",49);
            add("getCause","()Ljava/lang/Throwable;",33);
            add("initCause","(Ljava/lang/Throwable;)Ljava/lang/Throwable;",33);
            add("getMessage","()Ljava/lang/String;",1);
            add("getLocalizedMessage","()Ljava/lang/String;",1);
            add("getStackTrace","()[Ljava/lang/StackTraceElement;",1);
            add("setStackTrace","([Ljava/lang/StackTraceElement;)V",1);
            add("printStackTrace","()V",1);
            add("printStackTrace","(Ljava/io/PrintStream;)V",1);
            add("printStackTrace","(Ljava/io/PrintWriter;)V",1);
        }
        "java/net/URLClassLoader"=>{
            add("addURL","(Ljava/net/URL;)V",4);
            add("getURLs","()[Ljava/net/URL;",1);
            add("<init>","([Ljava/net/URL;)V",1);
            add("<init>","([Ljava/net/URL;Ljava/lang/ClassLoader;)V",1);
        }
        crate::api::PLUGIN|crate::api::JAVA_PLUGIN=>{
            let flags=if class==crate::api::PLUGIN{1025}else{17};
            add("getLifecycleManager","()Lio/papermc/paper/plugin/lifecycle/event/LifecycleEventManager;",flags);
            add("getServer","()Lorg/bukkit/Server;",flags);
            add("getName","()Ljava/lang/String;",flags);
            add("isEnabled","()Z",flags);
            add("getDataFolder","()Ljava/io/File;",flags);
            add("getDescription","()Lorg/bukkit/plugin/PluginDescriptionFile;",flags);
            add("getPluginMeta","()Lio/papermc/paper/plugin/configuration/PluginMeta;",flags);
            add("getLogger","()Ljava/util/logging/Logger;",flags & !16);
            add("getComponentLogger","()Lnet/kyori/adventure/text/logger/slf4j/ComponentLogger;",flags & !16);
        }
        crate::api::brigadier::VANILLA_WRAPPER=>add("getListener","(Lorg/bukkit/command/CommandSender;)Lnet/minecraft/commands/CommandSourceStack;",9),
        crate::api::brigadier::NATIVE_SOURCE=>add("getBukkitSender","()Lorg/bukkit/command/CommandSender;",1),
        crate::api::brigadier::coordinates::BLOCK_ARG|crate::api::brigadier::coordinates::UUID_ARG=>add("<init>","()V",1),
        crate::api::brigadier::coordinates::FINE_ARG=>add("<init>","(Z)V",1),
        crate::api::brigadier::selectors::ENTITY=>{
            add("<init>","(ZZ)V",2);
            for name in ["entity","entities","player","players"]{add(name,"()Lnet/minecraft/commands/arguments/EntityArgument;",9);}
        }
        crate::api::commands::PLUGIN_COMMAND=>{
            add("<init>","(Ljava/lang/String;Lorg/bukkit/plugin/Plugin;)V",4);
            add("getPlugin","()Lorg/bukkit/plugin/Plugin;",1);
            add("getExecutor","()Lorg/bukkit/command/CommandExecutor;",1);
            add("setExecutor","(Lorg/bukkit/command/CommandExecutor;)V",1);
            add("setTabCompleter","(Lorg/bukkit/command/TabCompleter;)V",1);
            add("getTabCompleter","()Lorg/bukkit/command/TabCompleter;",1);
        }
        crate::api::commands::FORMATTED=>{
            add("<init>","(Ljava/lang/String;[Ljava/lang/String;)V",1);
            add("buildCommand","(Lorg/bukkit/command/CommandSender;Ljava/lang/String;[Ljava/lang/String;)Ljava/lang/String;",2);
            add("execute","(Lorg/bukkit/command/CommandSender;Ljava/lang/String;[Ljava/lang/String;)Z",1);
        }
        "org/bukkit/command/CommandMap" | "org/bukkit/command/SimpleCommandMap"=>add("getKnownCommands","()Ljava/util/Map;",1),
        "org/bukkit/craftbukkit/CraftOfflinePlayer"=>add("<init>",
            "(Lorg/bukkit/craftbukkit/CraftServer;Lnet/minecraft/server/players/NameAndId;)V",0),
        "org/bukkit/craftbukkit/block/data/CraftBlockData"=>{
            add("getState","()Lnet/minecraft/world/level/block/state/BlockState;",1);
            for name in ["fromData","createData"]{
                add(name,"(Lnet/minecraft/world/level/block/state/BlockState;)Lorg/bukkit/craftbukkit/block/data/CraftBlockData;",9);
            }
        }
        "org/bukkit/Particle$DustOptions"=>add("<init>","(Lorg/bukkit/Color;F)V",1),
        "org/bukkit/craftbukkit/CraftParticle"=>{
            add("minecraftToBukkit","(Lnet/minecraft/core/particles/ParticleType;)Lorg/bukkit/Particle;",9);
            add("bukkitToMinecraft","(Lorg/bukkit/Particle;)Lnet/minecraft/core/particles/ParticleType;",9);
            add("createParticleParam","(Lorg/bukkit/Particle;Ljava/lang/Object;)Lnet/minecraft/core/particles/ParticleOptions;",9);
        }
        "org/bukkit/craftbukkit/CraftWorld"=>add("getHandle","()Lnet/minecraft/server/level/ServerLevel;",1),
        "org/bukkit/craftbukkit/entity/CraftPlayer"=>{
            add("refreshPlayer","()V",1);
            add("getHandle","()Lnet/minecraft/server/level/ServerPlayer;",1);
            add("getProfile","()Lcom/mojang/authlib/GameProfile;",1);
            add("addChannel","(Ljava/lang/String;)V",1);
            add("removeChannel","(Ljava/lang/String;)V",1);
        }
        "net/kyori/adventure/text/ComponentBuilder"=>add("build","()Lnet/kyori/adventure/text/BuildableComponent;",1025),
        "org/bukkit/craftbukkit/entity/CraftHumanEntity"=>add("getHandle","()Lnet/minecraft/world/entity/player/Player;",1),
        "org/bukkit/craftbukkit/entity/CraftLivingEntity"=>add("getHandle","()Lnet/minecraft/world/entity/LivingEntity;",1),
        "org/bukkit/craftbukkit/entity/CraftEntity"=>add("getHandle","()Lnet/minecraft/world/entity/Entity;",1),
        "java/lang/reflect/InvocationHandler"=>add("invokeDefault","(Ljava/lang/Object;Ljava/lang/reflect/Method;[Ljava/lang/Object;)Ljava/lang/Object;",0x89),
        "org/bukkit/entity/Player$Spigot"=>add("getLocale","()Ljava/lang/String;",1),
        "com/mojang/authlib/properties/PropertyMap"=>add("<init>","(Lcom/google/common/collect/Multimap;)V",1),
        "com/google/common/collect/Multimaps"=>add("forMap","(Ljava/util/Map;)Lcom/google/common/collect/SetMultimap;",9),
        "com/mojang/authlib/GameProfile"=>{
            add("name","()Ljava/lang/String;",1);
            add("id","()Ljava/util/UUID;",1);
            for name in ["properties","getProperties"]{add(name,"()Lcom/mojang/authlib/properties/PropertyMap;",1);}
            add("<init>","(Ljava/util/UUID;Ljava/lang/String;)V",1);
            add("<init>","(Ljava/util/UUID;Ljava/lang/String;Lcom/mojang/authlib/properties/PropertyMap;)V",1);
        }
        "com/mojang/authlib/properties/Property"=>{
            for field in ["name","value","signature","getValue"]{add(field,"()Ljava/lang/String;",1);}
            add("<init>","(Ljava/lang/String;Ljava/lang/String;)V",1);
            add("<init>","(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",1);
        }
        crate::api::codecs::VALUE_ENCODER|crate::api::codecs::VALUE_DECODER|crate::api::codecs::CODEC=>{
            if class!=crate::api::codecs::VALUE_DECODER{
                add("encodeStart","(Lcom/mojang/serialization/DynamicOps;Ljava/lang/Object;)Lcom/mojang/serialization/DataResult;",1);
                add("encode","(Ljava/lang/Object;Lcom/mojang/serialization/DynamicOps;Ljava/lang/Object;)Lcom/mojang/serialization/DataResult;",1025);
            }
            if class!=crate::api::codecs::VALUE_ENCODER{
                add("parse","(Lcom/mojang/serialization/DynamicOps;Ljava/lang/Object;)Lcom/mojang/serialization/DataResult;",1);
            }
        }
        crate::api::codecs::RESULT|crate::api::codecs::SUCCESS|crate::api::codecs::ERROR=>{
            if class==crate::api::codecs::SUCCESS{add("value","()Ljava/lang/Object;",1);}
            if class==crate::api::codecs::ERROR{add("message","()Ljava/lang/String;",1);}
            add("resultOrPartial","(Ljava/util/function/Consumer;)Ljava/util/Optional;",1);
            for method in ["result","error"]{add(method,"()Ljava/util/Optional;",1025);}
            for name in ["getOrThrow","getPartialOrThrow"]{
                add(name,"()Ljava/lang/Object;",1);
                add(name,"(Ljava/util/function/Function;)Ljava/lang/Object;",1025);
            }
            for name in ["isSuccess","isError"]{add(name,"()Z",1);}
        }
        crate::api::inventory::CRAFT_PDC=>{
            add("getRaw","()Ljava/util/Map;",1);
            add("toTagCompound","()Lnet/minecraft/nbt/CompoundTag;",1);
            add("putAll","(Lnet/minecraft/nbt/CompoundTag;)V",1);
        }
        crate::api::inventory::CRAFT_STACK=>{
            add("asNMSCopy","(Lorg/bukkit/inventory/ItemStack;)Lnet/minecraft/world/item/ItemStack;",9);
            for name in ["asBukkitCopy","asBukkitMirror"] {
                add(name,"(Lnet/minecraft/world/item/ItemStack;)Lorg/bukkit/inventory/ItemStack;",9);
            }
            add("asCraftCopy","(Lorg/bukkit/inventory/ItemStack;)Lorg/bukkit/craftbukkit/inventory/CraftItemStack;",9);
            add("asCraftMirror","(Lnet/minecraft/world/item/ItemStack;)Lorg/bukkit/craftbukkit/inventory/CraftItemStack;",9);
        }
        "org/bukkit/inventory/InventoryView"|"org/bukkit/craftbukkit/inventory/CraftInventoryView"=>{
            for name in ["getTopInventory","getBottomInventory"]{add(name,"()Lorg/bukkit/inventory/Inventory;",1);}
            add("getPlayer","()Lorg/bukkit/entity/HumanEntity;",1);
            add("getTitle","()Ljava/lang/String;",1);
            add("getType","()Lorg/bukkit/event/inventory/InventoryType;",1);
        }
        "org/bukkit/inventory/ItemStack"=>{
            add("setItemMeta","(Lorg/bukkit/inventory/meta/ItemMeta;)Z",1);
            add("serializeAsBytes","()[B",1);
            add("deserializeBytes","([B)Lorg/bukkit/inventory/ItemStack;",9);
        }
        "org/bukkit/inventory/meta/ItemMeta"=>{
            add("setItemModel","(Lorg/bukkit/NamespacedKey;)V",1025);
            add("getItemModel","()Lorg/bukkit/NamespacedKey;",1025);
            add("hasItemModel","()Z",1025);
            for name in ["displayName","customName","itemName"] {
                add(name,"()Lnet/kyori/adventure/text/Component;",1025);
                add(name,"(Lnet/kyori/adventure/text/Component;)V",1025);
            }
            add("lore","()Ljava/util/List;",1025);
            add("lore","(Ljava/util/List;)V",1025);
            add("isUnbreakable","()Z",1025);
            add("setUnbreakable","(Z)V",1025);
            add("getPersistentDataContainer","()Lorg/bukkit/persistence/PersistentDataContainer;",1025);
        }
        "io/netty/channel/ChannelPromise"=>{
            add("unvoid","()Lio/netty/channel/ChannelPromise;",1025);
            add("isVoid","()Z",1025);
        }
        "com/mojang/brigadier/context/CommandContext"=>{
            add("getNodes","()Ljava/util/List;",1);
            add("getArgument","(Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/Object;",1);
            add("getInput","()Ljava/lang/String;",1);
            add("getSource","()Ljava/lang/Object;",1);
            add("getCommand","()Lcom/mojang/brigadier/Command;",1);
            add("getChild","()Lcom/mojang/brigadier/context/CommandContext;",1);
            add("getLastChild","()Lcom/mojang/brigadier/context/CommandContext;",1);
        }
        "com/mojang/brigadier/context/ParsedCommandNode"=>{
            add("getNode","()Lcom/mojang/brigadier/tree/CommandNode;",1);
            add("getRange","()Lcom/mojang/brigadier/context/StringRange;",1);
        }
        "com/mojang/brigadier/context/StringRange"=>{
            for name in ["getStart","getEnd","getLength"]{add(name,"()I",1);}
            add("get","(Ljava/lang/String;)Ljava/lang/String;",1);
            add("isEmpty","()Z",1);
        }
        crate::api::brigadier::COMMAND=>add("removeCommand","(Ljava/lang/String;)V",1),
        "net/kyori/adventure/text/serializer/legacy/LegacyComponentSerializer"=>{
            add("toBuilder","()Lnet/kyori/adventure/text/serializer/legacy/LegacyComponentSerializer$Builder;",1025);
            for name in ["legacyAmpersand","legacySection"]{
                add(name,"()Lnet/kyori/adventure/text/serializer/legacy/LegacyComponentSerializer;",9);
            }
        }
        "net/kyori/adventure/text/serializer/gson/GsonComponentSerializer"=>{
            for name in ["gson","colorDownsamplingGson"]{
                add(name,"()Lnet/kyori/adventure/text/serializer/gson/GsonComponentSerializer;",9);
            }
        }
        "net/kyori/adventure/text/serializer/plain/PlainTextComponentSerializer"=>{
            add("plainText","()Lnet/kyori/adventure/text/serializer/plain/PlainTextComponentSerializer;",9);
        }
        "javax/net/ssl/SSLContext"=>{
            add("getInstance","(Ljava/lang/String;)Ljavax/net/ssl/SSLContext;",9);
            add("getInstance","(Ljava/lang/String;Ljava/security/Provider;)Ljavax/net/ssl/SSLContext;",9);
            add("getDefault","()Ljavax/net/ssl/SSLContext;",9);
            add("init","([Ljavax/net/ssl/KeyManager;[Ljavax/net/ssl/TrustManager;Ljava/security/SecureRandom;)V",17);
            add("getSocketFactory","()Ljavax/net/ssl/SSLSocketFactory;",17);
        }
        "javax/net/SocketFactory"|"javax/net/ssl/SSLSocketFactory"=>{
            add("getDefault","()Ljavax/net/SocketFactory;",9);
            for args in ["","Ljava/lang/String;I","Ljava/net/InetAddress;I","Ljava/lang/String;ILjava/net/InetAddress;I","Ljava/net/InetAddress;ILjava/net/InetAddress;I"]{
                add("createSocket",&format!("({args})Ljava/net/Socket;"),1);
            }
            if class=="javax/net/ssl/SSLSocketFactory"{
                add("createSocket","(Ljava/net/Socket;Ljava/lang/String;IZ)Ljava/net/Socket;",1025);
            }
        }
        "javax/net/ssl/SSLSocket"=>{
            add("getSSLParameters","()Ljavax/net/ssl/SSLParameters;",1);
            add("setSSLParameters","(Ljavax/net/ssl/SSLParameters;)V",1);
            add("getSupportedProtocols","()[Ljava/lang/String;",1025);
            add("getEnabledProtocols","()[Ljava/lang/String;",1025);
            add("setEnabledProtocols","([Ljava/lang/String;)V",1025);
            add("getSupportedCipherSuites","()[Ljava/lang/String;",1025);
            add("getEnabledCipherSuites","()[Ljava/lang/String;",1025);
            add("setEnabledCipherSuites","([Ljava/lang/String;)V",1025);
            add("getApplicationProtocol","()Ljava/lang/String;",1);
            add("getSession","()Ljavax/net/ssl/SSLSession;",1025);
            add("startHandshake","()V",1025);
        }
        "javax/net/ssl/SSLParameters"=>{
            add("<init>","()V",1);
            add("setEndpointIdentificationAlgorithm","(Ljava/lang/String;)V",1);
            add("getEndpointIdentificationAlgorithm","()Ljava/lang/String;",1);
            add("getApplicationProtocols","()[Ljava/lang/String;",1);
            add("setApplicationProtocols","([Ljava/lang/String;)V",1);
            add("getProtocols","()[Ljava/lang/String;",1);
            add("setProtocols","([Ljava/lang/String;)V",1);
            add("getCipherSuites","()[Ljava/lang/String;",1);
            add("setCipherSuites","([Ljava/lang/String;)V",1);
        }
        "javax/net/ssl/SSLSession"=>{
            add("getProtocol","()Ljava/lang/String;",1025);
            add("getCipherSuite","()Ljava/lang/String;",1025);
            add("getPeerCertificates","()[Ljava/security/cert/Certificate;",1025);
            add("getLocalCertificates","()[Ljava/security/cert/Certificate;",1025);
            add("getPeerHost","()Ljava/lang/String;",1025);
            add("getPeerPort","()I",1025);
            add("isValid","()Z",1025);
            add("getId","()[B",1025);
        }
        "java/security/cert/Certificate"|"java/security/cert/X509Certificate"=>{
            add("getType","()Ljava/lang/String;",17);
            add("getEncoded","()[B",1025);
            add("getPublicKey","()Ljava/security/PublicKey;",1025);
            add("verify","(Ljava/security/PublicKey;)V",1025);
            add("equals","(Ljava/lang/Object;)Z",1);
            add("hashCode","()I",1);
            if class=="java/security/cert/X509Certificate"{
                add("getSubjectAlternativeNames","()Ljava/util/Collection;",1);
                add("getSubjectX500Principal","()Ljavax/security/auth/x500/X500Principal;",1);
                add("getSubjectDN","()Ljava/security/Principal;",1025);
                add("getIssuerX500Principal","()Ljavax/security/auth/x500/X500Principal;",1);
                add("getIssuerDN","()Ljava/security/Principal;",1025);
            }
        }
        "javax/security/auth/x500/X500Principal"=>{
            add("<init>","(Ljava/lang/String;)V",1);
            add("getName","()Ljava/lang/String;",1);
            add("getName","(Ljava/lang/String;)Ljava/lang/String;",1);
            add("toString","()Ljava/lang/String;",1);
            add("equals","(Ljava/lang/Object;)Z",1);
            add("hashCode","()I",1);
        }
        "org/bukkit/World"=>{
            for name in ["getMinHeight","getMaxHeight"]{add(name,"()I",1025);}
            add("getGameRuleValue","(Ljava/lang/String;)Ljava/lang/String;",1025);
            add("getGameRuleValue","(Lorg/bukkit/GameRule;)Ljava/lang/Object;",1025);
            for params in ["Lorg/bukkit/Location;","Lorg/bukkit/Location;Z","II","IIZ"]{
                add("getChunkAtAsyncUrgently",&format!("({params})Ljava/util/concurrent/CompletableFuture;"),1);
            }
            for params in ["Lorg/bukkit/Location;","Lorg/bukkit/Location;Z","II","IIZ","IIZZ"]{
                add("getChunkAtAsync",&format!("({params})Ljava/util/concurrent/CompletableFuture;"),1);
            }
        }
        "org/bukkit/Server$Spigot"=>{
            for name in ["getConfig","getBukkitConfig","getSpigotConfig","getPaperConfig"]{
                add(name,"()Lorg/bukkit/configuration/file/YamlConfiguration;",1);
            }
        }
        "net/kyori/adventure/text/minimessage/MiniMessage"=>{
            add("miniMessage","()Lnet/kyori/adventure/text/minimessage/MiniMessage;",9);
            add("deserialize","(Ljava/lang/String;)Lnet/kyori/adventure/text/Component;",1025);
            add("serialize","(Lnet/kyori/adventure/text/Component;)Ljava/lang/String;",1025);
        }
        "org/bukkit/inventory/EntityEquipment"=>{
            add("getItem","(Lorg/bukkit/inventory/EquipmentSlot;)Lorg/bukkit/inventory/ItemStack;",1025);
            add("setItem","(Lorg/bukkit/inventory/EquipmentSlot;Lorg/bukkit/inventory/ItemStack;)V",1025);
        }
        "com/velocitypowered/proxy/protocol/StateRegistry"=>add("map","(ILcom/velocitypowered/api/network/ProtocolVersion;Z)Lcom/velocitypowered/proxy/protocol/StateRegistry$PacketMapping;",10),
        "com/velocitypowered/proxy/network/ServerChannelInitializerHolder"|"com/velocitypowered/proxy/network/BackendChannelInitializerHolder"=>{
            add("get","()Lio/netty/channel/ChannelInitializer;",1);
            add("set","(Lio/netty/channel/ChannelInitializer;)V",1);
        }
        "com/velocitypowered/proxy/connection/client/HandshakeSessionHandler"=>add("getStateForProtocol","(I)Lcom/velocitypowered/proxy/protocol/StateRegistry;",10),
        "com/velocitypowered/proxy/connection/client/ConnectedPlayer"=>add("<init>",concat!("(Lcom/velocitypowered/proxy/VelocityServer;Lcom/velocitypowered/api/util/GameProfile;",
            "Lcom/velocitypowered/proxy/connection/MinecraftConnection;Ljava/net/InetSocketAddress;Ljava/lang/String;Z",
            "Lcom/velocitypowered/api/network/HandshakeIntent;Lcom/velocitypowered/api/proxy/crypto/IdentifiedKey;)V"),0),
        "com/velocitypowered/proxy/event/VelocityEventManager"=>add("fire",concat!("(Ljava/util/concurrent/CompletableFuture;Ljava/lang/Object;IZ",
            "[Lcom/velocitypowered/proxy/event/VelocityEventManager$HandlerRegistration;)V"),2),
        "com/velocitypowered/proxy/protocol/StateRegistry$PacketRegistry"=>{
            add("getProtocolRegistry","(Lcom/velocitypowered/api/network/ProtocolVersion;)Lcom/velocitypowered/proxy/protocol/StateRegistry$PacketRegistry$ProtocolRegistry;",1);
            add("register","(Ljava/lang/Class;Ljava/util/function/Supplier;[Lcom/velocitypowered/proxy/protocol/StateRegistry$PacketMapping;)V",128);
        }
        "com/velocitypowered/proxy/protocol/StateRegistry$PacketMapping"=>add("<init>","(ILcom/velocitypowered/api/network/ProtocolVersion;Lcom/velocitypowered/api/network/ProtocolVersion;Z)V",0),
        "org/bukkit/inventory/meta/LeatherArmorMeta"|"org/bukkit/inventory/meta/MapMeta"|"org/bukkit/inventory/meta/ColorableArmorMeta"=>{
            add("getColor","()Lorg/bukkit/Color;",1025);
            add("setColor","(Lorg/bukkit/Color;)V",1025);
        }
        "com/destroystokyo/paper/event/entity/EntityAddToWorldEvent"=>add("getEntity","()Lorg/bukkit/entity/Entity;",1),
        "java/lang/Module"=>{
            add("addOpens","(Ljava/lang/String;Ljava/lang/Module;)Ljava/lang/Module;",1);
            add("addReads","(Ljava/lang/Module;)Ljava/lang/Module;",1);
            add("canRead","(Ljava/lang/Module;)Z",1);
        }
        "com/velocitypowered/proxy/protocol/packet/brigadier/ArgumentPropertyRegistry"=>add("register","(Lcom/velocitypowered/proxy/protocol/packet/brigadier/ArgumentIdentifier;Ljava/lang/Class;Lcom/velocitypowered/proxy/protocol/packet/brigadier/ArgumentPropertySerializer;)V",10),
        "net/md_5/bungee/protocol/packet/BossBar"=>{
            add("setTitle","([Lnet/md_5/bungee/api/chat/BaseComponent;)V",1);
            add("setTitle","(Ljava/lang/String;)V",1);
        }
        "org/bukkit/plugin/messaging/StandardMessenger"=>add("addToOutgoing","(Lorg/bukkit/plugin/Plugin;Ljava/lang/String;)V",2),
        "org/bukkit/entity/EntityFactory"=>add("createEntitySnapshot","(Ljava/lang/String;)Lorg/bukkit/entity/EntitySnapshot;",1025),
        "org/bukkit/entity/EntitySnapshot"=>{
            add("getAsString","()Ljava/lang/String;",1025);
            add("getEntityType","()Lorg/bukkit/entity/EntityType;",1025);
            add("createEntity","(Lorg/bukkit/Location;)Lorg/bukkit/entity/Entity;",1025);
        }
        "org/bukkit/entity/Player"|"org/bukkit/entity/Entity"=>{
            add("createSnapshot","()Lorg/bukkit/entity/EntitySnapshot;",1025);
            add("teleportAsync","(Lorg/bukkit/Location;Lorg/bukkit/event/player/PlayerTeleportEvent$TeleportCause;)Ljava/util/concurrent/CompletableFuture;",1);
            add("teleportAsync","(Lorg/bukkit/Location;)Ljava/util/concurrent/CompletableFuture;",1);
            if class=="org/bukkit/entity/Player"{
                add("getPlayerProfile","()Lcom/destroystokyo/paper/profile/PlayerProfile;",1025);
                add("setPlayerProfile","(Lcom/destroystokyo/paper/profile/PlayerProfile;)V",1025);
                add("getHealth","()D",1025);
                add("sendHealthUpdate","()V",1025);
                add("playSound","(Lorg/bukkit/Location;Lorg/bukkit/Sound;FF)V",1025);
                add("playSound","(Lorg/bukkit/Location;Ljava/lang/String;Lorg/bukkit/SoundCategory;FF)V",1025);
                add("getLocale","()Ljava/lang/String;",1025);
                add("spigot","()Lorg/bukkit/entity/Player$Spigot;",1025);
                add("spawnParticle","(Lorg/bukkit/Particle;DDDILjava/lang/Object;)V",1025);
                for op in ["hidePlayer","showPlayer"]{
                    add(op,"(Lorg/bukkit/plugin/Plugin;Lorg/bukkit/entity/Player;)V",1025);
                }
                add("locale","()Ljava/util/Locale;",1025);
            }
        }
        "java/lang/annotation/Retention"=>add("value","()Ljava/lang/annotation/RetentionPolicy;",1025),
        "java/lang/annotation/Target"=>add("value","()[Ljava/lang/annotation/ElementType;",1025),
        "java/lang/annotation/Repeatable"=>add("value","()Ljava/lang/Class;",1025),
        "java/lang/annotation/Annotation"=>{
            add("annotationType","()Ljava/lang/Class;",1025);
            add("toString","()Ljava/lang/String;",1025);
            add("hashCode","()I",1025);
            add("equals","(Ljava/lang/Object;)Z",1025);
        }
        super::super::gson::TYPES=>add("canonicalize","(Ljava/lang/reflect/Type;)Ljava/lang/reflect/Type;",9),
        "com/google/gson/Gson"=>{
            add("<init>","()V",1);
            for source in ["java/io/Reader","java/lang/String","com/google/gson/JsonElement"]{
                for target in ["java/lang/Class","java/lang/reflect/Type"]{
                    add("fromJson",&format!("(L{source};L{target};)Ljava/lang/Object;"),1);
                }
            }
        }
        "java/lang/Object"=>{
            add("<init>","()V",1);
            add("toString","()Ljava/lang/String;",1);
            add("getClass","()Ljava/lang/Class;",273);
            add("hashCode","()I",257);
            add("equals","(Ljava/lang/Object;)Z",1);
            add("clone","()Ljava/lang/Object;",260);
            add("notify","()V",273);
            add("notifyAll","()V",273);
            for args in ["","J","JI"]{add("wait",&format!("({args})V"),17);}
        }
        "java/lang/StringBuilder"|"java/lang/StringBuffer"=>{
            for arg in ["","I","Ljava/lang/String;","Ljava/lang/CharSequence;"]{add("<init>",&format!("({arg})V"),1);}
            add("toString","()Ljava/lang/String;",1);
            for arg in ["Ljava/lang/Object;","Ljava/lang/String;","Ljava/lang/StringBuffer;","Ljava/lang/CharSequence;",
                "Ljava/lang/CharSequence;II","[C","[CII","Z","C","I","J","F","D"]{
                add("append",&format!("({arg})L{class};"),1);
            }
            add("length","()I",1);
            add("charAt","(I)C",1);
            add("substring","(I)Ljava/lang/String;",1);
            add("substring","(II)Ljava/lang/String;",1);
            add("setLength","(I)V",1);
            add("reverse",&format!("()L{class};"),1);
        }
        "java/lang/Runnable"=>add("run","()V",1025),
        "java/util/concurrent/Callable"=>add("call","()Ljava/lang/Object;",1025),
        ty if let Some(kind)=ty.strip_prefix("java/util/function/")=>{
            if let Some((method,desc))=super::super::functions::abstract_method(kind){
                add(method,&desc,1025);
            }
        }
        "java/util/Arrays"=>{
            for arg in ["Z","B","C","S","I","J","F","D","Ljava/lang/Object;"]{
                add("toString",&format!("([{arg})Ljava/lang/String;"),9);
                add("hashCode",&format!("([{arg})I"),9);
                add("equals",&format!("([{arg}[{arg})Z"),9);
            }
            add("deepToString","([Ljava/lang/Object;)Ljava/lang/String;",9);
            add("deepHashCode","([Ljava/lang/Object;)I",9);
            add("deepEquals","([Ljava/lang/Object;[Ljava/lang/Object;)Z",9);
        }
        "java/lang/String"=>{
            for arg in ["","Ljava/lang/String;","[C","[CII","[B","[BII","[BLjava/nio/charset/Charset;"]{add("<init>",&format!("({arg})V"),1);}
            for arg in ["Ljava/lang/Object;","[C","[CII","Z","C","I","J","F","D"]{add("valueOf",&format!("({arg})Ljava/lang/String;"),9);}
            add("toString","()Ljava/lang/String;",1);
            add("length","()I",1);
            add("hashCode","()I",1);
            add("equals","(Ljava/lang/Object;)Z",1);
            add("equalsIgnoreCase","(Ljava/lang/String;)Z",1);
            add("isEmpty","()Z",1);
            add("charAt","(I)C",1);
            add("substring","(I)Ljava/lang/String;",1);
            add("substring","(II)Ljava/lang/String;",1);
            add("getBytes","(Ljava/nio/charset/Charset;)[B",1);
            add("getBytes","()[B",1);
        }
        _=>{
            if let Some(&(name,code,_))=PRIMITIVES.iter().find(|(_,_,wrapper)|class==*wrapper)
                &&name!="void"{
                for param in [code,"Ljava/lang/String;"]{
                    if name=="char"&&param!=code{continue;}
                    add("<init>",&format!("({param})V"),1);
                    add("valueOf",&format!("({param})L{class};"),9);
                }
                let parse=match code{
                    "B"=>"parseByte","S"=>"parseShort","I"=>"parseInt","J"=>"parseLong",
                    "F"=>"parseFloat","D"=>"parseDouble","Z"=>"parseBoolean",_=>"",
                };
                if !parse.is_empty(){
                    add(parse,&format!("(Ljava/lang/String;){code}"),9);
                }
                if matches!(code,"B"|"S"|"I"|"J"){
                    add(parse,&format!("(Ljava/lang/String;I){code}"),9);
                    add("valueOf",&format!("(Ljava/lang/String;I)L{class};"),9);
                    add("decode",&format!("(Ljava/lang/String;)L{class};"),9);
                }
                if name!="boolean"&&name!="char"{
                    for (method,ty) in [("byteValue","B"),("shortValue","S"),("intValue","I"),("floatValue","F"),("doubleValue","D"),("longValue","J")]{
                        add(method,&format!("(){ty}"),1);
                    }
                }else if name=="boolean"{add("booleanValue","()Z",1);}
                else{add("charValue","()C",1);}
                add("toString","()Ljava/lang/String;",1);
                add("equals","(Ljava/lang/Object;)Z",1);
                add("hashCode","()I",1);
            }
        }
    }
    entries
}
