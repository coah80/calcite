mod firework;
mod model;
mod equippable;
pub(super) mod equipment;
pub(super) mod book;
mod modifiers;
mod enchants;
mod tool;
mod trim;
mod consumable;
mod cooldown;
mod potion;
mod native;
mod magic;
pub(super) mod vanilla;
pub(super) mod view;
pub(super) use view::{CUSTOM,MINECRAFT_INVENTORY};
mod storage;
pub(super) mod containers;
pub(super) mod click;
pub use click::{InventoryClick,InventoryInput,MenuAction};
mod windows;
pub(super) mod stations;
pub(super) use windows::Window;
mod menu;
pub(super) use menu::{MENU_TYPE,SLOT,ABSTRACT};
pub(crate) use native::CRAFT_STACK;
pub(super) use native::CRAFT as CRAFT_INVENTORY;
pub(super) use native::CRAFT_GRID;
pub(super) use native::{COMPONENT as NATIVE_COMPONENT,NMS_STACK,NMS_PLAYER,HUMAN,MAIN};
mod meta;
mod meta_extra;
pub(crate) const CRAFT_META:&str="org/bukkit/craftbukkit/inventory/CraftMetaItem";
pub(crate) const CRAFT_PDC:&str="org/bukkit/craftbukkit/persistence/CraftPersistentDataContainer";
mod persistent;
mod banner;
mod block_state;
mod flags;
pub(in crate::api) mod components;

use super::PLAYER;
pub(super) use persistent::DATA_TYPE;
use calcite_nbt::{Compound,Tag};
use crate::Item;
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(crate) const STACK: &str = "org/bukkit/inventory/ItemStack";
const STACKS: &str = "[Lorg/bukkit/inventory/ItemStack;";
pub(super) const MATERIAL: &str = "org/bukkit/Material";
const INVENTORY: &str = "org/bukkit/inventory/Inventory";
const PLAYER_INVENTORY: &str = "org/bukkit/inventory/PlayerInventory";
const ITEMS: &str = "minecraft:item";
const BLOCKS: &str = "minecraft:block";

pub(super) use crate::items::material_id;
pub(super) use firework::EFFECT as FIREWORK;

pub(super) fn slot_index(name: &str, hand: i32) -> Option<i32> {
    use calcite_items::EquipmentSlot::*;
    Some(match equipment::slot(name)? {
        MainHand => hand, OffHand => 40, Head => 39, Chest => 38, Legs => 37, Feet => 36,
        Body | Saddle => return None,
    })
}

fn invalid_slot() -> Fault {
    Fault::new("java/lang/IllegalArgumentException", "invalid inventory slot or item")
}

pub fn assignable(name: &str, target: &str) -> bool {
    if stations::assignable(name,target){return true;}
    components::assignable(name,target)||view::assignable(name,target)||menu::assignable(name,target)||native::assignable(name, target) || matches!(target, INVENTORY | "org/bukkit/inventory/EntityEquipment") && name == PLAYER_INVENTORY
        || meta::assignable(name,target)||persistent::assignable(name,target)
        || name==banner::BANNER&&matches!(target,"org/bukkit/block/BlockState"|"org/bukkit/block/TileState")
}

pub(super) fn native(name:&str)->bool {
    if stations::native(name){return true;}
    matches!(name,flags::DISPLAY|flags::BUILDER)||model::native(name)||components::native(name)||containers::is_container(name)||view::recognized(name)||menu::recognized(name)||native::recognized(name) || matches!(name,magic::MAGIC|STACK|INVENTORY|PLAYER_INVENTORY|equipment::EQUIPMENT|MATERIAL|banner::BANNER|banner::PATTERN|firework::BUILDER|firework::EFFECT|meta::FACTORY|potion::DATA|equippable::COMPONENT)
        || meta::is_meta(name)||persistent::native(name)
}

pub(super) fn set_tag(container:&mut Compound,name:&str,tag:Option<Tag>) {
    if let Some(tag)=tag{
        container.remove(&format!("!{name}"));
        container.insert(name.into(),tag);
    }else{container.remove(name);}
}

impl crate::Environment {
    pub(super) fn materials(&self) -> impl Iterator<Item=&'static str> + use<> {
        let entry = self.entry_id;
        (self.registry)(BLOCKS).iter().copied().chain(
            (self.registry)(ITEMS).iter().copied().filter(move |name|entry(BLOCKS,name).is_none())
        )
    }

    pub(super) fn is_material(&self, name:&str) -> bool {
        (self.entry_id)(ITEMS,name).is_some() || (self.entry_id)(BLOCKS,name).is_some()
    }
}

impl Execution<'_> {
    pub(super) fn material(&mut self, id: &str) -> Result<Value> {
        self.registry_entry(MATERIAL,id)
    }

    fn material_lookup(&mut self,name:&str)->Result<Option<Value>>{
        let mut id=material_id(name);
        match id.as_str(){
            "minecraft:chain"=>id="minecraft:iron_chain".into(),
            "minecraft:grass"=>id="minecraft:short_grass".into(),
            _=>{}
        }
        if !self.vm.environment.is_material(&id){return Ok(None);}
        self.material(&id).map(Some)
    }

    pub(super) fn material_constant(&mut self,name:&str)->Result<Value>{
        self.material_lookup(name)?.ok_or_else(||Fault::new("java/lang/NoSuchFieldError",name))
    }

    fn material_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        let entry = self.vm.environment.entry_id;
        let result = match m.name {
            "getMaterial" if arg(args,0)?==Value::Null=>Value::Null,
            "matchMaterial" if arg(args,0)?==Value::Null=>return Err(Fault::new("java/lang/IllegalArgumentException","Name cannot be null")),
            "getMaterial" | "matchMaterial" | "valueOf" => {
                let name = self.text(arg(args, 0)?)?.to_owned();
                if let Some(material)=self.material_lookup(&name)? {
                    material
                } else if m.name == "valueOf" {
                    return Err(Fault::new("java/lang/IllegalArgumentException", name));
                } else { Value::Null }
            }
            "values" => {
                let mut materials = Vec::new();
                for id in self.vm.environment.materials() {
                    materials.push(self.material(id)?);
                }
                self.allocate("[Lorg/bukkit/Material;", Data::Values(materials))?
            }
            "getKey" | "key" => self.field(this,"registryKey"),
            "getBlockTranslationKey"|"getTranslationKey"|"translationKey"=>{
                let id=material_id(self.text(this)?);
                let block=m.name=="getBlockTranslationKey";
                if block&&entry(BLOCKS,&id).is_none(){return Ok(Some(Value::Null));}
                let key=crate::items::translation_key(&id,block);
                self.string(key)?
            }
            "getDefaultAttributeModifiers"=>self.default_modifiers(this,args)?,
            "asItemType"|"asBlockType"=>{
                let (registry,class)=if m.name=="asItemType"{(ITEMS,"org/bukkit/inventory/ItemType")}else{(BLOCKS,"org/bukkit/block/BlockType")};
                let id=material_id(self.text(this)?);
                if entry(registry,&id).is_none(){Value::Null}else{self.registry_entry(class,&id)?}
            }
            "isLegacy"=>self.text(this)?.starts_with("LEGACY_").into(),
            "isAir" => matches!(self.text(this)?, "AIR" | "CAVE_AIR" | "VOID_AIR").into(),
            "isItem" | "isBlock" => {
                let registry = if m.name == "isItem" { ITEMS } else { BLOCKS };
                entry(registry, &material_id(self.text(this)?)).is_some().into()
            }
            "getMaxStackSize"|"getMaxDurability"|"isEdible"=>item_property(material_id(self.text(this)?),m.name),
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    pub(super) fn item_value(&mut self, item: Item) -> Result<Value> {
        self.allocate(CRAFT_STACK, Data::Item(Box::new(item)))
    }

    pub(crate) fn item_data(&self, value: Value) -> Result<&Item> {
        let handle=self.stack_handle(value)?;
        match &self.object(handle.unwrap_or(value))?.data {
            Data::Item(item) => Ok(item),
            _ => Err(invalid_slot()),
        }
    }

    fn stack_handle(&self,value:Value)->Result<Option<Value>>{
        if self.vm.heap.class(value)?!=CRAFT_STACK{return Ok(None);}
        let handle=self.field(value,"handle");
        Ok((handle!=Value::Null).then_some(handle))
    }

    pub(in crate::api) fn replace_item(&mut self,value:Value,item:Item)->Result<()>{
        if self.field(value,"liveCustomTag")!=Value::Null{self.put(value,"liveCustomTag",Value::Null)?;}
        if let Some(handle)=self.stack_handle(value)?{
            if self.vm.heap.class(handle)?!=NMS_STACK{return Err(invalid_slot());}
            if handle!=self.empty_native_stack()?{
                self.sync_stack(handle,&item)?;
                self.vm.heap.reserve(item.encoded.len()+item.kind.len())?;
                self.object_mut(handle)?.data=Data::Item(Box::new(item.clone()));
            }else{self.put(value,"handle",Value::Null)?;}
        }
        self.sync_stack(value,&item)?;
        self.vm.heap.reserve(item.encoded.len() + item.kind.len())?;
        self.object_mut(value)?.data=Data::Item(Box::new(item));
        Ok(())
    }

    pub(super) fn set_item_data(&mut self,value:Value,components:&Compound)->Result<()>{
        let mut item=self.item_data(value)?.clone();
        item.set_components(components)?;
        self.replace_item(value,item)
    }

    fn item_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Null};
        if m.name!="<init>"{self.refresh_stack(this)?;}
        let result = match m.name {
            "<init>" | "of" | "empty" => {
                let item = if m.name == "empty" {
                    Item::empty()
                } else if m.descriptor.starts_with("(Lorg/bukkit/inventory/ItemStack;") {
                    self.item_data(arg(args, 0)?)?.clone()
                } else {
                    let kind = material_id(self.text(arg(args, 0)?)?);
                    let amount = args.get(1).copied().unwrap_or(Int(1)).int()?;
                    Item { kind, amount, encoded: Vec::new() }
                };
                if this == Null {
                    self.item_value(item)?
                } else {
                    self.replace_item(this,item)?;
                    Null
                }
            }
            "addUnsafeEnchantments"=>{
                for (enchantment,level) in self.map_items(arg(args,0)?)?{
                    self.item_meta(Member::new(STACK,"addUnsafeEnchantment","(Lorg/bukkit/enchantments/Enchantment;I)V"),this,&[enchantment,self.field(level,"value")])?;
                }
                Null
            }
            "damage"=>{
                let item=self.item_data(this)?.clone();
                if item.is_empty(){return Ok(Some(this));}
                let player=match args.get(1).copied(){
                    Some(owner) if self.vm.heap.class(owner).ok()==Some(PLAYER)=>Some(self.id(owner)?),
                    _=>None,
                };
                let damaged=self.server_mut()?.damage_item(player,&item,arg(args,0)?.int()?)
                    .ok_or_else(||Fault::new("java/lang/IllegalArgumentException","cannot damage this stack"))?;
                self.replace_item(this,damaged)?;
                this
            }
            "getData"|"getDataOrDefault"|"getDataTypes"|"hasData"|"isDataOverridden"|"setData"|"unsetData"|"resetData"|"copyDataFrom"
                if matches!(m.name,"getDataTypes"|"copyDataFrom")||m.descriptor.starts_with("(Lio/papermc/paper/datacomponent/")=>self.stack_components(m,this,args)?,
            "getTranslationKey"|"translationKey"=>{
                let key=crate::items::translation_key(&self.item_data(this)?.kind,false);
                self.string(key)?
            }
            "asHoverEvent"=>self.item_hover(this,args.first().copied())?,
            "getType" => self.material(&self.item_data(this)?.kind.clone())?,
            "getAmount" => Int(self.item_data(this)?.amount),
            "getMaxStackSize" => Int(self.item_data(this)?.max_stack_size()),
            "isEmpty" => self.item_data(this)?.is_empty().into(),
            "isSimilar" => {
                let item = self.item_data(this)?;
                if let Ok(other)=self.item_data(arg(args,0)?){
                    item.similar(other).into()
                }else{false.into()}
            }
            "setAmount" | "setType" | "withType" | "add" | "subtract" | "asQuantity" | "asOne" => {
                let mut item = self.item_data(this)?.clone();
                let amount = || args.first().copied().unwrap_or(Int(1)).int();
                match m.name {
                    "add" => item.amount = item.amount.saturating_add(amount()?).min(item.max_stack_size()),
                    "subtract" => item.amount = item.amount.saturating_sub(amount()?).max(0),
                    "setType" | "withType" => item.kind = material_id(self.text(arg(args, 0)?)?),
                    _ => item.amount = amount()?,
                }
                if m.name.starts_with("as")||m.name=="withType" { self.item_value(item)? } else {
                    self.replace_item(this,item)?;
                    if m.result() == "V" { Null } else { this }
                }
            }
            _ => return self.stack_meta(m,this,args),
        };
        Ok(Some(result))
    }

    pub(super) fn inventory_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Int;
        if let Some(value)=self.station_api(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=self.click_api(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=self.view_api(m,this,args)?{return Ok(Some(value));}
        if let Some(value)=self.menu_api(m,this,args)?{return Ok(Some(value));}
        if matches!(self.vm.heap.class(this).ok(), Some(CRAFT_INVENTORY | native::CRAFT_GRID))
            && self.field(this, "menuId") != Value::Null
            && !matches!(m.name, "getInventory" | "getViewers" | "getHolder" | "getMatrix" | "setMatrix" | "getResult" | "setResult" | "getRecipe")
            && let Some(value) = self.storage_api(m, this, args)?
        {
            return Ok(Some(value));
        }
        if let Some(value)=self.native_inventory(m,this,args)?{return Ok(Some(value));}
        let class = self.vm.heap.class(this).unwrap_or(m.class);
        match class {
            ty if m.name=="getPersistentDataContainer" && self.is_entity_class(ty) => return self.holder_data_view(this).map(Some),
            magic::MAGIC=>return self.magic_numbers(m,args),
            "org/bukkit/inventory/ItemType"|"org/bukkit/inventory/ItemType$Typed" if matches!(m.name,"getMaxStackSize"|"getMaxDurability"|"isEdible")=>{
                return Ok(Some(item_property(self.text(self.field(this,"registryKey"))?.to_owned(),m.name)));
            }
            "org/bukkit/block/BlockType"|"org/bukkit/block/BlockType$Typed" if matches!(m.name,"hasItemType"|"getItemType")=>{
                let key=self.text(self.field(this,"registryKey"))?;
                let item=calcite_data::Block::from_name(key).map_or(0,|block|block.item());
                let name=calcite_data::registry(ITEMS).and_then(|items|items.name_of(item as usize)).filter(|_|item!=0);
                return Ok(Some(match (m.name,name){
                    ("hasItemType",name)=>name.is_some().into(),
                    (_,Some(name))=>self.registry_entry("org/bukkit/inventory/ItemType",name)?,
                    (_,None)=>return Err(Fault::new("java/lang/IllegalStateException","The block type has no item type")),
                }));
            }
            "org/bukkit/inventory/ItemType"|"org/bukkit/inventory/ItemType$Typed" if m.name=="createItemStack"=>{
                let amount=args.first().copied().unwrap_or(Int(1)).int()?;
                let kind=self.text(self.field(this,"registryKey"))?.to_owned();
                return self.item_value(Item{kind,amount,encoded:Vec::new()}).map(Some);
            }
            MATERIAL => return self.material_api(m, this, args),
            STACK => return self.item_api(m, this, args),
            meta::FACTORY => return self.item_factory(m,this,args),
            super::SERVER|super::BUKKIT|super::CRAFT_SERVER if m.name=="getItemFactory"=>return Ok(Some(self.named(meta::FACTORY,"items")?)),
            ty if meta::is_meta(ty)=>return self.item_meta(m,this,args),
            ty if persistent::native(ty)=>return self.persistent_data(m,this,args),
            modifiers::ATTRIBUTES|modifiers::BUILDER=>return self.modifier_component(m,this,args),
            enchants::VALUE|enchants::BUILDER=>return self.enchantments_api(m,this,args),
            tool::VALUE|tool::BUILDER|tool::RULE=>return self.tool_api(m,this,args),
            trim::ARMOR|trim::VALUE|trim::BUILDER=>return self.trim_api(m,this,args),
            consumable::VALUE|consumable::BUILDER=>return self.consumable_api(m,this,args),
            cooldown::VALUE|cooldown::BUILDER=>return self.use_cooldown_api(m,this,args),
            components::LORE|components::LORE_BUILDER=>return self.lore_api(m,this,args),
            potion::CONTENTS_VALUE|potion::CONTENTS_BUILDER=>return self.potion_contents_api(m,this,args),
            potion::DATA=>return self.potion_data_api(m,this,args),
            super::profiles::RESOLVABLE|super::profiles::RESOLVABLE_BUILDER=>return self.resolvable_profile_api(m,this,args),
            flags::DISPLAY|flags::BUILDER=>return self.display_api(m,this,args),
            ty if model::native(ty)=>return self.custom_model(m,this,args),
            equippable::COMPONENT=>return self.equippable_api(m,this,args),
            firework::BUILDER|firework::EFFECT=>return self.firework(m,this,args),
            banner::BANNER|banner::PATTERN=>return self.banner(m,this,args),
            banner::LAYERS|banner::LAYERS_BUILDER=>return self.pattern_layers_api(m,this,args),
            PLAYER if matches!(m.name, "getInventory" | "getEquipment" | "getEnderChest") => {
                let uuid = self.id(this)?;
                let ender = m.name == "getEnderChest";
                let inv = self.allocate(if ender { INVENTORY } else { PLAYER_INVENTORY }, Data::Id(uuid))?;
                self.put(inv, "base", Int(if ender { 200 } else { 0 }))?;
                return Ok(Some(inv));
            }
            ty if m.name == "getEquipment" && self.vm.classes.entities.assignable(ty, "org/bukkit/entity/LivingEntity") => {
                return self.allocate(equipment::EQUIPMENT, Data::Id(self.id(this)?)).map(Some);
            }
            equipment::EQUIPMENT => return self.equipment_api(m,this,args),
            PLAYER_INVENTORY if m.name.ends_with("DropChance") => return self.equipment_api(m,this,args),
            PLAYER if matches!(m.name, "getItemInHand" | "setItemInHand" | "updateInventory") => (),
            PLAYER_INVENTORY | INVENTORY | view::CUSTOM => (),
            _ if m.class == STACK => return self.item_api(m, this, args),
            _ => return Ok(None),
        }
        self.storage_api(m,this,args)
    }
}

fn item_property(kind:String,name:&str)->Value{
    let item=Item{kind,amount:1,encoded:Vec::new()};
    match name{
        "getMaxDurability"=>Value::Int(item.stack().map_or(0,|stack|stack.max_damage_or_zero() as i16 as i32)),
        "isEdible"=>item.stack().is_some_and(|stack|stack.food().is_some()).into(),
        _=>Value::Int(item.max_stack_size()),
    }
}
