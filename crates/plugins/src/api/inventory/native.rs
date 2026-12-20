use super::{INVENTORY, PLAYER, STACK, STACKS, invalid_slot};
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use crate::{Item, Sender};

pub(in crate::api) const NMS_PLAYER: &str="net/minecraft/server/level/ServerPlayer";
pub(in crate::api) const HUMAN: &str="net/minecraft/world/entity/player/Player";
pub(in crate::api) const MAIN: &str="net/minecraft/world/entity/player/Inventory";
const ENDER: &str="net/minecraft/world/inventory/PlayerEnderChestContainer";
const MENU: &str="net/minecraft/world/inventory/InventoryMenu";
const CRAFTING: &str="net/minecraft/world/inventory/CraftingContainer";
const CRAFTING_API: &str = "org/bukkit/inventory/CraftingInventory";
const CONTAINER: &str="net/minecraft/world/Container";
pub(in crate::api) const NMS_STACK: &str="net/minecraft/world/item/ItemStack";
const CONTENTS: &str="net/minecraft/core/NonNullList";
pub(crate) const CRAFT_STACK: &str="org/bukkit/craftbukkit/inventory/CraftItemStack";
pub(in crate::api) const CRAFT: &str="org/bukkit/craftbukkit/inventory/CraftInventory";
pub(in crate::api) const CRAFT_GRID: &str="org/bukkit/craftbukkit/inventory/CraftInventoryCrafting";
const CHAT: &str="org/bukkit/craftbukkit/util/CraftChatMessage";
pub(in crate::api) const COMPONENT: &str="net/minecraft/network/chat/Component";

pub(super) fn recognized(ty:&str)->bool{
    matches!(ty,NMS_PLAYER|HUMAN|MAIN|ENDER|MENU|CRAFTING|CONTAINER|NMS_STACK|CONTENTS|CRAFT_STACK|CRAFT|CRAFT_GRID|CRAFTING_API|CHAT|COMPONENT)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    match name{
        NMS_PLAYER=>matches!(target,HUMAN|"net/minecraft/world/entity/LivingEntity"|"net/minecraft/world/entity/Entity"),
        MAIN|ENDER|CRAFTING=>target==CONTAINER,
        MENU=>target=="net/minecraft/world/inventory/AbstractContainerMenu",
        CRAFT_GRID=>matches!(target,CRAFT|INVENTORY|CRAFTING_API),
        CRAFTING_API=>target==INVENTORY,
        CRAFT=>target==INVENTORY,
        CRAFT_STACK=>target==STACK,
        CONTENTS=>matches!(target,"java/util/List"|"java/util/Collection"|"java/lang/Iterable"|"java/util/AbstractList"),
        _=>false,
    }
}

fn slots(ty:&str)->Option<std::ops::Range<i32>>{
    Some(match ty{
        MAIN=>0..41,
        ENDER=>200..227,
        CRAFTING=>500..504,
        _=>return None,
    })
}

impl Execution<'_>{
    pub(in crate::api) fn empty_native_stack(&mut self)->Result<Value>{
        let empty=self.named(NMS_STACK,"EMPTY")?;
        if !matches!(self.object(empty)?.data,Data::Item(_)){
            self.replace_item(empty,Item::empty())?;
        }
        Ok(empty)
    }

    pub(in crate::api) fn native_stack(&mut self,item:Item)->Result<Value>{
        if item.is_empty(){self.empty_native_stack()}else{self.allocate(NMS_STACK,Data::Item(Box::new(item)))}
    }

    pub(super) fn native_read(&mut self,id:u128,index:i32)->Result<Value>{
        self.linked_stack(id,index,true,true)
    }

    fn update_stack(&mut self,value:Value,item:Item)->Result<()>{
        if value!=self.empty_native_stack()?{self.replace_item(value,item)?;}
        Ok(())
    }

    pub(in crate::api) fn native_player(&mut self,player:Value)->Result<Value>{
        let cached=self.field(player,"handle");
        if cached!=Value::Null{return Ok(cached);}
        let id=self.id(player)?;
        let handle=self.allocate(NMS_PLAYER,Data::Id(id))?;
        let menu=self.allocate(MENU,Data::Id(id))?;
        let connection=self.allocate(super::super::packets::CONNECTION,Data::Id(id))?;
        self.put(handle,"connection",connection)?;
        self.put(handle,"inventoryMenu",menu)?;
        self.put(handle,"containerMenu",menu)?;
        let saved=self.field(player,"sessionLocation");
        self.put(handle,"sessionLocation",saved)?;
        self.put(player,"handle",handle)?;
        Ok(handle)
    }

    fn native_container(&mut self,id:u128,kind:&str)->Result<Value>{
        let player=self.sender(Sender::Player(id))?;
        let handle=self.native_player(player)?;
        let cached=self.field(handle,kind);
        if cached!=Value::Null{return Ok(cached);}
        let container=self.allocate(kind,Data::Id(id))?;
        self.put(container,"player",handle)?;
        self.put(handle,kind,container)?;
        Ok(container)
    }

    pub(super) fn crafting_grid(&mut self,id:u128,menu:i32,size:usize)->Result<Value>{
        let grid=self.native_container(id,CRAFTING)?;
        let inv = self.allocate(CRAFT_GRID, Data::Id(id))?;
        let kind = self.enum_value(super::view::TYPE, "CRAFTING")?;
        self.put(inv, "type", kind)?;
        self.put(inv, "size", Value::Int(size as i32 + 1))?;
        self.put(inv, "menuId", Value::Int(menu))?;
        self.put(inv, "menu", Value::Int(menu))?;
        self.put(inv, "matrixSize", Value::Int(size as i32))?;
        self.put(inv,"inventory",grid)?;
        Ok(inv)
    }

    fn crafting_stack(&self, value: Value) -> Result<Option<calcite_items::ItemStack>> {
        if value == Value::Null { return Ok(None); }
        let item = self.item_data(value)?;
        if item.is_empty() { return Ok(None); }
        item.stack().map(Some).ok_or_else(invalid_slot)
    }

    fn crafting_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Value> {
        let id = self.id(self.field(this,"inventory"))?;
        let menu = self.field(this,"menu").int()?;
        let size = self.field(this,"matrixSize").int()? as usize;
        let index = || -> Result<usize> {
            if m.name.ends_with("Result") { return Ok(0); }
            let index=arg(args,0)?.int()? as usize;
            (index<=size).then_some(index).ok_or_else(invalid_slot)
        };
        let edit = match m.name {
            "getSize" => return Ok(Value::Int(size as i32 + 1)),
            "getMatrix" => {
                let mut items = Vec::with_capacity(size);
                for i in 1..=size {
                    let item = self.server()?.crafting_item(id,menu,i).ok_or_else(invalid_slot)?;
                    items.push(self.item_value(item)?);
                }
                return self.allocate(STACKS,Data::Values(items));
            }
            "getItem" | "getResult" => {
                let item = self.server()?.crafting_item(id,menu,index()?).ok_or_else(invalid_slot)?;
                if item.is_empty() { return Ok(Value::Null); }
                return self.item_value(item);
            }
            "setMatrix" => {
                let values = self.vm.heap.values(arg(args,0)?)?;
                if values.len() > size { return Err(crate::api::location::illegal(format!("expected at most {size} crafting ingredients"))); }
                let mut items = Vec::with_capacity(values.len());
                for &value in values.iter() { items.push(self.crafting_stack(value)?); }
                crate::CraftingEdit::Matrix(items)
            }
            _ => crate::CraftingEdit::Slot(index()?,self.crafting_stack(arg(args,args.len()-1)?)?),
        };
        if !self.server_mut()?.edit_crafting(id,menu,edit) { return Err(invalid_slot()); }
        Ok(Value::Null)
    }

    fn container_method(&mut self,m:Member<'_>,this:Value,args:&[Value],range:std::ops::Range<i32>)->Result<Option<Value>>{
        use Value::{Int,Null};
        let id=self.id(this)?;
        let slot=||{
            let index=arg(args,0)?.int()?;
            if (0..range.len() as i32).contains(&index){Ok(range.start+index)}else{Err(invalid_slot())}
        };
        Ok(Some(match m.name{
            "getContainerSize"|"size"=>Int(range.len() as i32),
            "getMaxStackSize"=>Int(64),
            "getItem"|"get"=>self.native_read(id,slot()?)?,
            "setItem"|"set"=>{
                let index=slot()?;
                let old=if m.name=="set"{self.native_read(id,index)?}else{Null};
                self.write_slot(id,index,arg(args,1)?)?;
                old
            }
            "getContents"=>{
                let list=self.field(this,"contents");
                if list!=Null{list}else{
                    let list=self.allocate(CONTENTS,Data::Id(id))?;
                    self.put(list,"container",this)?;
                    self.put(this,"contents",list)?;
                    list
                }
            }
            "isEmpty"=>{
                let server=self.server()?;
                range.into_iter().all(|i|server.item(id,i).is_none()).into()
            }
            "clearContent"|"clear"=>{
                for index in range{if self.server()?.item(id,index).is_some(){self.write_slot(id,index,Null)?;}}
                Null
            }
            "setChanged"=>{self.server_mut()?.sync_inventory(id);Null}
            "add" if range.start==0&&args.len()==1=>{
                let stack=arg(args,0)?;
                let mut item=self.item_data(stack)?.clone();
                if item.is_empty(){return Ok(Some(false.into()));}
                let before=item.amount;
                item.amount=self.server_mut()?.add_item(id,&item);
                let added=item.amount<before;
                self.update_stack(stack,item)?;
                added.into()
            }
            "iterator"|"toArray"|"stream"|"listIterator"|"contains"|"forEach"=>{
                let items=range.map(|i|self.native_read(id,i)).collect::<Result<_>>()?;
                let list=self.allocate("java/util/ArrayList",Data::Values(items))?;
                self.virtual_call(list,m.name,m.descriptor,args)?
            }
            _=>return Ok(None),
        }))
    }

    pub(crate) fn native_list(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let container=self.field(this,"container");
        if container==Value::Null{return Ok(None);}
        if let Some(range)=slots(self.vm.heap.class(container)?){return self.container_method(m,container,args,range);}
        Ok(None)
    }

    fn native_item_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        self.refresh_stack(this)?;
        let mut item=self.item_data(this)?.clone();
        Ok(Some(match m.name{
            "getItem"=>self.named(super::super::registry::game::ITEM,&item.kind)?,
            "is" if self.vm.heap.class(arg(args,0)?).ok()==Some("net/minecraft/tags/TagKey")=>{
                let tag=arg(args,0)?;
                let registry=self.text(self.field(tag,"registry"))?;
                let entries=self.server()?.tag_entries(registry,self.text(tag)?).unwrap_or_default();
                (self.vm.environment.entry_id)(registry,&item.kind).is_some_and(|id|entries.contains(&id)).into()
            }
            "is" if m.descriptor=="(Ljava/lang/Object;)Z"=>(arg(args,0)?==self.named(super::super::registry::game::ITEM,&item.kind)?).into(),
            "getCount"=>Int(item.amount),
            "getMaxStackSize"=>Int(item.max_stack_size()),
            "isEmpty"=>item.is_empty().into(),
            "copy"=>self.native_stack(item)?,
            "copyWithCount"=>{item.amount=arg(args,0)?.int()?;self.native_stack(item)?}
            "getBukkitStack"|"asBukkitMirror"|"asBukkitCopy"=>self.item_value(item)?,
            "setCount"|"grow"|"shrink"|"split"=>{
                let n=arg(args,0)?.int()?;
                let taken=n.clamp(0,item.amount.max(0));
                item.amount=match m.name{
                    "setCount"=>n,
                    "grow"=>item.amount.saturating_add(n),
                    "shrink"=>item.amount.saturating_sub(n),
                    _=>item.amount-taken,
                };
                self.update_stack(this,item.clone())?;
                if m.name=="split"{item.amount=taken;self.native_stack(item)?}else{Null}
            }
            _=>return Ok(None),
        }))
    }

    pub(super) fn native_inventory(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let class=self.vm.heap.class(this).unwrap_or(m.class);
        let first=||arg(args,0);
        if let Some(range)=slots(class){return self.container_method(m,this,args,range);}
        if class==CRAFT_GRID && matches!(self.object(this)?.data,Data::Values(_)){
            return Ok(Some(match m.name{
                "getRecipe"=>self.field(this,"recipe"),
                "getResult"=>self.vm.heap.values(this)?[0],
                "setResult"=>{self.vm.heap.values_mut(this)?[0]=first()?;Null}
                "getMatrix"=>self.allocate(STACKS,Data::Values(self.vm.heap.values(this)?[1..].to_vec()))?,
                "setMatrix"=>{
                    let matrix=self.vm.heap.values(first()?)?.to_vec();
                    let slots=&mut self.vm.heap.values_mut(this)?[1..];
                    if matrix.len()>slots.len(){return Err(invalid_slot());}
                    slots[..matrix.len()].copy_from_slice(&matrix);
                    slots[matrix.len()..].fill(Null);
                    Null
                }
                "getViewers"=>self.list(vec![self.field(this,"holder")])?,
                _=>return self.storage_api(m,this,args),
            }));
        }
        let result=match (class,m.name){
            (PLAYER,"getHandle")=>self.native_player(this)?,
            (NMS_PLAYER,"nextContainerCounter")=>{let id=self.id(this)?;Int(self.server_mut()?.next_menu_id(id))}
            (NMS_PLAYER,"getInventory")=>self.native_container(self.id(this)?,MAIN)?,
            (NMS_PLAYER,"getEnderChestInventory")=>self.native_container(self.id(this)?,ENDER)?,
            (MENU,"getCraftSlots")=>self.native_container(self.id(this)?,CRAFTING)?,
            (MENU,"getCarried")=>self.native_read(self.id(this)?,499)?,
            (MENU,"setCarried")=>{self.write_slot(self.id(this)?,499,first()?)?;Null}
            (MENU,"slotsChanged"|"broadcastChanges")=>{let id=self.id(this)?;self.server_mut()?.sync_inventory(id);Null}
            (CONTENTS,"withSize")=>{
                let len=first()?.int()?;
                let fill=arg(args,1)?;
                if !(0..=65536).contains(&len)||fill==Null{return Err(invalid_slot());}
                self.allocate(CONTENTS,Data::Values(vec![fill;len as usize]))?
            }
            (CONTENTS,_) if self.field(this,"container")!=Null=>return self.native_list(m,this,args),
            (CONTENTS,_)=>return self.library(Member::new("java/util/ArrayList",m.name,m.descriptor),this,args),
            (NMS_STACK,_) if this!=Null=>return self.native_item_method(m,this,args),
            (CRAFT_STACK,"asCraftMirror"|"asBukkitMirror"|"asBukkitCopy"|"asCraftCopy"|"asNMSCopy")=>{
                let value=first()?;
                let item=if value==Null{Item::empty()}else{self.item_data(value)?.clone()};
                match m.name{
                    "asNMSCopy"=>self.native_stack(item)?,
                    "asBukkitCopy"=>self.item_value(item)?,
                    _=>{
                        let stack=self.allocate(CRAFT_STACK,Data::Item(Box::new(item)))?;
                        if m.name.ends_with("Mirror"){self.put(stack,"handle",value)?;}
                        stack
                    }
                }
            }
            (CRAFT_STACK,"getItemMeta"|"setItemMeta"|"hasItemMeta") if this==Null&&self.vm.heap.class(first()?).ok()==Some(NMS_STACK)=>{
                let handle=first()?;
                let item=self.item_data(handle)?.clone();
                let mirror=self.item_value(item)?;
                let descriptor=match m.name{"getItemMeta"=>"()Lorg/bukkit/inventory/meta/ItemMeta;","hasItemMeta"=>"()Z",_=>"(Lorg/bukkit/inventory/meta/ItemMeta;)Z"};
                let result=self.virtual_call(mirror,m.name,descriptor,&args[1..])?;
                if m.name=="setItemMeta"{
                    let item=self.item_data(mirror)?.clone();
                    self.update_stack(handle,item)?;
                }
                result
            }
            (CRAFT_STACK,_)=>return self.item_api(m,this,args),
            (CHAT,"fromString")=>{
                let text=self.text(first()?)?.to_owned();
                let parts=text.split('\n').map(|line|self.allocate(COMPONENT,Data::Rich(Box::new(crate::Message::legacy(line,'§'))))).collect::<Result<_>>()?;
                self.allocate("[Lnet/minecraft/network/chat/Component;",Data::Values(parts))?
            }
            (CHAT,"fromStringOrNull")=>{
                let value=first()?;
                if value==Null||self.text(value)?.is_empty(){Null}else{
                    let message=self.message(value)?;
                    self.allocate(COMPONENT,Data::Rich(Box::new(message)))?
                }
            }
            (COMPONENT,"literal"|"empty"|"translatable"|"translatableWithFallback") if this==Null=>{
                let message=match m.name{
                    "literal"=>crate::Message::literal(self.text(first()?)?),
                    "empty"=>crate::Message::literal(""),
                    _=>{
                        let key=self.text(first()?)?.to_owned();
                        let fallback=if m.name=="translatable"{None}else{Some(self.text(arg(args,1)?)?.to_owned())};
                        let start=usize::from(fallback.is_some())+1;
                        let mut arguments=Vec::new();
                        if let Some(&values)=args.get(start){
                            for value in self.iterable_items(values)?{
                                arguments.push(if self.vm.heap.class(value).ok()==Some("java/lang/String"){
                                    crate::Message::literal(self.text(value)?)
                                }else{self.message(value)?});
                            }
                        }
                        crate::Message::content(crate::message::Content::Language{key,fallback,arguments})
                    }
                };
                self.allocate(COMPONENT,Data::Rich(Box::new(message)))?
            }
            (COMPONENT,"getString")=>{
                let msg=self.message(this)?;
                self.string(msg.text().to_owned())?
            }
            (_, "<init>") if m.class==CRAFT=>{
                self.put(this,"inventory",first()?)?;
                Null
            }
            (CRAFT_GRID, "getSize"|"getMatrix"|"setMatrix"|"getItem"|"setItem"|"getResult"|"setResult") => self.crafting_api(m,this,args)?,
            _ if matches!(class,CRAFT|CRAFT_GRID)||m.class==CRAFT=>{
                let inventory=self.field(this,"inventory");
                match m.name{
                    "getInventory"=>inventory,
                    "getHolder"=>if let Ok(id)=self.id(inventory){self.sender(Sender::Player(id))?}else{self.field(inventory,"holder")},
                    "getViewers"=>self.virtual_call(inventory,"getViewers","()Ljava/util/List;",&[])?,
                    "getSize"=>self.virtual_call(inventory,"getContainerSize","()I",&[])?,
                    "getMaxStackSize"=>self.virtual_call(inventory,"getMaxStackSize","()I",&[])?,
                    "getItem"=>{
                        let nms=self.virtual_call(inventory,"getItem","(I)Lnet/minecraft/world/item/ItemStack;",&[first()?])?;
                        let item=self.item_data(nms)?.clone();
                        if item.is_empty(){Null}else{self.item_value(item)?}
                    }
                    "setItem"=>{
                        let value=arg(args,1)?;
                        let nms=if value==Null{self.empty_native_stack()?}else{self.native_stack(self.item_data(value)?.clone())?};
                        self.virtual_call(inventory,"setItem","(ILnet/minecraft/world/item/ItemStack;)V",&[first()?,nms])?
                    }
                    "getContents"|"getStorageContents"=>{
                        let size=self.virtual_call(this,"getSize","()I",&[])?.int()?;
                        if !(0..=4096).contains(&size){return Err(Fault::invalid("invalid container size"));}
                        let items=(0..size).map(|i|self.virtual_call(this,"getItem","(I)Lorg/bukkit/inventory/ItemStack;",&[Int(i)])).collect::<Result<_>>()?;
                        self.allocate(STACKS,Data::Values(items))?
                    }
                    _=>return Ok(None),
                }
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
