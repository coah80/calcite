use super::{SET_TAG,tag_reference};
use crate::api::inventory::MATERIAL;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(in crate::api) const MATERIAL_TAGS:&str="com/destroystokyo/paper/MaterialTags";

enum Rule{
    Tag(&'static str),
    Add(&'static [&'static str]),
    Not(&'static [&'static str]),
    Starts(&'static str),
    Ends(&'static str),
    Contains(&'static str),
    NotEnds(&'static str),
    StartsEnds(&'static str,&'static str),
    StartsContains(&'static str,&'static str),
    Tools(&'static str),
    Set(&'static str),
}
use Rule::*;

const TABLE:&[(&str,&str,&[Rule])]=&[
    ("ARROWS","",&[Tag("ITEMS_ARROWS")]),
    ("BEDS","",&[Tag("BEDS")]),
    ("BUCKETS","buckets",&[Ends("BUCKET")]),
    ("COALS","",&[Tag("ITEMS_COALS")]),
    ("COBBLESTONE_WALLS","cobblestone_walls",&[Ends("COBBLESTONE_WALL")]),
    ("COBBLESTONES","cobblestones",&[Add(&["COBBLESTONE","MOSSY_COBBLESTONE"])]),
    ("CONCRETES","concretes",&[Tag("CONCRETE")]),
    ("CONCRETE_POWDER","",&[Tag("CONCRETE_POWDERS")]),
    ("COOKED_FISH","cooked_fish",&[Add(&["COOKED_COD","COOKED_SALMON"])]),
    ("DOORS","",&[Tag("DOORS")]),
    ("DYES","",&[Tag("ITEMS_DYES")]),
    ("FENCE_GATES","",&[Tag("FENCE_GATES")]),
    ("FENCES","",&[Tag("FENCES")]),
    ("FISH_BUCKETS","fish_buckets",&[Add(&["COD_BUCKET","PUFFERFISH_BUCKET","SALMON_BUCKET","TROPICAL_FISH_BUCKET"])]),
    ("GLASS","glass",&[Ends("_GLASS"),Add(&["GLASS"])]),
    ("GLASS_PANES","glass_panes",&[Ends("GLASS_PANE")]),
    ("GLAZED_TERRACOTTA","",&[Tag("GLAZED_TERRACOTTA")]),
    ("STAINED_TERRACOTTA","stained_terracotta",&[Ends("TERRACOTTA"),Not(&["TERRACOTTA"]),NotEnds("GLAZED_TERRACOTTA")]),
    ("TERRACOTTA","terracotta",&[Ends("TERRACOTTA")]),
    ("GOLDEN_APPLES","golden_apples",&[Ends("GOLDEN_APPLE")]),
    ("HORSE_ARMORS","horse_armors",&[Ends("_HORSE_ARMOR")]),
    ("INFESTED_BLOCKS","infested_blocks",&[Starts("INFESTED_")]),
    ("MUSHROOM_BLOCKS","mushroom_blocks",&[Ends("MUSHROOM_BLOCK"),Add(&["MUSHROOM_STEM"])]),
    ("MUSHROOMS","",&[Tag("ITEMS_MUSHROOMS")]),
    ("MUSIC_DISCS","music_discs",&[Starts("MUSIC_DISC_")]),
    ("ORES","ores",&[Tag("ORES"),Add(&["ANCIENT_DEBRIS"])]),
    ("PISTONS","pistons",&[Contains("PISTON")]),
    ("POTATOES","potatoes",&[Ends("POTATO")]),
    ("PRESSURE_PLATES","",&[Tag("PRESSURE_PLATES")]),
    ("PRISMARINE","prismarine",&[Add(&["PRISMARINE","PRISMARINE_BRICKS","DARK_PRISMARINE"])]),
    ("PRISMARINE_SLABS","prismarine_slabs",&[Add(&["PRISMARINE_SLAB","PRISMARINE_BRICK_SLAB","DARK_PRISMARINE_SLAB"])]),
    ("PRISMARINE_STAIRS","prismarine_stairs",&[Add(&["PRISMARINE_STAIRS","PRISMARINE_BRICK_STAIRS","DARK_PRISMARINE_STAIRS"])]),
    ("PUMPKINS","pumpkins",&[Add(&["CARVED_PUMPKIN","JACK_O_LANTERN","PUMPKIN"])]),
    ("QUARTZ_BLOCKS","quartz_blocks",&[Add(&["QUARTZ_BLOCK","QUARTZ_PILLAR","CHISELED_QUARTZ_BLOCK","SMOOTH_QUARTZ"])]),
    ("RAW_FISH","raw_fish",&[Add(&["COD","PUFFERFISH","SALMON","TROPICAL_FISH"])]),
    ("RED_SANDSTONES","red_sandstones",&[Ends("RED_SANDSTONE")]),
    ("SANDSTONES","sandstones",&[Add(&["SANDSTONE","CHISELED_SANDSTONE","CUT_SANDSTONE","SMOOTH_SANDSTONE"])]),
    ("SPONGES","sponges",&[Ends("SPONGE")]),
    ("SHULKER_BOXES","",&[Tag("SHULKER_BOXES")]),
    ("SKULLS","skulls",&[Ends("_HEAD"),Ends("_SKULL"),Not(&["PISTON_HEAD"])]),
    ("SPAWN_EGGS","spawn_eggs",&[Ends("_SPAWN_EGG")]),
    ("STAINED_GLASS","stained_glass",&[Ends("_STAINED_GLASS")]),
    ("STAINED_GLASS_PANES","stained_glass_panes",&[Ends("STAINED_GLASS_PANE")]),
    ("TRAPDOORS","",&[Tag("TRAPDOORS")]),
    ("WOODEN_DOORS","",&[Tag("WOODEN_DOORS")]),
    ("WOODEN_FENCES","",&[Tag("WOODEN_FENCES")]),
    ("WOODEN_TRAPDOORS","",&[Tag("WOODEN_TRAPDOORS")]),
    ("WOODEN_GATES","wooden_gates",&[Tag("FENCE_GATES")]),
    ("PURPUR","purpur",&[Starts("PURPUR_")]),
    ("SIGNS","signs",&[Tag("ALL_SIGNS")]),
    ("TORCH","torch",&[Add(&["TORCH","WALL_TORCH"])]),
    ("REDSTONE_TORCH","redstone_torch",&[Add(&["REDSTONE_TORCH","REDSTONE_WALL_TORCH"])]),
    ("SOUL_TORCH","soul_torch",&[Add(&["SOUL_TORCH","SOUL_WALL_TORCH"])]),
    ("COPPER_TORCH","copper_torch",&[Add(&["COPPER_TORCH","COPPER_WALL_TORCH"])]),
    ("TORCHES","torches",&[Set("TORCH"),Set("REDSTONE_TORCH"),Set("SOUL_TORCH"),Set("COPPER_TORCH")]),
    ("LANTERNS","",&[Tag("LANTERNS")]),
    ("RAILS","",&[Tag("RAILS")]),
    ("SWORDS","",&[Tag("ITEMS_SWORDS")]),
    ("SHOVELS","",&[Tag("ITEMS_SHOVELS")]),
    ("PICKAXES","",&[Tag("ITEMS_PICKAXES")]),
    ("AXES","",&[Tag("ITEMS_AXES")]),
    ("HOES","",&[Tag("ITEMS_HOES")]),
    ("HELMETS","helmets",&[Tag("ITEMS_HEAD_ARMOR")]),
    ("HEAD_EQUIPPABLE","head_equippable",&[Tag("ITEMS_HEAD_ARMOR"),Tag("ITEMS_SKULLS"),Add(&["CARVED_PUMPKIN"])]),
    ("CHESTPLATES","chestplates",&[Tag("ITEMS_CHEST_ARMOR")]),
    ("CHEST_EQUIPPABLE","chest_equippable",&[Tag("ITEMS_CHEST_ARMOR"),Add(&["ELYTRA"])]),
    ("LEGGINGS","leggings",&[Tag("ITEMS_LEG_ARMOR")]),
    ("BOOTS","boots",&[Tag("ITEMS_FOOT_ARMOR")]),
    ("ARMOR","armor",&[Tag("ITEMS_HEAD_ARMOR"),Tag("ITEMS_CHEST_ARMOR"),Tag("ITEMS_LEG_ARMOR"),Tag("ITEMS_FOOT_ARMOR")]),
    ("BOWS","bows",&[Add(&["BOW","CROSSBOW"])]),
    ("THROWABLE_PROJECTILES","throwable_projectiles",&[Tag("ITEMS_EGGS"),Add(&["SNOWBALL","SPLASH_POTION","LINGERING_POTION","TRIDENT","ENDER_PEARL","EXPERIENCE_BOTTLE","FIREWORK_ROCKET","WIND_CHARGE"])]),
    ("COLORABLE","colorable",&[Tag("WOOL"),Tag("WOOL_CARPETS"),Tag("WOOL_SLABS"),Tag("WOOL_STAIRS"),Tag("CONCRETE_SLABS"),Tag("CONCRETE_STAIRS"),
        Tag("SHULKER_BOXES"),Tag("BEDS"),Tag("ITEMS_CUSHIONS"),Set("STAINED_GLASS"),Set("STAINED_GLASS_PANES")]),
    ("CORAL","coral",&[Ends("_CORAL")]),
    ("CORAL_FANS","coral_fans",&[Ends("_CORAL_FAN"),Ends("_CORAL_WALL_FAN")]),
    ("CORAL_BLOCKS","coral_blocks",&[Ends("_CORAL_BLOCK")]),
    ("ENCHANTABLE","enchantable",&[Tag("ITEMS_ENCHANTABLE_VANISHING")]),
    ("RAW_ORES","raw_ores",&[Add(&["RAW_COPPER","RAW_GOLD","RAW_IRON"])]),
    ("COMMAND_BLOCKS","command_blocks",&[Ends("COMMAND_BLOCK")]),
    ("DEEPSLATE_ORES","deepslate_ores",&[StartsEnds("DEEPSLATE_","_ORE")]),
    ("RAW_ORE_BLOCKS","raw_ore_blocks",&[Add(&["RAW_COPPER_BLOCK","RAW_GOLD_BLOCK","RAW_IRON_BLOCK"])]),
    ("OXIDIZED_COPPER_BLOCKS","oxidized_copper_blocks",&[Starts("OXIDIZED_"),Starts("WAXED_OXIDIZED_")]),
    ("WEATHERED_COPPER_BLOCKS","weathered_copper_blocks",&[Starts("WEATHERED_"),Starts("WAXED_WEATHERED_")]),
    ("EXPOSED_COPPER_BLOCKS","exposed_copper_blocks",&[Starts("EXPOSED_"),Starts("WAXED_EXPOSED_")]),
    ("UNAFFECTED_COPPER_BLOCKS","unaffected_copper_blocks",&[Starts("CUT_COPPER"),Starts("WAXED_CUT_COPPER"),Starts("WAXED_COPPER_"),Starts("COPPER_"),
        Add(&["CHISELED_COPPER","WAXED_CHISELED_COPPER"]),
        Not(&["COPPER_INGOT","COPPER_ORE","COPPER_NUGGET","COPPER_HORSE_ARMOR","COPPER_GOLEM_SPAWN_EGG","COPPER_HELMET","COPPER_CHESTPLATE","COPPER_LEGGINGS","COPPER_BOOTS",
            "COPPER_AXE","COPPER_HOE","COPPER_PICKAXE","COPPER_SHOVEL","COPPER_SWORD","COPPER_NAUTILUS_ARMOR","COPPER_SPEAR"])]),
    ("WAXED_COPPER_BLOCKS","waxed_copper_blocks",&[StartsContains("WAXED_","COPPER")]),
    ("UNWAXED_COPPER_BLOCKS","unwaxed_copper_blocks",&[Starts("EXPOSED_"),Starts("WEATHERED_"),Starts("OXIDIZED_"),Starts("CUT_COPPER"),
        Add(&["COPPER_BLOCK","CHISELED_COPPER","COPPER_DOOR","COPPER_TRAPDOOR","COPPER_GRATE","COPPER_BULB","COPPER_BARS","COPPER_TORCH","COPPER_CHEST","COPPER_CHAIN",
            "COPPER_WALL_TORCH","COPPER_LANTERN","COPPER_GOLEM_STATUE"])]),
    ("COPPER_BLOCKS","copper_blocks",&[Set("WAXED_COPPER_BLOCKS"),Set("UNWAXED_COPPER_BLOCKS")]),
    ("FULL_COPPER_BLOCKS","full_copper_blocks",&[Ends("OXIDIZED_COPPER"),Ends("WEATHERED_COPPER"),Ends("EXPOSED_COPPER"),Ends("COPPER_BLOCK"),Not(&["RAW_COPPER_BLOCK"])]),
    ("CUT_COPPER_BLOCKS","cut_copper_blocks",&[Ends("CUT_COPPER")]),
    ("CUT_COPPER_STAIRS","cut_copper_stairs",&[Ends("CUT_COPPER_STAIRS")]),
    ("CUT_COPPER_SLABS","cut_copper_slabs",&[Ends("CUT_COPPER_SLAB")]),
    ("WOODEN_TOOLS","wooden_tools",&[Tools("WOODEN")]),
    ("STONE_TOOLS","stone_tools",&[Tools("STONE")]),
    ("COPPER_TOOLS","copper_tools",&[Tools("COPPER")]),
    ("IRON_TOOLS","iron_tools",&[Tools("IRON")]),
    ("GOLDEN_TOOLS","golden_tools",&[Tools("GOLDEN")]),
    ("DIAMOND_TOOLS","diamond_tools",&[Tools("DIAMOND")]),
    ("NETHERITE_TOOLS","netherite_tools",&[Tools("NETHERITE")]),
];

const TOOLS:[&str;6]=["AXE","HOE","PICKAXE","SHOVEL","SWORD","SPEAR"];

fn mark(mask:&mut [bool],names:&[String],keep:bool,test:impl Fn(&str)->bool){
    for (slot,name) in mask.iter_mut().zip(names){if test(name){*slot=keep;}}
}

fn entry(field:&str)->Result<&'static (&'static str,&'static str,&'static [Rule])>{
    TABLE.iter().find(|entry|entry.0==field).ok_or_else(||Fault::new("java/lang/NoSuchFieldError",format!("{MATERIAL_TAGS}.{field}")))
}

impl Execution<'_>{
    fn material_tag_mask(&self,field:&str,names:&[String])->Result<Vec<bool>>{
        let mut mask=vec![false;names.len()];
        for rule in entry(field)?.2{
            let mask=&mut mask;
            match *rule{
                Tag(constant)=>{
                    let (registry,id)=tag_reference(constant);
                    let keys=(self.vm.environment.registry)(registry);
                    let tagged=self.server()?.tag_entries(registry,&id).unwrap_or_default().into_iter()
                        .filter_map(|index|keys.get(index as usize))
                        .map(|key|key.strip_prefix("minecraft:").unwrap_or(key).to_ascii_uppercase())
                        .collect::<Vec<_>>();
                    mark(mask,names,true,|name|tagged.iter().any(|tag|tag==name));
                }
                Add(list)=>mark(mask,names,true,|name|list.contains(&name)),
                Not(list)=>mark(mask,names,false,|name|list.contains(&name)),
                Starts(prefix)=>mark(mask,names,true,|name|name.starts_with(prefix)),
                Ends(suffix)=>mark(mask,names,true,|name|name.ends_with(suffix)),
                Contains(part)=>mark(mask,names,true,|name|name.contains(part)),
                NotEnds(suffix)=>mark(mask,names,false,|name|name.ends_with(suffix)),
                StartsEnds(prefix,suffix)=>mark(mask,names,true,|name|name.starts_with(prefix)&&name.ends_with(suffix)),
                StartsContains(prefix,part)=>mark(mask,names,true,|name|name.starts_with(prefix)&&name.contains(part)),
                Tools(tier)=>mark(mask,names,true,|name|name.strip_prefix(tier).and_then(|rest|rest.strip_prefix('_')).is_some_and(|tool|TOOLS.contains(&tool))),
                Set(other)=>{
                    for (slot,hit) in mask.iter_mut().zip(self.material_tag_mask(other,names)?){*slot|=hit;}
                }
            }
        }
        Ok(mask)
    }

    pub(in crate::api) fn material_tag_constant(&mut self,field:&str)->Result<Value>{
        let &(_,key,rules)=entry(field)?;
        let key=match (key,rules.first()){
            ("",Some(Tag(constant)))=>{
                let (_,id)=tag_reference(constant);
                id.rsplit_once(':').map_or(id.clone(),|(_,path)|path.to_owned())
            }
            _=>key.to_owned(),
        };
        let id=format!("paper:{key}_settag");
        let tag=self.named(SET_TAG,&id)?;
        if self.field(tag,"key")!=Value::Null{return Ok(tag);}
        let all=self.invoke(Member::new(MATERIAL,"values","()[Lorg/bukkit/Material;"),None,&[],true)?;
        let materials=self.vm.heap.values(all)?.to_vec();
        let names=materials.iter().map(|&material|self.text(material).map(str::to_owned)).collect::<Result<Vec<_>>>()?;
        let mask=self.material_tag_mask(field,&names)?;
        let values=materials.into_iter().zip(mask).filter_map(|(material,hit)|hit.then_some(material)).collect();
        let namespaced=self.key(&id)?;
        self.put(tag,"key",namespaced)?;
        self.object_mut(tag)?.data=Data::Values(values);
        Ok(tag)
    }
}
