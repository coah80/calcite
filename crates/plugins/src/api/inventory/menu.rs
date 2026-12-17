use super::invalid_slot;
use crate::java::arg;
use crate::vm::{Data,Execution,Member,Result,Value};

pub(in crate::api) const ABSTRACT:&str="net/minecraft/world/inventory/AbstractContainerMenu";
pub(in crate::api) const MENU_TYPE:&str="net/minecraft/world/inventory/MenuType";
pub(in crate::api) const SLOT:&str="net/minecraft/world/inventory/Slot";
use super::super::packets::CONNECTION;
const OPEN_PACKET:&str="net/minecraft/network/protocol/game/ClientboundOpenScreenPacket";
const CLOSE_PACKET:&str="net/minecraft/network/protocol/game/ServerboundContainerClosePacket";
const SLOT_PACKET:&str="net/minecraft/network/protocol/game/ClientboundContainerSetSlotPacket";
const DEFAULT_MENU:&str="net/minecraft/world/inventory/InventoryMenu";
const CRAFT_CONTAINER:&str="org/bukkit/craftbukkit/inventory/CraftContainer";

pub(super) fn recognized(name:&str)->bool{
    matches!(name,ABSTRACT|MENU_TYPE|SLOT|CONNECTION|OPEN_PACKET|CLOSE_PACKET|SLOT_PACKET|CRAFT_CONTAINER)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    target=="net/minecraft/network/protocol/Packet"&&matches!(name,OPEN_PACKET|CLOSE_PACKET|SLOT_PACKET)
}

impl Execution<'_>{
    fn slot_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let container=self.field(this,"container");
        let index=self.field(this,"slot");
        Ok(Some(match m.name{
            "<init>"=>{
                for(key,&v)in["container","slot","x","y","section"].iter().zip(args){self.put(this,key,v)?;}
                Null
            }
            "getContainerSlot"=>index,
            "getSection"=>self.field(this,"section"),
            "getItem"=>self.virtual_call(container,"getItem","(I)Lnet/minecraft/world/item/ItemStack;",&[index])?,
            "set"|"setByPlayer"=>self.virtual_call(container,"setItem","(ILnet/minecraft/world/item/ItemStack;)V",&[index,arg(args,0)?])?,
            "hasItem"=>{
                let item=self.virtual_call(this,"getItem","()Lnet/minecraft/world/item/ItemStack;",&[])?;
                (!self.item_data(item)?.is_empty()).into()
            }
            "setChanged"=>self.virtual_call(container,"setChanged","()V",&[])?,
            "mayPlace"|"mayPickup"|"isActive"|"isHighlightable"=>true.into(),
            "getMaxStackSize"=>{
                let max=self.virtual_call(container,"getMaxStackSize","()I",&[])?.int()?;
                if let Some(&item)=args.first(){Int(max.min(self.item_data(item)?.max_stack_size()))}else{Int(max)}
            }
            "getNoItemIcon"=>Null,
            _=>return Ok(None),
        }))
    }

    pub(super) fn menu_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let class=self.vm.heap.class(this).unwrap_or(m.class);
        let first=||arg(args,0);
        if m.class==SLOT||class==SLOT{return self.slot_method(m,this,args);}
        let value=match (class,m.name){
            (OPEN_PACKET|CLOSE_PACKET|SLOT_PACKET,"<init>")=>{
                self.object_mut(this)?.data=Data::Values(args.to_vec());
                Null
            }
            (super::NMS_PLAYER,"initMenu")=>{self.show_native(this,first()?)?;Null}
            (CONNECTION,"handleContainerClose")=>{self.close_window(self.id(this)?,"OPEN_NEW",true)?;Null}
            (CONNECTION,"send")=>{
                let packet=first()?;
                let id=self.id(this)?;
                let kind=self.vm.heap.class(packet)?;
                if !matches!(kind,SLOT_PACKET|OPEN_PACKET){return Ok(None);}
                let packet=self.outbound_packet(id,packet)?;
                if packet==Null{return Ok(Some(Null));}
                let kind=self.vm.heap.class(packet)?;
                if !matches!(kind,SLOT_PACKET|OPEN_PACKET){return Err(invalid_slot());}
                let values=self.vm.heap.values(packet)?.to_vec();
                let menu=arg(&values,0)?.int()?;
                if kind==OPEN_PACKET{
                    let player=self.sender(crate::Sender::Player(id))?;
                    let entity=self.native_player(player)?;
                    let handle=self.current_menu(entity)?;
                    if self.field(handle,"containerId")!=Int(menu){return Err(invalid_slot());}
                    self.put(handle,"type",arg(&values,1)?)?;
                    self.put(handle,"title",arg(&values,2)?)?;
                    self.retitle_window(id,menu,arg(&values,2)?)?;
                }else{
                    let index=arg(&values,2)?.int()?;
                    let item=self.item_data(arg(&values,3)?)?.clone();
                    self.server_mut()?.slot_overlay(id,menu,index,&item);
                }
                Null
            }
            (_,"getNotchInventoryType") if m.class==CRAFT_CONTAINER=>{
                let size=self.virtual_call(first()?,"getSize","()I",&[])?.int()?;
                if !(9..=54).contains(&size)||size%9!=0{return Err(invalid_slot());}
                self.named(MENU_TYPE,&format!("GENERIC_9x{}",size/9))?
            }
            _ if m.class==ABSTRACT||class==DEFAULT_MENU=>{
                match m.name{
                    "<init>"=>{
                        self.put(this,"type",first()?)?;
                        self.put(this,"containerId",arg(args,1)?)?;
                        let slots=self.allocate("net/minecraft/core/NonNullList",Data::Values(Vec::new()))?;
                        self.put(this,"slots",slots)?;
                        Null
                    }
                    "transferTo"=>{
                        let player=arg(args,1)?;
                        self.transfer_viewer(this,player,false)?;
                        self.transfer_viewer(first()?,player,true)?;
                        Null
                    }
                    "removed"=>{
                        let player=first()?;
                        if self.field(player,"containerMenu")==this{self.put(player,"containerMenu",self.field(player,"inventoryMenu"))?;}
                        Null
                    }
                    "addSlot"=>{
                        let slots=self.field(this,"slots");
                        let slot=first()?;
                        let index=self.vm.heap.values(slots)?.len();
                        if index>4096{return Err(invalid_slot());}
                        self.put(slot,"index",Int(index as i32))?;
                        self.vm.heap.reserve(size_of::<Value>())?;
                        self.vm.heap.values_mut(slots)?.push(slot);
                        slot
                    }
                    "getSlot"=>{
                        let i=first()?.int()? as usize;
                        *self.vm.heap.values(self.field(this,"slots"))?.get(i).ok_or_else(invalid_slot)?
                    }
                    "getType"=>self.field(this,"type"),
                    "setTitle"=>{self.put(this,"title",first()?)?;Null}
                    "getTitle"=>self.field(this,"title"),
                    "incrementStateId"=>{
                        let id=Int((self.field(this,"state").int().unwrap_or(0)+1)&32767);
                        self.put(this,"state",id)?;
                        id
                    }
                    "getStateId"=>Int(self.field(this,"state").int().unwrap_or(0)),
                    "sendAllDataToRemote"|"broadcastFullState"=>{
                        if let Some(uuid)=self.window_viewer(self.field(this,"containerId").int()?){self.resend_window(uuid)?;}
                        Null
                    }
                    _=>return Ok(None),
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
