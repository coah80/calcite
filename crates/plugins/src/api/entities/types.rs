use std::collections::{HashMap,HashSet};
use crate::{Environment,api::{PLAYER,PLAYER_API,inventory::material_id},java::arg,vm::{Execution,Member,Result,Value}};
use super::ENTITY_TYPE;

const PREFIX:&str="org/bukkit/entity/";
const CRAFT:&str="org/bukkit/craftbukkit/entity/Craft";

struct Definition{
    class:String,
    implementation:String,
    spawnable:bool,
    living:bool,
}

#[derive(Default)]
pub(crate) struct EntityTypes{
    by_key:HashMap<&'static str,Definition>,
    ancestors:HashMap<String,Vec<&'static str>>,
    interfaces:HashSet<&'static str>,
}

fn parent(class:&'static str)->Option<&'static str>{
    Some(match class{
        "Entity"|"LivingEntity"|"Mob"|"Enemy"|"Monster"|"Ageable"|"Zombie"|"Spider"|"Squid"|"Guardian"|"ItemFrame"|
        "AbstractHorse"|"AbstractArrow"|"AbstractVillager"|"AbstractSkeleton"|"AbstractNautilus"|"AbstractCow"|
        "AbstractWindCharge"|"Display"|"Llama"|"Camel"|"Raider"|"Projectile"|"Bucketable"|"Leashable"|
        "Shearable"|"Fireball"|"ThrowableProjectile"|"Boat"|"ChestBoat"|"Minecart"|"Slime"=>class,
        "Npc"=>"NPC",
        "Player"=>"HumanEntity",
        "Animal"=>"Animals",
        "AgeableMob"|"AgeableWaterCreature"=>"Ageable",
        "WaterAnimal"=>"WaterMob",
        "AbstractGolem"=>"Golem",
        "AbstractPiglin"=>"PiglinAbstract",
        "AbstractIllager"=>"Illager",
        "SpellcasterIllager"=>"Spellcaster",
        "AbstractFish"=>"Fish",
        "AbstractSchoolingFish"=>"SchoolableFish",
        "AbstractChestedHorse"=>"ChestedHorse",
        "TamableAnimal"=>"Tameable",
        "PathfinderMob"=>"Creature",
        "AmbientCreature"=>"Ambient",
        "AbstractThrownPotion"=>"ThrownPotion",
        "AbstractMinecart"=>"Minecart",
        "VehicleEntity"=>"Vehicle",
        "HangingEntity"=>"Hanging",
        "RangedAttackMob"=>"RangedEntity",
        "AbstractBoat"|"Raft"=>"Boat",
        "AbstractChestBoat"|"ChestRaft"=>"ChestBoat",
        _=>return None,
    })
}

fn entity_class(key:&str,ty:&str)->String{
    let name=match ty{
        "Boat"|"ChestBoat"|"Raft"|"ChestRaft"=>{
            let mut name=String::from("boat/");
            for word in key.trim_start_matches("minecraft:").split('_'){
                let mut chars=word.chars();
                if let Some(ch)=chars.next(){name.push(ch.to_ascii_uppercase());name.push_str(chars.as_str());}
            }
            return name;
        }
        "ServerPlayer"=>"Player",
        "Minecart"=>"minecart/RideableMinecart",
        "MinecartChest"=>"minecart/StorageMinecart",
        "MinecartCommandBlock"=>"minecart/CommandMinecart",
        "MinecartFurnace"=>"minecart/PoweredMinecart",
        "MinecartHopper"=>"minecart/HopperMinecart",
        "MinecartSpawner"=>"minecart/SpawnerMinecart",
        "MinecartTNT"=>"minecart/ExplosiveMinecart",
        "ItemEntity"=>"Item",
        "FallingBlockEntity"=>"FallingBlock",
        "PrimedTnt"=>"TNTPrimed",
        "EndCrystal"=>"EnderCrystal",
        "EyeOfEnder"=>"EnderSignal",
        "FireworkRocketEntity"=>"Firework",
        "LightningBolt"=>"LightningStrike",
        "LeashFenceKnotEntity"=>"LeashHitch",
        "FishingHook"=>"FishHook",
        "Pufferfish"=>"PufferFish",
        "SnowGolem"=>"Snowman",
        "ThrownEgg"=>"Egg",
        "ThrownEnderpearl"=>"EnderPearl",
        "ThrownExperienceBottle"=>"ThrownExpBottle",
        "ThrownLingeringPotion"=>"LingeringPotion",
        "ThrownSplashPotion"=>"SplashPotion",
        "ThrownTrident"=>"Trident",
        "WitherBoss"=>"Wither",
        "ZombifiedPiglin"=>"PigZombie",
        name=>name,
    };
    name.to_owned()
}

impl EntityTypes{
    pub(crate) fn new(env:Environment)->Self{
        let mut registry=Self::default();
        for (id,&key) in (env.registry)("minecraft:entity_type").iter().enumerate(){
            let (lineage,spawnable)=(env.entity_traits)(id);
            let Some(&ty)=lineage.first() else{continue};
            let class=entity_class(key,ty);
            let living=lineage.contains(&"LivingEntity");
            let mut parents=lineage.iter().copied().filter_map(parent).collect::<Vec<_>>();
            if living{parents.push("Damageable");}
            if lineage.contains(&"Animal"){parents.push("Breedable");}
            if matches!(ty,"WitherBoss"|"EnderDragon"){parents.push("Boss");}
            if matches!(ty,"Ghast"|"Phantom"|"HappyGhast"){parents.push("Flying");}
            if matches!(ty,"PrimedTnt"|"MinecartTNT"|"Creeper"|"WitherSkull"|"LargeFireball"|"SmallFireball"|"DragonFireball"|"WindCharge"|"BreezeWindCharge"){parents.push("Explosive");}
            if matches!(ty,"LargeFireball"|"SmallFireball"|"WitherSkull"|"DragonFireball"){parents.push("Fireball");}
            if lineage.contains(&"AbstractHorse") || lineage.contains(&"AbstractNautilus") { parents.push("Tameable"); }
            if lineage.contains(&"Zombie") || matches!(ty,"Piglin"|"Zoglin"){parents.push("Ageable");}
            parents.sort_unstable();
            parents.dedup();
            registry.interfaces.extend(parents.iter().copied());
            let name=format!("{PREFIX}{class}");
            let implementation=format!("{CRAFT}{class}");
            registry.ancestors.insert(class,parents);
            registry.by_key.insert(key,Definition{class:name,implementation,spawnable,living});
        }
        registry
    }

    pub(in crate::api) fn spawn_type(&self,name:&str)->Option<&'static str>{
        self.type_by_class(name, true)
    }

    pub(super) fn projectile_type(&self, name: &str) -> Option<&'static str> {
        match name {
            "org/bukkit/entity/Fireball" => Some("minecraft:fireball"),
            "org/bukkit/entity/AbstractArrow" | "org/bukkit/entity/TippedArrow" => Some("minecraft:arrow"),
            "org/bukkit/entity/ThrownPotion" => Some("minecraft:splash_potion"),
            _ => self.type_by_class(name, false),
        }
    }

    fn type_by_class(&self, name: &str, summonable: bool) -> Option<&'static str> {
        let mut matches = self.by_key.iter().filter(|(_, def)| (!summonable || def.spawnable) && (def.class == name || def.implementation == name));
        let key=*matches.next()?.0;
        matches.next().is_none().then_some(key)
    }

    pub(crate) fn entity_class(&self,key:&str)->Option<&str>{
        self.by_key.get(key).map(|def|def.implementation.as_str())
    }

    pub(crate) fn contains(&self,class:&str)->bool{
        class.strip_prefix(PREFIX).is_some_and(|name|self.ancestors.contains_key(name)||self.interfaces.contains(name))
    }

    pub(crate) fn craft_type<'a>(&self,class:&'a str)->Option<&'a str>{
        class.strip_prefix(CRAFT).filter(|&name|self.ancestors.contains_key(name)||self.interfaces.contains(name))
    }

    pub(crate) fn craft_interface(&self,class:&str)->Option<String>{
        if class==PLAYER{return None;}
        self.craft_type(class).map(|name|format!("{PREFIX}{name}"))
    }

    pub(crate) fn craft_parent(&self,class:&str)->Option<&'static str>{
        if let Some(parent)=crate::api::internals::superclass(class){return Some(parent);}
        let name=self.craft_type(class)?;
        let ancestors=self.ancestors.get(name);
        if name!="Mob"&&ancestors.is_some_and(|v|v.contains(&"Mob")){return Some("org/bukkit/craftbukkit/entity/CraftMob");}
        if name=="Mob"||ancestors.is_some_and(|v|v.contains(&"LivingEntity")){return Some("org/bukkit/craftbukkit/entity/CraftLivingEntity");}
        Some("org/bukkit/craftbukkit/entity/CraftEntity")
    }

    pub(crate) fn assignable(&self,class:&str,target:&str)->bool{
        let class=if class==PLAYER{PLAYER_API}else{class};
        let craft=self.craft_type(class);
        let Some(name)=class.strip_prefix(PREFIX).or(craft) else{return false;};
        if craft.is_some(){
            if let Some(parent)=target.strip_prefix(CRAFT){
                return parent==name||parent=="Entity"||self.ancestors.get(name).is_some_and(|v|v.contains(&parent));
            }
            if target.strip_prefix(PREFIX)==Some(name){return true;}
        }
        if matches!(target,"org/bukkit/attribute/Attributable"|"org/bukkit/projectiles/ProjectileSource")&&self.ancestors.get(name).is_some_and(|v|v.contains(&"LivingEntity")){return true;}
        if let Some(parent)=target.strip_prefix(PREFIX){
            if self.ancestors.get(name).is_some_and(|parents|parents.contains(&parent)){return true;}
            if self.interfaces.contains(name){
                return match parent{
                    "Entity"=>true,
                    "LivingEntity"|"Damageable"=>matches!(name,"Mob"|"Monster"|"HumanEntity"|"Animals"|"Creature"|"AbstractVillager"|"Golem"|"AbstractHorse"|"Fish"|"WaterMob"|"Illager"|"Raider"),
                    "Mob"=>matches!(name,"Monster"|"Animals"|"Creature"|"AbstractVillager"|"Golem"|"AbstractHorse"|"Fish"|"WaterMob"|"Illager"|"Raider"),
                    "Projectile"=>matches!(name,"AbstractArrow"|"ThrowableProjectile"|"ThrownPotion"|"Fireball"|"AbstractWindCharge"),
                    "Boat"=>name=="ChestBoat",
                    _=>false,
                };
            }
        }
        matches!(target,"org/bukkit/metadata/Metadatable"|"org/bukkit/command/CommandSender"|
            "org/bukkit/permissions/Permissible"|"org/bukkit/Nameable"|"org/bukkit/permissions/ServerOperator"|"org/bukkit/persistence/PersistentDataHolder")&&(craft.is_some()||self.contains(class))
    }
}

impl Execution<'_>{
    pub(in crate::api) fn spawned_type_key(&self, value: Value) -> Result<&str> {
        let key = self.text(self.field(value,"registryKey"))?;
        if calcite_data::entity_type_id(key).is_none() { return Err(crate::api::location::illegal("unknown spawned entity type")); }
        Ok(key)
    }

    pub(in crate::api) fn is_entity_class(&self,class:&str)->bool{
        super::is_entity(class)||self.vm.classes.entities.contains(class)||self.vm.classes.entities.craft_type(class).is_some()
    }

    pub(in crate::api) fn entity_type_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Value>{
        if m.name=="fromName"{
            let name=arg(args,0)?;
            if name==Value::Null{return Ok(Value::Null);}
            let key=material_id(self.text(name)?);
            return if self.vm.classes.entities.by_key.contains_key(key.as_str()){self.registry_entry(ENTITY_TYPE,&key)}else{Ok(Value::Null)};
        }
        let key=material_id(self.text(this)?);
        let Some(def)=self.vm.classes.entities.by_key.get(key.as_str()) else{
            return Ok(if m.result()=="Z"{false.into()}else{Value::Null});
        };
        match m.name{
            "getEntityClass"=>self.vm.heap.class_object(self.owner,&def.class),
            "getName"=>self.string(key.trim_start_matches("minecraft:")),
            "isAlive"=>Ok(def.living.into()),
            "isSpawnable"=>Ok(def.spawnable.into()),
            _=>Err(crate::vm::Fault::missing(&m)),
        }
    }
}
