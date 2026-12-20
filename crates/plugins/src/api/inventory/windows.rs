use crate::vm::{Execution,Fault,Result,Value};
use crate::{Item,MenuSlot,Message,Plugins,Sender,Server};
use super::invalid_slot;
use super::view::{OPEN,CLOSE};

#[derive(Clone, Copy)]
pub(in crate::api) struct Window{
    pub(in crate::api) owner:usize,
    pub(in crate::api) id:i32,
    pub(in crate::api) view:Value,
    pub(in crate::api) handle:Value,
    pub(in crate::api) top:Value,
    pub(in crate::api) size:i32,
}

impl Window{
    pub(in crate::api) fn roots(&self,roots:&mut Vec<Value>){roots.extend([self.view,self.handle,self.top]);}
    pub(super) fn live(self, vm: &Plugins) -> bool {
        vm.heap.class(self.top).ok() == Some(super::CRAFT_INVENTORY) && vm.heap.object(self.top).is_ok_and(|v| v.get("menuId").is_some())
    }
}

impl Plugins{
    pub(crate) fn inventory_closed(&mut self,server:&mut dyn Server,uuid:u128,reason:&str){
        if let Some(&window)=self.bindings.windows.get(&uuid){
            self.attempt(Some(server),window.owner,"close inventory",|exec|exec.close_window(uuid,reason,false));
        }
    }

    pub(in crate::api) fn refresh_inventories(&mut self,server:&mut dyn Server){
        if self.bindings.windows.is_empty(){return;}
        let viewers=self.bindings.windows.keys().copied().collect::<Vec<_>>();
        for uuid in viewers{
            if let Some(&window)=self.bindings.windows.get(&uuid){
                if window.live(self) { continue; }
                let result=self.attempt(Some(server),window.owner,"inventory update",|exec|{
                    let Some(current)=exec.server()?.menu_items(uuid,window.id)else{return exec.close_window(uuid,"PLAYER",false);};
                    if exec.sync_station(uuid,window,&current)?{return Ok(());}
                    let other=exec.server()?.item(uuid,499);
                    let slots=exec.window_slots(uuid,window,other.as_ref())?;
                    if current.iter().ne(slots.iter().map(|s|&s.item)){
                        exec.server_mut()?.update_inventory(uuid,window.id,&slots,false);
                    }
                    Ok(())
                });
                if result.is_none(){
                    server.close_inventory(uuid);
                    self.inventory_closed(server,uuid,"CANT_USE");
                }
            }
        }
    }
}

impl Execution<'_>{
    pub(crate) fn close_owned_inventories(&mut self,id:usize)->Result<()>{
        let viewers=self.vm.bindings.windows.iter().filter_map(|(&uuid,window)|(window.owner==id && !window.live(self.vm)).then_some(uuid)).collect::<Vec<_>>();
        for uuid in viewers{self.close_window(uuid,"PLUGIN",true)?;}
        Ok(())
    }

    pub(super) fn transfer_viewer(&mut self,handle:Value,player:Value,open:bool)->Result<()>{
        if self.vm.heap.class(handle)?=="net/minecraft/world/inventory/InventoryMenu"{return Ok(());}
        let view=self.virtual_call(handle,"getBukkitView","()Lorg/bukkit/inventory/InventoryView;",&[])?;
        let top=self.top_inventory(view)?;
        self.notify_viewer(top,player,open)
    }

    fn notify_viewer(&mut self,top:Value,player:Value,open:bool)->Result<()>{
        let native=self.field(top,"inventory");
        if native!=Value::Null{
            let action=if open{"onOpen"}else{"onClose"};
            self.override_call(native,action,"(Lorg/bukkit/craftbukkit/entity/CraftHumanEntity;)V",&[player])?;
        }
        Ok(())
    }

    pub(in crate::api) fn close_window(&mut self,uuid:u128,reason:&str,client:bool)->Result<()>{
        let current=self.vm.bindings.windows.remove(&uuid);
        let player=self.sender(Sender::Player(uuid))?;
        self.put(player,"opened",Value::Null)?;
        let entity=self.field(player,"handle");
        if entity!=Value::Null{self.put(entity,"containerMenu",self.field(entity,"inventoryMenu"))?;}
        if let Some(window)=current{
            let event=self.new_object(CLOSE)?;
            self.inventory_event(event,window.view)?;
            let cause=self.enum_value("org/bukkit/event/inventory/InventoryCloseEvent$Reason",reason)?;
            self.put(event,"reason",cause)?;
            self.fire(event)?;
            self.notify_viewer(window.top,player,false)?;
            if window.handle!=Value::Null{
                self.virtual_call(window.handle,"removed","(Lnet/minecraft/world/entity/player/Player;)V",&[entity])?;
            }
        }
        if client && !self.vm.bindings.windows.contains_key(&uuid) { self.server_mut()?.close_inventory(uuid); }
        Ok(())
    }

    fn show_window(&mut self,uuid:u128,window:Window,title:&Message)->Result<()>{
        let slots=self.window_slots(uuid,window,None)?;
        let player=self.sender(Sender::Player(uuid))?;
        let spec=self.window_spec(window)?;
        if !self.server_mut()?.open_inventory(uuid,window.id,title,&slots,spec){
            return Err(Fault::new("java/lang/IllegalStateException","could not open container"));
        }
        self.vm.bindings.windows.insert(uuid,window);
        self.put(player,"opened",window.view)
    }

    pub(super) fn show_native(&mut self,entity:Value,handle:Value)->Result<()>{
        let uuid=self.id(entity)?;
        let id=self.field(handle,"containerId").int()?;
        if handle!=self.field(entity,"containerMenu"){return Err(invalid_slot());}
        let kind=self.text(self.field(handle,"type"))?;
        let size=kind.strip_prefix("GENERIC_9x").and_then(|v|v.parse::<i32>().ok()).filter(|v|(1..=6).contains(v)).ok_or_else(invalid_slot)?*9;
        let view=self.virtual_call(handle,"getBukkitView","()Lorg/bukkit/inventory/InventoryView;",&[])?;
        let top=self.top_inventory(view)?;
        let title=self.message(self.field(handle,"title"))?;
        if self.vm.bindings.windows.contains_key(&uuid) { self.close_window(uuid, "OPEN_NEW", true)?; }
        let event = self.new_object(OPEN)?;
        self.inventory_event(event, view)?;
        if !self.fire_checked(event)? || self.cancelled(event) {
            self.put(entity, "containerMenu", self.field(entity, "inventoryMenu"))?;
            return Ok(());
        }
        self.put(entity,"containerMenu",handle)?;
        let window=Window{owner:self.principal,id,view,top,handle,size};
        self.show_window(uuid,window,&title)
    }

    pub(super) fn open_window(&mut self,player:Value,top:Value)->Result<Value>{
        let uuid=self.id(player)?;
        let title=self.field(top,"title");
        let title=if title==Value::Null{self.string("Chest")?}else{title};
        let view=self.build_view(player,top,title)?;
        self.open_view(uuid,player,view,top,title)
    }

    pub(super) fn open_view(&mut self,uuid:u128,player:Value,view:Value,top:Value,title:Value)->Result<Value>{
        let size=self.virtual_call(top,"getSize","()I",&[])?.int()?;
        self.window_type(top,size)?;
        if self.vm.bindings.windows.contains_key(&uuid){self.close_window(uuid,"OPEN_NEW",true)?;}
        let event=self.new_object(OPEN)?;
        self.inventory_event(event,view)?;
        if !self.fire_checked(event)?||self.cancelled(event){return Ok(Value::Null);}
        let merchant=self.field(top,"merchant");
        if merchant!=Value::Null && self.is_entity_class(self.vm.heap.class(merchant)?){
            let trader=self.id(merchant)?;
            let Some(id)=self.server_mut()?.open_trading(uuid,trader)else{return Ok(Value::Null)};
            self.vm.bindings.windows.insert(uuid,Window{owner:self.principal,id,view,top,handle:Value::Null,size});
            self.put(player,"opened",view)?;
            return Ok(view);
        }
        let id=self.server_mut()?.next_menu_id(uuid);
        let window=Window{owner:self.principal,id,view,top,handle:Value::Null,size};
        let title=self.message(title)?;
        self.notify_viewer(top,player,true)?;
        self.show_window(uuid,window,&title)?;
        Ok(view)
    }

    pub(in crate::api) fn current_menu(&mut self,entity:Value)->Result<Value>{
        let stored=self.field(entity,"containerMenu");
        let Ok(uuid)=self.id(entity)else{return Ok(stored)};
        let Some(window)=self.vm.bindings.windows.get(&uuid).copied()else{return Ok(stored)};
        if window.handle!=Value::Null{return Ok(stored);}
        let cached=self.field(window.view,"nativeMenu");
        if cached!=Value::Null{return Ok(cached);}
        let menu=self.new_object(super::ABSTRACT)?;
        let name=self.window_type(window.top,window.size)?;
        let kind=self.named(super::MENU_TYPE,&name.to_ascii_uppercase().replace('X',"x"))?;
        let slots=self.allocate("net/minecraft/core/NonNullList",crate::vm::Data::Values(Vec::new()))?;
        self.put(menu,"type",kind)?;
        self.put(menu,"containerId",Value::Int(window.id))?;
        self.put(menu,"slots",slots)?;
        self.put(window.view,"nativeMenu",menu)?;
        Ok(menu)
    }

    pub(super) fn window_viewer(&self,menu:i32)->Option<u128>{
        self.vm.bindings.windows.iter().find_map(|(&uuid,window)|(window.id==menu).then_some(uuid))
    }

    pub(super) fn resend_window(&mut self,uuid:u128)->Result<()>{
        let Some(window)=self.vm.bindings.windows.get(&uuid).copied()else{return Ok(())};
        if window.live(self.vm) {
            self.server_mut()?.sync_inventory(uuid);
            return Ok(());
        }
        let slots=self.window_slots(uuid,window,None)?;
        self.server_mut()?.update_inventory(uuid,window.id,&slots,false);
        Ok(())
    }

    pub(super) fn retitle_window(&mut self,uuid:u128,menu:i32,title:Value)->Result<()>{
        let Some(window)=self.vm.bindings.windows.get(&uuid).copied().filter(|w|w.id==menu)else{return Ok(())};
        let title=self.message(title)?;
        if !self.server_mut()?.retitle_inventory(uuid,window.id,&title){
            return Err(Fault::new("java/lang/IllegalStateException","could not retitle container"));
        }
        Ok(())
    }

    pub(super) fn window_slots(&mut self,uuid:u128,window:Window,proposed:Option<&Item>)->Result<Vec<MenuSlot>>{
        use Value::{Int,Null};
        let mut result=Vec::with_capacity(window.size as usize);
        let player=self.sender(Sender::Player(uuid))?;
        if window.handle==Null{
            let limit=self.virtual_call(window.top,"getMaxStackSize","()I",&[])?.int()?;
            for index in 0..window.size{
                let value=self.virtual_call(window.top,"getItem","(I)Lorg/bukkit/inventory/ItemStack;",&[Int(index)])?;
                let item=if value==Null{Item::empty()}else{self.item_data(value)?.clone()};
                result.push(MenuSlot{item,pickup:true,place:true,limit});
            }
        }else{
            let entity=self.native_player(player)?;
            let proposal=self.native_stack(proposed.cloned().unwrap_or_else(Item::empty))?;
            let slots=self.vm.heap.values(self.field(window.handle,"slots"))?.get(..window.size as usize).ok_or_else(invalid_slot)?.to_vec();
            for slot in slots{
                let value=self.virtual_call(slot,"getItem","()Lnet/minecraft/world/item/ItemStack;",&[])?;
                let item=self.item_data(value)?.clone();
                let pickup=self.virtual_call(slot,"mayPickup","(Lnet/minecraft/world/entity/player/Player;)Z",&[entity])?.truth();
                let place=self.virtual_call(slot,"mayPlace","(Lnet/minecraft/world/item/ItemStack;)Z",&[proposal])?.truth();
                let limit=self.virtual_call(slot,"getMaxStackSize","()I",&[])?.int()?;
                result.push(MenuSlot{item,pickup,place,limit});
            }
        }
        for slot in &mut result{
            if slot.item.is_empty(){slot.item=Item::empty();}
            else if !slot.item.encoded.is_empty(){slot.item=slot.item.canonical().ok_or_else(invalid_slot)?;}
        }
        Ok(result)
    }
}
