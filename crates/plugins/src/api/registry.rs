pub(crate) mod game;
pub(super) mod blocks;
pub(super) mod tags;
use super::inventory::{material_id,MATERIAL};
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(crate) const REGISTRY: &str = "org/bukkit/Registry";
pub(super) const KEY:&str="io/papermc/paper/registry/RegistryKey";
pub(super) const TAG:&str="io/papermc/paper/registry/tag/TagKey";
pub(super) const TYPED:&str="io/papermc/paper/registry/TypedKey";
pub(super) const ACCESS:&str="io/papermc/paper/registry/RegistryAccess";
pub(super) const SOUND: &str = "org/bukkit/Sound";

pub(crate) const TYPES: &[(&str, &str, &str)] = &[
    ("SOUND_EVENT", "minecraft:sound_event", SOUND),
    ("ENTITY_TYPE", "minecraft:entity_type", "org/bukkit/entity/EntityType"),
    ("MATERIAL", "minecraft:item", MATERIAL),
    ("ITEM", "minecraft:item", "org/bukkit/inventory/ItemType"),
    ("LOOT_TABLES","minecraft:loot_table","org/bukkit/loot/LootTable"),
    ("BLOCK", "minecraft:block", "org/bukkit/block/BlockType"),
    ("BANNER_PATTERN","minecraft:banner_pattern","org/bukkit/block/banner/PatternType"),
    ("ENCHANTMENT", "minecraft:enchantment", "org/bukkit/enchantments/Enchantment"),
    ("MOB_EFFECT", "minecraft:mob_effect", super::potions::TYPE),
    ("POTION", "minecraft:potion", "org/bukkit/potion/PotionType"),
    ("BIOME", "minecraft:worldgen/biome", "org/bukkit/block/Biome"),
    ("ATTRIBUTE", "minecraft:attribute", "org/bukkit/attribute/Attribute"),
    ("JUKEBOX_SONG", "minecraft:jukebox_song","org/bukkit/JukeboxSong"),
    ("PARTICLE_TYPE", "minecraft:particle_type", "org/bukkit/Particle"),
    ("DAMAGE_TYPE", "minecraft:damage_type", "org/bukkit/damage/DamageType"),
    ("GAME_EVENT", "minecraft:game_event", "org/bukkit/GameEvent"),
    ("STRUCTURE", "minecraft:worldgen/structure", "org/bukkit/generator/structure/Structure"),
    ("ART", "minecraft:painting_variant", "org/bukkit/Art"),
    ("VILLAGER_PROFESSION", "minecraft:villager_profession", "org/bukkit/entity/Villager$Profession"),
    ("VILLAGER_TYPE", "minecraft:villager_type", "org/bukkit/entity/Villager$Type"),
    ("TRIM_MATERIAL", "minecraft:trim_material", "org/bukkit/inventory/meta/trim/TrimMaterial"),
    ("TRIM_PATTERN", "minecraft:trim_pattern", "org/bukkit/inventory/meta/trim/TrimPattern"),
    ("CAT_VARIANT","minecraft:cat_variant","org/bukkit/entity/Cat$Type"),
    ("CAT_SOUND_VARIANT","minecraft:cat_sound_variant","org/bukkit/entity/Cat$SoundVariant"),
    ("CHICKEN_VARIANT","minecraft:chicken_variant","org/bukkit/entity/Chicken$Variant"),
    ("CHICKEN_SOUND_VARIANT","minecraft:chicken_sound_variant","org/bukkit/entity/Chicken$SoundVariant"),
    ("COW_VARIANT","minecraft:cow_variant","org/bukkit/entity/Cow$Variant"),
    ("COW_SOUND_VARIANT","minecraft:cow_sound_variant","org/bukkit/entity/Cow$SoundVariant"),
    ("FROG_VARIANT","minecraft:frog_variant","org/bukkit/entity/Frog$Variant"),
    ("PIG_VARIANT","minecraft:pig_variant","org/bukkit/entity/Pig$Variant"),
    ("PIG_SOUND_VARIANT","minecraft:pig_sound_variant","org/bukkit/entity/Pig$SoundVariant"),
    ("WOLF_VARIANT","minecraft:wolf_variant","org/bukkit/entity/Wolf$Variant"),
    ("WOLF_SOUND_VARIANT","minecraft:wolf_sound_variant","org/bukkit/entity/Wolf$SoundVariant"),
    ("ZOMBIE_NAUTILUS_VARIANT","minecraft:zombie_nautilus_variant","org/bukkit/entity/ZombieNautilus$Variant"),
    ("SULFUR_CUBE_ARCHETYPE","minecraft:sulfur_cube_archetype","org/bukkit/entity/SulfurCube$Archetype"),
    ("DATA_COMPONENT_TYPE","minecraft:data_component_type",super::inventory::components::TYPE),
    ("DECORATED_POT_PATTERN","minecraft:decorated_pot_pattern","io/papermc/paper/block/pot/PotPatternType"),
    ("DIALOG","minecraft:dialog","io/papermc/paper/dialog/Dialog"),
    ("MEMORY_MODULE_TYPE","minecraft:memory_module_type","org/bukkit/entity/memory/MemoryKey"),
    ("POINT_OF_INTEREST_TYPE","minecraft:point_of_interest_type","io/papermc/paper/entity/poi/PoiType"),
    ("WORLD_CLOCK","minecraft:world_clock","io/papermc/paper/world/WorldClock"),
    ("TIMELINE","minecraft:timeline","io/papermc/paper/world/Timeline"),
    ("MAP_DECORATION_TYPE","minecraft:map_decoration_type","org/bukkit/map/MapCursor$Type"),
    ("MENU","minecraft:menu","org/bukkit/inventory/MenuType"),
    ("FLUID","minecraft:fluid","org/bukkit/Fluid"),
    ("INSTRUMENT","minecraft:instrument","org/bukkit/MusicInstrument"),
    ("STRUCTURE_TYPE","minecraft:worldgen/structure_type","org/bukkit/generator/structure/StructureType"),
    ("GAME_RULE","minecraft:game_rule","org/bukkit/GameRule"),
];

const ENUM_TYPES: &[(&str, &str)] = &[("STATISTIC", super::players::STAT)];

pub(crate) fn entry_type(ty: &str) -> bool {
    super::inventory::components::subtype(ty)||TYPES.iter().any(|t| t.2 == ty)
}

fn translation_prefix(registry:&str)->Option<&'static str>{
    Some(match registry{
        "minecraft:entity_type"=>"entity",
        "minecraft:block"=>"block",
        "minecraft:item"=>"item",
        "minecraft:enchantment"=>"enchantment",
        "minecraft:mob_effect"=>"effect",
        "minecraft:worldgen/biome"=>"biome",
        _=>return None,
    })
}

fn legacy_symbol(registry:&str,name:&str)->Option<&'static str>{
    Some(match (registry,name){
        ("minecraft:entity_type","DROPPED_ITEM")=>"ITEM",
        ("minecraft:entity_type","PIG_ZOMBIE"|"ZOMBIE_PIGMAN")=>"ZOMBIFIED_PIGLIN",
        ("minecraft:entity_type","POTION")=>"SPLASH_POTION",
        ("minecraft:entity_type","XP_ORB")=>"EXPERIENCE_ORB",
        ("minecraft:entity_type","EYE_OF_ENDER_SIGNAL")=>"EYE_OF_ENDER",
        ("minecraft:entity_type","XP_BOTTLE")=>"EXPERIENCE_BOTTLE",
        ("minecraft:entity_type","FIREWORKS_ROCKET")=>"FIREWORK_ROCKET",
        ("minecraft:entity_type","EVOCATION_FANGS")=>"EVOKER_FANGS",
        ("minecraft:entity_type","EVOCATION_ILLAGER")=>"EVOKER",
        ("minecraft:entity_type","VINDICATION_ILLAGER")=>"VINDICATOR",
        ("minecraft:entity_type","ILLUSION_ILLAGER")=>"ILLUSIONER",
        ("minecraft:entity_type","COMMANDBLOCK_MINECART")=>"COMMAND_BLOCK_MINECART",
        ("minecraft:entity_type","VILLAGER_GOLEM")=>"IRON_GOLEM",
        ("minecraft:entity_type","LEASH_HITCH")=>"LEASH_KNOT",
        ("minecraft:entity_type","ENDER_SIGNAL")=>"EYE_OF_ENDER",
        ("minecraft:entity_type","THROWN_EXP_BOTTLE")=>"EXPERIENCE_BOTTLE",
        ("minecraft:entity_type","PRIMED_TNT")=>"TNT",
        ("minecraft:entity_type","FIREWORK")=>"FIREWORK_ROCKET",
        ("minecraft:entity_type","MINECART_COMMAND")=>"COMMAND_BLOCK_MINECART",
        ("minecraft:entity_type","MINECART_CHEST")=>"CHEST_MINECART",
        ("minecraft:entity_type","MINECART_FURNACE")=>"FURNACE_MINECART",
        ("minecraft:entity_type","MINECART_TNT")=>"TNT_MINECART",
        ("minecraft:entity_type","MINECART_HOPPER")=>"HOPPER_MINECART",
        ("minecraft:entity_type","MINECART_MOB_SPAWNER")=>"SPAWNER_MINECART",
        ("minecraft:entity_type","MUSHROOM_COW")=>"MOOSHROOM",
        ("minecraft:entity_type","SNOWMAN")=>"SNOW_GOLEM",
        ("minecraft:entity_type","ENDER_CRYSTAL")=>"END_CRYSTAL",
        ("minecraft:entity_type","FISHING_HOOK")=>"FISHING_BOBBER",
        ("minecraft:entity_type","LIGHTNING")=>"LIGHTNING_BOLT",
        ("minecraft:entity_type","BOAT")=>"OAK_BOAT",
        ("minecraft:entity_type","CHEST_BOAT")=>"OAK_CHEST_BOAT",
        ("minecraft:particle_type","EXPLOSION_NORMAL")=>"POOF",
        ("minecraft:particle_type","EXPLOSION_LARGE")=>"EXPLOSION",
        ("minecraft:particle_type","EXPLOSION_HUGE")=>"EXPLOSION_EMITTER",
        ("minecraft:particle_type","FIREWORKS_SPARK")=>"FIREWORK",
        ("minecraft:particle_type","WATER_BUBBLE")=>"BUBBLE",
        ("minecraft:particle_type","WATER_SPLASH")=>"SPLASH",
        ("minecraft:particle_type","WATER_WAKE")=>"FISHING",
        ("minecraft:particle_type","SUSPENDED"|"SUSPENDED_DEPTH")=>"UNDERWATER",
        ("minecraft:particle_type","CRIT_MAGIC")=>"ENCHANTED_HIT",
        ("minecraft:particle_type","SMOKE_NORMAL")=>"SMOKE",
        ("minecraft:particle_type","SMOKE_LARGE")=>"LARGE_SMOKE",
        ("minecraft:particle_type","SPELL")=>"EFFECT",
        ("minecraft:particle_type","SPELL_INSTANT")=>"INSTANT_EFFECT",
        ("minecraft:particle_type","SPELL_MOB"|"SPELL_MOB_AMBIENT")=>"ENTITY_EFFECT",
        ("minecraft:particle_type","SPELL_WITCH")=>"WITCH",
        ("minecraft:particle_type","DRIP_WATER")=>"DRIPPING_WATER",
        ("minecraft:particle_type","DRIP_LAVA")=>"DRIPPING_LAVA",
        ("minecraft:particle_type","VILLAGER_ANGRY")=>"ANGRY_VILLAGER",
        ("minecraft:particle_type","VILLAGER_HAPPY")=>"HAPPY_VILLAGER",
        ("minecraft:particle_type","TOWN_AURA")=>"MYCELIUM",
        ("minecraft:particle_type","ENCHANTMENT_TABLE")=>"ENCHANT",
        ("minecraft:particle_type","REDSTONE")=>"DUST",
        ("minecraft:particle_type","SNOWBALL"|"SNOW_SHOVEL"|"ITEM_SNOWBALL")=>"SNOWFLAKE",
        ("minecraft:particle_type","SLIME")=>"ITEM_SLIME",
        ("minecraft:particle_type","ITEM_CRACK")=>"ITEM",
        ("minecraft:particle_type","BLOCK_CRACK"|"BLOCK_DUST")=>"BLOCK",
        ("minecraft:particle_type","WATER_DROP")=>"RAIN",
        ("minecraft:particle_type","MOB_APPEARANCE")=>"ELDER_GUARDIAN",
        ("minecraft:particle_type","TOTEM")=>"TOTEM_OF_UNDYING",
        ("minecraft:particle_type","GUST_EMITTER")=>"GUST_EMITTER_LARGE",
        ("minecraft:banner_pattern","STRIPE_SMALL")=>"SMALL_STRIPES",
        ("minecraft:banner_pattern","DIAGONAL_LEFT_MIRROR")=>"DIAGONAL_UP_LEFT",
        ("minecraft:banner_pattern","DIAGONAL_RIGHT_MIRROR")=>"DIAGONAL_RIGHT",
        ("minecraft:banner_pattern","CIRCLE_MIDDLE")=>"CIRCLE",
        ("minecraft:banner_pattern","RHOMBUS_MIDDLE")=>"RHOMBUS",
        ("minecraft:banner_pattern","HALF_VERTICAL_MIRROR")=>"HALF_VERTICAL_RIGHT",
        ("minecraft:banner_pattern","HALF_HORIZONTAL_MIRROR")=>"HALF_HORIZONTAL_BOTTOM",
        _=>return None,
    })
}

fn enchantment_symbol(name:&str)->&str{
    match name{
        "DURABILITY"=>"UNBREAKING",
        "DAMAGE_ALL"=>"SHARPNESS",
        "DAMAGE_ARTHROPODS"=>"BANE_OF_ARTHROPODS",
        "DAMAGE_UNDEAD"=>"SMITE",
        "DIG_SPEED"=>"EFFICIENCY",
        "LOOT_BONUS_BLOCKS"=>"FORTUNE",
        "LOOT_BONUS_MOBS"=>"LOOTING",
        "ARROW_DAMAGE"=>"POWER",
        "ARROW_FIRE"=>"FLAME",
        "ARROW_INFINITE"=>"INFINITY",
        "ARROW_KNOCKBACK"=>"PUNCH",
        "PROTECTION_ENVIRONMENTAL"=>"PROTECTION",
        "PROTECTION_EXPLOSIONS"=>"BLAST_PROTECTION",
        "PROTECTION_FALL"=>"FEATHER_FALLING",
        "PROTECTION_FIRE"=>"FIRE_PROTECTION",
        "PROTECTION_PROJECTILE"=>"PROJECTILE_PROTECTION",
        "WATER_WORKER"=>"AQUA_AFFINITY",
        "OXYGEN"=>"RESPIRATION",
        "LUCK"=>"LUCK_OF_THE_SEA",
        "SWEEPING"=>"SWEEPING_EDGE",
        _=>name,
    }
}

pub(super) fn particle_data(name:&str)->&'static str{
    match name {
        "EFFECT"|"INSTANT_EFFECT"=>"org/bukkit/Particle$Spell",
        "ENTITY_EFFECT"|"FLASH"|"TINTED_LEAVES"=>super::color::COLOR,
        "DUST"=>"org/bukkit/Particle$DustOptions",
        "DUST_COLOR_TRANSITION"=>"org/bukkit/Particle$DustTransition",
        "ITEM"=>super::inventory::STACK,
        "BLOCK"|"FALLING_DUST"|"DUST_PILLAR"|"BLOCK_CRUMBLE"|"BLOCK_MARKER"=>super::block_data::BLOCK_DATA,
        "DRAGON_BREATH"|"SCULK_CHARGE"=>"java/lang/Float",
        "VIBRATION"=>"org/bukkit/Vibration",
        "SHRIEK"=>"java/lang/Integer",
        "TRAIL"=>"org/bukkit/Particle$Trail",
        _=>"java/lang/Void"
    }
}

pub(crate) fn symbol(key: &str) -> String {
    key.trim_start_matches("minecraft:").replace(['.', '/'], "_").to_ascii_uppercase()
}

impl Execution<'_> {
    fn registry_elements(&mut self,op:&str,items:Vec<Value>)->Result<Value>{
        if op=="iterator"{
            let list=self.list(items)?;
            self.virtual_call(list,"iterator","()Ljava/util/Iterator;",&[])
        }else{ self.value_stream("java/util/stream/Stream",items) }
    }

    pub(super) fn registry_key(&mut self,field:&str)->Result<Value>{
        let field=match field{
            "PAINTING_VARIANT"=>"ART",
            other=>other,
        };
        let (_,id,_)=TYPES.iter().find(|t|t.0==field).ok_or_else(||Fault::new("java/lang/NoSuchFieldError",field))?;
        let key=self.named(KEY,id)?;
        if self.field(key,"registry")==Value::Null{
            let registry=self.registry(field)?;
            self.put(key,"registry",registry)?;
        }
        Ok(key)
    }

    pub(super) fn registry(&mut self, field: &str) -> Result<Value> {
        let field=match field {
            "SOUNDS"=>"SOUND_EVENT",
            "EFFECT"|"POTION_EFFECT_TYPE"=>"MOB_EFFECT",
            "ENTITY_TYPES"=>"ENTITY_TYPE",
            _=>field
        };
        if !TYPES.iter().any(|t| t.0 == field) && !ENUM_TYPES.iter().any(|t| t.0 == field) {
            return Err(Fault::new("java/lang/NoSuchFieldError", field));
        }
        self.named(REGISTRY, field)
    }

    pub(super) fn registry_entry(&mut self, class: &str, key: &str) -> Result<Value> {
        if class==super::rules::RULE{return self.rule_constant(key);}
        let class=if class==super::inventory::components::TYPE {
            super::inventory::components::class_for(key)
        }else{class};
        let name=symbol(key);
        let value = self.named(class, &name)?;
        if super::enum_class(class)&&self.field(value,"ordinal")==Value::Null {
            let index=if class==MATERIAL {
                let ordinals=&mut self.vm.bindings.material_ordinals;
                if ordinals.is_empty(){
                    ordinals.extend(self.vm.environment.materials().enumerate().map(|(index,key)|(key,index)));
                }
                ordinals.get(key).copied()
            }else{
                TYPES.iter().find(|t|t.2==class).and_then(|t|(self.vm.environment.entry_id)(t.1,key)).map(|id|id as usize)
            };
            if let Some(index)=index{self.set_enum_identity(value,&name,index)?;}
        }
        if self.field(value, "registryKey") == Value::Null {
            let key = self.key(key)?;
            self.put(value, "registryKey", key)?;
        }
        Ok(value)
    }

    pub(super) fn registry_constant(&mut self, class: &str, name: &str) -> Result<Value> {
        let id = TYPES.iter().find(|t| t.2 == class).ok_or_else(|| Fault::invalid("unknown registry type"))?.1;
        let name = match id {
            "minecraft:enchantment" => enchantment_symbol(name),
            "minecraft:attribute" => ["GENERIC_", "PLAYER_", "ZOMBIE_", "HORSE_"].iter()
                .find_map(|prefix| name.strip_prefix(prefix)).unwrap_or(name),
            _ => name,
        };
        let keys = (self.vm.environment.registry)(id);
        if let Some(key) = keys.iter().find(|key| symbol(key) == name)
            .or_else(|| legacy_symbol(id, name).and_then(|renamed| keys.iter().find(|key| symbol(key) == renamed))) {
            return self.registry_entry(class, key);
        }
        let key = format!("minecraft:{}", name.to_ascii_lowercase());
        if keys.is_empty() && (self.vm.environment.entry_id)(id, &key).is_some() {
            return self.registry_entry(class, &key);
        }
        Err(Fault::new("java/lang/IllegalArgumentException", name))
    }

    fn enum_registry(&mut self, m: Member<'_>, class: &str, args: &[Value]) -> Result<Option<Value>> {
        const KEY_OF: &str = "()Lorg/bukkit/NamespacedKey;";
        let names = super::enums::variants(class).unwrap_or_default();
        let values = names.iter().map(|name| self.enum_value(class, name)).collect::<Result<Vec<_>>>()?;
        Ok(Some(match m.name {
            "get" | "getOrThrow" | "getOrNull" | "match" => {
                let id = material_id(self.text(arg(args, 0)?)?);
                let mut found = Value::Null;
                for value in values {
                    let key = self.virtual_call(value, "getKey", KEY_OF, &[])?;
                    if self.text(key)? == id { found = value; break; }
                }
                if found == Value::Null && m.name == "getOrThrow" { return Err(Fault::new("java/util/NoSuchElementException", id)); }
                found
            }
            "getKey" | "getKeyOrThrow" => self.virtual_call(arg(args, 0)?, "getKey", KEY_OF, &[])?,
            "keyStream" | "stream" | "iterator" => {
                let items = if m.name == "keyStream" {
                    values.into_iter().map(|value| self.virtual_call(value, "getKey", KEY_OF, &[])).collect::<Result<Vec<_>>>()?
                } else { values };
                self.registry_elements(m.name, items)?
            }
            _ => return Ok(None),
        }))
    }

    pub(super) fn registry_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args, 0);
        match (m.class,m.name) {
            (ACCESS,"registryAccess")=>return self.named(ACCESS,"server").map(Some),
            (KEY|TYPED|TAG,"key")=>return self.key(&self.text(this)?.to_owned()).map(Some),
            (TYPED|TAG,"registryKey")=>return Ok(Some(self.field(this,"registryKey"))),
            (TYPED|TAG,"create")|(KEY,"typedKey"|"tagKey")=>{
                let (registry,value)=if m.class==KEY{(this,first()?)}else{(first()?,arg(args,1)?)};
                let class=if m.class==TAG||m.name=="tagKey"{TAG}else{TYPED};
                let key=self.key_class(&self.text(value)?.to_owned(),class)?;
                self.put(key,"registryKey",registry)?;
                return Ok(Some(key))
            }
            _=>{}
        }
        if m.name == "getRegistry" {
            if self.vm.heap.class(first()?)?==KEY{return Ok(Some(self.field(first()?,"registry")));}
            let class = self.text(first()?)?;
            return match TYPES.iter().find(|t| t.2 == class) {
                Some(t) => self.registry(t.0).map(Some),
                None => Ok(Some(Null)),
            };
        }
        if m.class != REGISTRY {
            let value = match m.name {
                "getKey" | "key" => {
                    let key = self.field(this, "registryKey");
                    if key != Null { key } else { self.key(&material_id(self.text(this)?))? }
                }
                "translationKey"|"getTranslationKey" if TYPES.iter().any(|t|t.2==m.class&&translation_prefix(t.1).is_some())=>{
                    let registry=TYPES.iter().find(|t|t.2==m.class).map(|t|t.1).ok_or_else(||Fault::missing(&m))?;
                    let key=self.field(this,"registryKey");
                    let id=if key!=Null{self.text(key)?.to_owned()}else{material_id(self.text(this)?)};
                    let text=match translation_prefix(registry){
                        Some("block")=>crate::items::translation_key(&id,true),
                        Some("item")=>crate::items::translation_key(&id,false),
                        prefix=>{
                            let (namespace,path)=id.split_once(':').unwrap_or(("minecraft",&id));
                            format!("{}.{namespace}.{}",prefix.unwrap_or_default(),path.replace('/',"."))
                        }
                    };
                    self.string(text)?
                }
                "getDataType" if m.class=="org/bukkit/Particle"=>{
                    let class=particle_data(self.text(this)?);
                    self.vm.heap.class_object(self.owner,class)?
                }
                "name" => self.string(self.text(this)?.to_owned())?,
                "ordinal" | "compareTo" => {
                    let ordinal = |vm: &Self, value: Value| -> Result<i32> {
                        if let Value::Int(n) = vm.field(value, "ordinal") { return Ok(n); }
                        let class = vm.vm.heap.class(value)?;
                        let registry = TYPES.iter().find(|t| t.2 == class).ok_or_else(|| Fault::invalid("unknown registry type"))?.1;
                        let key = vm.text(vm.field(value, "registryKey"))?;
                        (vm.vm.environment.entry_id)(registry, key).map(|id| id as i32).ok_or_else(|| Fault::invalid("unknown registry entry"))
                    };
                    let own = ordinal(self, this)?;
                    if m.name == "ordinal" { Value::Int(own) } else { Value::Int(own - ordinal(self, first()?)?) }
                }
                "valueOf" => self.registry_constant(m.class, &self.text(first()?)?.to_owned())?,
                "values" => {
                    let Some(t) = TYPES.iter().find(|t| t.2 == m.class) else { return Ok(None) };
                    let items = (self.vm.environment.registry)(t.1).iter()
                        .map(|name| self.registry_entry(m.class, name)).collect::<Result<_>>()?;
                    self.allocate(m.result(), Data::Values(items))?
                }
                _ => return Ok(None),
            };
            return Ok(Some(value));
        }
        let name = self.text(this)?;
        if let Some(&(_, class)) = ENUM_TYPES.iter().find(|t| t.0 == name) {
            return self.enum_registry(m, class, args);
        }
        let &(_, registry, class) = TYPES.iter().find(|t| t.0 == name).ok_or_else(|| Fault::missing(&m))?;
        let result = match m.name {
            "getTag" | "getTagValues" | "hasTag" => self.registry_tag(m.name, class, first()?)?,
            "getTags" => {
                let field = name.to_owned();
                self.registry_tags(&field, registry)?
            }
            "get" | "getOrThrow" | "getOrNull" | "match" => {
                let id = material_id(self.text(first()?)?);
                if (self.vm.environment.entry_id)(registry, &id).is_some() || class==MATERIAL && self.vm.environment.is_material(&id) { self.registry_entry(class, &id)? }
                else if m.name == "getOrThrow" { return Err(Fault::new("java/util/NoSuchElementException", id)); }
                else { Null }
            }
            "getKey" | "getKeyOrThrow" => self.field(first()?, "registryKey"),
            "keyStream" | "stream" | "iterator" => {
                let keys = if class == MATERIAL { self.vm.environment.materials().collect::<Vec<_>>() }
                    else { (self.vm.environment.registry)(registry).to_vec() };
                let items = keys.into_iter().map(|id| {
                    if m.name == "keyStream" { self.key(id) } else { self.registry_entry(class, id) }
                }).collect::<Result<Vec<_>>>()?;
                self.registry_elements(m.name,items)?
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
