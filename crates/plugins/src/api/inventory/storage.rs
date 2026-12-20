use super::{MATERIAL,STACKS,invalid_slot,slot_index,view};
use crate::java::arg;
use crate::vm::{Data,Execution,Member,Result,Value};
use crate::{Item,Sender,BlockInventory};

#[derive(Clone,Copy)]
pub(super) enum Storage{
    Player{uuid:u128,base:i32},
    Block(BlockInventory),
    Local(Value,i32),
    Menu { uuid: u128, id: i32, size: i32 },
}

impl Storage{
    fn size(self)->i32{
        match self{
            Self::Player{base:0,..}=>41,
            Self::Player{..}=>27,
            Self::Block(container)=>container.len() as i32,
            Self::Local(_,size)=>size,
            Self::Menu { size, .. } => size,
        }
    }

    fn main(self)->bool{matches!(self,Self::Player{base:0,..})}

    fn storage_size(self)->i32{if self.main(){36}else{self.size()}}

    fn hand(self,exec:&Execution<'_>)->Result<i32>{
        Ok(if let Self::Player{uuid,base:0}=self{exec.server()?.selected_slot(uuid)}else{0})
    }

    fn get(self,exec:&mut Execution<'_>,inventory:Value,slot:i32,non_null:bool)->Result<Value>{
        match self{
            Self::Player{uuid,base}=>exec.read_slot(uuid,base+slot,non_null),
            Self::Block(container)=>{
                if let Some(item)=exec.server_mut()?.container_item(container,slot as usize,true){
                    let value=exec.item_value(item)?;
                    exec.link_stack(value,inventory,slot)
                }else{Ok(Value::Null)}
            }
            Self::Local(object,_)=>Ok(exec.vm.heap.values(object)?[slot as usize]),
            Self::Menu { uuid, id, .. } => {
                let Some(item) = exec.server()?.menu_slot(uuid, id, slot) else { return Ok(Value::Null) };
                let value = exec.item_value(item)?;
                exec.link_stack(value, inventory, slot)
            }
        }
    }

    fn write(self,exec:&mut Execution<'_>,slot:i32,value:Value)->Result<()>{
        match self{
            Self::Player{uuid,base}=>exec.write_slot(uuid,base+slot,value),
            Self::Menu { uuid, id, .. } => {
                let item = exec.optional_item(value)?;
                exec.server_mut()?.set_menu_slot(uuid, id, slot, &item).then_some(()).ok_or_else(invalid_slot)
            }
            Self::Block(container)=>{
                let item=exec.optional_item(value)?;
                exec.server_mut()?.set_container_item(container,slot as usize,&item).then_some(()).ok_or_else(invalid_slot)
            }
            Self::Local(object,_)=>{
                let copy=if value==Value::Null{value}else{exec.item_value(exec.item_data(value)?.clone())?};
                exec.vm.heap.values_mut(object)?[slot as usize]=copy;
                if exec.field(object,"station")!=Value::Null || exec.field(object,"merchant")!=Value::Null {
                    let changed=exec.field(object,"changedSlots").int().unwrap_or_default();
                    exec.put(object,"changedSlots",Value::Int(changed | 1<<slot))?;
                }
                Ok(())
            }
        }
    }

    fn item(self,exec:&mut Execution<'_>,slot:i32)->Result<Option<Item>>{
        let item=match self{
            Self::Player{uuid,base}=>exec.server()?.item(uuid,base+slot),
            Self::Menu { uuid, id, .. } => exec.server()?.menu_slot(uuid, id, slot),
            Self::Block(container)=>exec.server_mut()?.container_item(container,slot as usize,true),
            Self::Local(object,_)=>{
                let value=exec.vm.heap.values(object)?[slot as usize];
                if value==Value::Null{None}else{Some(exec.item_data(value)?.clone())}
            }
        };
        Ok(item.filter(|item|!item.is_empty()))
    }

    fn replace(self,exec:&mut Execution<'_>,slot:i32,item:Item)->Result<()>{
        let value=if item.is_empty(){Value::Null}else{exec.item_value(item)?};
        self.write(exec,slot,value)
    }

    fn transfer(self,exec:&mut Execution<'_>,mut item:Item,adding:bool,size:i32,limit:i32)->Result<Option<Item>>{
        if item.is_empty(){return Ok(None);}
        let max=item.max_stack_size().min(limit).max(1);
        let mut empty=Vec::new();
        for slot in 0..size{
            let Some(mut current)=self.item(exec,slot)?else{
                if adding{empty.push(slot);}
                continue;
            };
            if !current.similar(&item){continue;}
            let moved=if adding{(max-current.amount).max(0)}else{current.amount}.min(item.amount);
            if moved>0{
                current.amount+=if adding{moved}else{-moved};
                self.replace(exec,slot,current)?;
                item.amount-=moved;
                if item.is_empty(){return Ok(None);}
            }
        }
        for slot in empty{
            let mut deposited=item.clone();
            deposited.amount=item.amount.min(max);
            item.amount-=deposited.amount;
            self.replace(exec,slot,deposited)?;
            if item.is_empty(){return Ok(None);}
        }
        Ok(Some(item))
    }
}

impl Execution<'_>{
    pub(in crate::api) fn optional_item(&self,value:Value)->Result<Item>{
        if value==Value::Null{Ok(Item::empty())}else{Ok(self.item_data(value)?.clone())}
    }

    fn link_stack(&mut self,value:Value,source:Value,slot:i32)->Result<Value>{
        self.put(value,"source",source)?;
        self.put(value,"slot",Value::Int(slot))?;
        Ok(value)
    }

    pub(super) fn linked_stack(&mut self,uuid:u128,slot:i32,non_null:bool,native:bool)->Result<Value>{
        if let Some(item)=self.server()?.item(uuid,slot){
            let value=if native{self.native_stack(item)?}else{self.item_value(item)?};
            let player=self.sender(Sender::Player(uuid))?;
            self.link_stack(value,player,slot)
        }else if native{self.empty_native_stack()}
        else if non_null{self.item_value(Item::empty())}
        else{Ok(Value::Null)}
    }

    pub(super) fn read_slot(&mut self,uuid:u128,slot:i32,non_null:bool)->Result<Value>{
        self.linked_stack(uuid,slot,non_null,false)
    }

    pub(super) fn write_slot(&mut self,uuid:u128,slot:i32,value:Value)->Result<()>{
        let item=self.optional_item(value)?;
        self.server_mut()?.set_item(uuid,slot,&item).then_some(()).ok_or_else(invalid_slot)
    }

    pub(super) fn refresh_stack(&mut self,value:Value)->Result<()>{
        if value==Value::Null{return Ok(());}
        let handle=self.stack_handle(value)?.unwrap_or(value);
        let source=self.field(handle,"source");
        if source==Value::Null||!matches!(self.object(handle)?.data,Data::Item(_)){return Ok(());}
        let slot=self.field(handle,"slot").int()?;
        let current=if let Data::Container(container)=&self.object(source)?.data{
            let container=**container;
            self.server_mut()?.container_item(container,slot as usize,true)
        } else if let Value::Int(menu) = self.field(source, "menuId") {
            self.server()?.menu_slot(self.id(source)?, menu, slot)
        }else{self.server()?.item(self.id(source)?,slot)};
        let Some(current)=current else{return self.put(handle,"source",Value::Null);};
        let saved=self.item_data(handle)?;
        if *saved==current{return Ok(());}
        if !saved.same_stack(&current){
            return self.put(handle,"source",Value::Null);
        }
        self.vm.heap.reserve(current.encoded.len()+current.kind.len())?;
        self.object_mut(handle)?.data=Data::Item(Box::new(current));
        Ok(())
    }

    pub(super) fn sync_stack(&mut self,value:Value,item:&Item)->Result<()>{
        let source=self.field(value,"source");
        if source==Value::Null{return Ok(());}
        let slot=self.field(value,"slot").int()?;
        let success=if let Data::Container(container)=&self.object(source)?.data{
            let container=**container;
            let slot=slot as usize;
            self.server_mut()?.container_item(container,slot,true).as_ref()!=Some(self.item_data(value)?)||
                self.server_mut()?.set_container_item(container,slot,item)
        } else if let Value::Int(menu) = self.field(source, "menuId") {
            let uuid = self.id(source)?;
            self.server()?.menu_slot(uuid, menu, slot).as_ref() != Some(self.item_data(value)?)
                || self.server_mut()?.set_menu_slot(uuid, menu, slot, item)
        }else{
            let id=self.id(source)?;
            self.server()?.item(id,slot).as_ref()!=Some(self.item_data(value)?)||self.server_mut()?.set_item(id,slot,item)
        };
        success.then_some(()).ok_or_else(invalid_slot)
    }

    pub(super) fn storage(&self,this:Value)->Result<Storage>{
        Ok(match &self.object(this)?.data{
            Data::Container(container)=>Storage::Block(**container),
            Data::Values(values)=>Storage::Local(this,values.len() as i32),
            Data::Id(uuid) if self.field(this, "menuId") != Value::Null => Storage::Menu {
                uuid: *uuid, id: self.field(this, "menuId").int()?, size: self.field(this, "size").int()?,
            },
            Data::Id(uuid)=>Storage::Player{uuid:*uuid,base:self.field(this,"base").int().unwrap_or(0)},
            _=>return Err(invalid_slot())
        })
    }

    fn search_inventory(&mut self,storage:Storage,inventory:Value,name:&str,args:&[Value])->Result<Value>{
        use Value::{Int,Null};
        let query=arg(args,0)?;
        let similar=name=="containsAtLeast";
        let material=self.vm.heap.class(query)?==MATERIAL;
        let needle=if material{Item{kind:super::material_id(self.text(query)?),amount:1,encoded:Vec::new()}}
            else{self.item_data(query)?.clone()};
        let mut amount=args.get(1).map_or(Ok(1),|v|v.int())?;
        let mut result=Vec::new();
        for i in 0..storage.storage_size(){
            let Some(item)=storage.item(self,i)?else{continue;};
            if item.kind!=needle.kind||(!material&&(!item.similar(&needle)||!similar&&item.amount!=needle.amount)){continue;}
            match name{
                "first"=>return Ok(Int(i)),
                "remove"=>storage.write(self,i,Null)?,
                "all"=>{
                    let key=self.boxed("java/lang/Integer",Int(i))?;
                    result.push((key,storage.get(self,inventory,i,false)?));
                }
                _=>{
                    amount=amount.saturating_sub(if material||similar{item.amount}else{1});
                    if amount<=0{return Ok(true.into());}
                }
            }
        }
        Ok(match name{
            "first"=>Int(-1),
            "remove"=>Null,
            "all"=>self.allocate("java/util/HashMap",Data::Map(result))?,
            _=>(amount<=0).into()
        })
    }

    fn transfer_items(&mut self,storage:Storage,method:&str,items:Value,limit:i32)->Result<Value>{
        let items=self.vm.heap.values(items)?.to_vec();
        let mut leftovers=Vec::new();
        let size=if method=="removeItemAnySlot"{storage.size()}else{storage.storage_size()};
        for (index,value) in items.into_iter().enumerate(){
            self.charge(size as usize)?;
            let mut item=self.item_data(value)?.clone();
            let remaining=match (storage,method){
                (Storage::Player{uuid,base:0},"addItem") if item.amount<=99=>{
                    item.amount=self.server_mut()?.add_item(uuid,&item);
                    (!item.is_empty()).then_some(item)
                }
                _=>storage.transfer(self,item,method=="addItem",size,limit)?
            };
            if let Some(item)=remaining{
                let key=self.boxed("java/lang/Integer",Value::Int(index as i32))?;
                leftovers.push((key,self.item_value(item)?));
            }
        }
        self.allocate("java/util/HashMap",Data::Map(leftovers))
    }

    pub(super) fn storage_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let storage=self.storage(this)?;
        let size=storage.size();
        let limit=self.field(this,"limit").int().unwrap_or(64);
        let hand=storage.hand(self)?;
        let slot=|vm:&Self|{
            let index=match arg(args,0)?{
                Int(n)=>n,
                value if storage.main()=>slot_index(vm.text(value)?,hand).ok_or_else(invalid_slot)?,
                _=>return Err(invalid_slot()),
            };
            (0..size).contains(&index).then_some(index).ok_or_else(invalid_slot)
        };
        let value=match m.name{
            "getSize"=>Int(size),
            "iterator"=>{
                let start=args.first().map_or(Ok(0),|n|n.int())?;
                let start=if start<0{size+1+start}else{start};
                if !(0..=size).contains(&start){return Err(invalid_slot());}
                let cursor=self.allocate("java/util/ListIterator",Data::Values(vec![Null;size as usize]))?;
                self.put(cursor,"inventory",this)?;
                self.put(cursor,"cursor",Int(start))?;
                cursor
            }
            "getHeldItemSlot" if storage.main()=>Int(hand),
            "setHeldItemSlot" if storage.main()=>{
                let Storage::Player{uuid,..}=storage else{return Ok(None)};
                let slot=arg(args,0)?.int()?;
                if !(0..9).contains(&slot){return Err(crate::api::location::illegal("Slot is not between 0 and 8 inclusive"));}
                if !self.server_mut()?.set_held_slot(uuid,slot){return Err(crate::api::location::illegal("player unavailable"));}
                Null
            }
            "getMaxStackSize"=>Int(limit),
            "setMaxStackSize"=>{
                let n=arg(args,0)?.int()?;
                if !(1..=99).contains(&n){return Err(invalid_slot());}
                self.put(this,"limit",Int(n))?;
                Null
            }
            "getType"=>{
                let kind=self.field(this,"type");
                if kind==Null{self.enum_value(view::TYPE,"CHEST")?}else{kind}
            }
            "getHolder"=>match storage{
                Storage::Player{uuid,..}=>self.sender(Sender::Player(uuid))?,
                Storage::Block(container) if container.vehicle.is_some()=>self.field(this,"holder"),
                Storage::Block(container)=>{
                    let world=self.world_value(container.world)?;
                    let block=self.block_object(world,container.first)?;
                    self.snapshot(block,super::super::worlds::SNAPSHOT)?
                }
                Storage::Menu { id: 0, uuid, .. } => self.sender(Sender::Player(uuid))?,
                Storage::Menu { .. } | Storage::Local(..)=>self.field(this,"holder")
            }
            "getLocation"=>match storage{
                Storage::Player{uuid,..}=>{
                    let player=self.sender(Sender::Player(uuid))?;
                    self.virtual_call(player,"getLocation","()Lorg/bukkit/Location;",&[])?
                }
                Storage::Block(_)=>self.virtual_call(self.field(this,"holder"),"getLocation","()Lorg/bukkit/Location;",&[])?,
                _=>Null
            }
            "updateInventory"=>{
                if let Storage::Player{uuid,..}=storage{self.server_mut()?.sync_inventory(uuid);}
                Null
            }
            "getItem"=>storage.get(self,this,slot(self)?,false)?,
            "setItem"=>{storage.write(self,slot(self)?,arg(args,1)?)?;Null}
            "isEmpty"|"firstEmpty"=>{
                let empty=m.name=="isEmpty";
                let mut found=-1;
                for index in 0..if empty{size}else{storage.storage_size()}{
                    if storage.item(self,index)?.is_some()==empty{found=index;break;}
                }
                if empty{(found<0).into()}else{Int(found)}
            }
            "getContents"|"getStorageContents"|"getExtraContents"|"getArmorContents"|"clear"|
            "setContents"|"setStorageContents"|"setExtraContents"|"setArmorContents"=>{
                let range=match m.name{
                    "getArmorContents"|"setArmorContents" if storage.main()=>36..40,
                    "getExtraContents"|"setExtraContents" if storage.main()=>40..41,
                    "getStorageContents"|"setStorageContents"=>0..storage.storage_size(),
                    "clear" if !args.is_empty()=>{let index=slot(self)?;index..index+1}
                    _=>0..size
                };
                if m.name.starts_with("get"){
                    let items=range.map(|slot|storage.get(self,this,slot,false)).collect::<Result<_>>()?;
                    self.allocate(STACKS,Data::Values(items))?
                }else{
                    let values=if m.name=="clear"{Vec::new()}else{self.vm.heap.values(arg(args,0)?)?.to_vec()};
                    if values.len()>range.len(){return Err(invalid_slot());}
                    for (index,slot) in range.enumerate(){
                        storage.write(self,slot,values.get(index).copied().unwrap_or_default())?;
                    }
                    Null
                }
            }
            "addItem"|"removeItem"|"removeItemAnySlot"=>self.transfer_items(storage,m.name,arg(args,0)?,limit)?,
            "first"|"all"|"contains"|"containsAtLeast"|"remove"=>self.search_inventory(storage,this,m.name,args)?,
            name if storage.main()&&(name.starts_with("get")||name.starts_with("set"))=>{
                let Some(slot)=slot_index(&name[3..],hand)else{return Ok(None);};
                if name.starts_with("set"){storage.write(self,slot,arg(args,0)?)?;Null}
                else{storage.get(self,this,slot,name.ends_with("Hand"))?}
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
