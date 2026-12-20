use calcite_items::ItemStack;
use calcite_nbt::{Accounter, Compound, NbtError, Tag, read_named, write_named};

pub(crate) fn material_id(name:&str)->String{
    let lowered=name.to_ascii_lowercase();
    if lowered.contains(':'){lowered}else{format!("minecraft:{lowered}")}
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub kind: String,
    pub amount: i32,
    pub encoded: Vec<u8>,
}

pub(crate) fn translation_key(kind:&str,block:bool)->String{
    if !block{
        let item=Item{kind:kind.into(),amount:1,encoded:Vec::new()};
        if let Some(Tag::Compound(name))=item.stack().and_then(|s|s.default_item_name())
            &&let Some(key)=name.string("translate"){
            return key.into();
        }
    }
    let prefix=if block||calcite_data::entry_id("minecraft:block",kind).is_some(){"block"}else{"item"};
    format!("{prefix}.{}",kind.replace([':','/'],"."))
}

impl Item {
pub fn stack(&self) -> Option<ItemStack> {
    if self.is_empty() || self.amount > 99 { return None; }
    let id = calcite_data::entry_id("minecraft:item", &self.kind)?;
    if self.encoded.is_empty() {
        return Some(ItemStack::new(id, self.amount, Default::default()));
    }
    ItemStack::decode_reported(&Tag::Compound(self.to_nbt().ok()?)).into_result().ok()
}

pub fn from_stack(stack:&ItemStack)->Option<Item>{
    let kind = calcite_data::registry("minecraft:item")?.name_of(stack.item as usize)?.to_owned();
    let mut item=Item {kind,amount:stack.count,encoded:Vec::new()};
    if !stack.patch.0.is_empty() && let Tag::Compound(root)=stack.encode()
        && let Some(components)=root.compound("components") {
        item.set_components(components).ok()?;
    }
    Some(item)
}

    pub(crate) fn max_stack_size(&self)->i32{
        let stack=if self.amount>99{
            let mut one=self.clone();
            one.amount=1;
            one.stack()
        }else{self.stack()};
        stack.map_or(0,|stack|stack.max_stack_size())
    }

    pub(crate) fn canonical(&self)->Option<Self>{
        if self.is_empty(){return Some(Self::empty());}
        Self::from_stack(&self.stack()?)
    }

    pub fn empty() -> Self {
        Self { kind: "minecraft:air".into(), amount: 0, encoded: Vec::new() }
    }

    pub fn components(&self) -> Result<Compound,NbtError> {
        if self.encoded.is_empty() { return Ok(Compound::new()); }
        read_named(&self.encoded, &mut Accounter::with_max_depth(2 << 20, 64))
    }

    pub fn set_components(&mut self,components:&Compound) -> Result<(),NbtError> {
        let mut bytes=Vec::new();
        if !components.is_empty() && (!write_named(components,&mut bytes).is_empty() || bytes.len() > 2 << 20) {
            return Err(NbtError::TooBig);
        }
        if !bytes.is_empty(){
            read_named(&bytes,&mut Accounter::with_max_depth(2 << 20,64))?;
        }
        self.encoded=bytes;
        Ok(())
    }

    pub(crate) fn from_nbt(data:&Compound)->crate::vm::Result<Self>{
        let kind=material_id(data.string("id").ok_or_else(||crate::vm::Fault::invalid("item has no id"))?);
        let mut item=Self{kind,amount:data.int("count").unwrap_or(1),encoded:Vec::new()};
        if !(0..=99).contains(&item.amount){return Err(crate::vm::Fault::invalid("invalid item count"));}
        if let Some(components)=data.compound("components"){item.set_components(components)?;}
        Ok(item)
    }

    pub fn to_nbt(&self) -> Result<Compound,NbtError> {
        let mut root=Compound::new();
        root.insert("id".into(),Tag::String(self.kind.clone()));
        root.insert("count".into(),Tag::Int(self.amount));
        if !self.encoded.is_empty(){root.insert("components".into(),Tag::Compound(self.components()?));}
        Ok(root)
    }

    pub(crate) fn same_stack(&self,other:&Self)->bool{
        if self.similar(other){return true;}
        if self.kind!=other.kind{return false;}
        let (Some(mut old),Some(new))=(self.stack(),other.stack())else{return false;};
        if !old.is_damageable()||!new.is_damageable(){return false;}
        old.set_damage_value(new.damage_value());
        old.same_item_same_components(&new)
    }

    pub(crate) fn similar(&self,other:&Self)->bool{
        self.kind==other.kind&&(self.encoded==other.encoded||
            self.components().ok().zip(other.components().ok()).is_some_and(|(a,b)|a==b))
    }

    pub fn is_empty(&self) -> bool {
        self.amount <= 0 || self.kind == "minecraft:air"
    }
}

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct MenuSlot{
    pub item:Item,
    pub pickup:bool,
    pub place:bool,
    pub limit:i32,
}

pub enum MenuSpec {
    Storage(&'static str),
    Station(&'static str,[i32;3]),
    Merchant(Vec<calcite_items::MerchantOffer>),
}

pub enum CraftingEdit {
    Matrix(Vec<Option<ItemStack>>),
    Slot(usize, Option<ItemStack>),
}

pub trait Inventory {
    fn crafting_menu(&self, player: u128) -> Option<(i32, usize)>;
    fn crafting_item(&self, player: u128, menu: i32, slot: usize) -> Option<Item>;
    fn edit_crafting(&mut self, player: u128, menu: i32, change: CraftingEdit) -> bool;
    fn potion_contents(&self,item:&Item)->(i32,Vec<crate::PotionEffect>);
    fn damage_item(&mut self,owner:Option<u128>,item:&Item,amount:i32)->Option<Item>;
    fn parse_predicate(&self,input:&str,block:bool)->Result<usize,String>;
    fn parse_item(&self,input:&str)->Result<(Item,usize),String>;
    fn next_menu_id(&mut self, player:u128) -> i32;
    fn open_inventory(&mut self,player:u128,menu:i32,title:&crate::Message,slots:&[MenuSlot],spec:MenuSpec)->bool;
    fn open_trading(&mut self,player:u128,merchant:u128)->Option<i32>;
    fn trade_uses(&self,player:u128,menu:i32)->Option<Vec<i32>>;
    fn retitle_inventory(&mut self,player:u128,menu:i32,title:&crate::Message)->bool;
    fn menu_items(&self,player:u128,menu:i32)->Option<Vec<Item>>;
    fn menu_slot(&self, player: u128, menu: i32, raw: i32) -> Option<Item>;
    fn set_menu_slot(&mut self, player: u128, menu: i32, raw: i32, item: &Item) -> bool;
    fn update_inventory(&mut self,player:u128,menu:i32,slots:&[MenuSlot],force:bool)->bool;
    fn close_inventory(&mut self,player:u128);
    fn slot_overlay(&mut self,player:u128,menu:i32,slot:i32,item:&Item);

    fn selected_slot(&self, player: u128) -> i32;
    fn item(&self, player: u128, slot: i32) -> Option<Item>;
    fn set_item(&mut self, player: u128, slot: i32, item: &Item) -> bool;
    fn add_item(&mut self, player: u128, item: &Item) -> i32;
    fn sync_inventory(&mut self, player: u128);
}
