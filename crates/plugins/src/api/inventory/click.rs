use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};
use crate::{Item,MenuSlot,Plugins,Sender,Server};
use super::{invalid_slot,view::CLICK,windows::Window};

const CLICK_TYPE:&str="org/bukkit/event/inventory/ClickType";
const ACTION:&str="org/bukkit/event/inventory/InventoryAction";
const SLOT_TYPE:&str="org/bukkit/event/inventory/InventoryType$SlotType";
use crate::api::events::RESULT;

#[derive(Clone,Copy,PartialEq,Eq)]
pub enum InventoryInput{PickUp,Move,Swap,Clone,Drop,Drag,Collect}

#[derive(Clone,Copy)]
pub struct InventoryClick{
    pub id:i32,
    pub raw:i32,
    pub button:i32,
    pub input:InventoryInput,
}

pub struct Edit{
    player:u128,
    menu:i32,
    before:Vec<MenuSlot>,
    inventory:Vec<(i32,Item)>,
}

#[derive(Default)]
pub enum MenuAction{
    #[default]
    Vanilla,
    Cancel,
    Apply(Edit),
    Close(u128),
}

fn local_slot(raw:i32,size:i32)->i32{
    match raw-size{
        offset @ 0..=26=>offset+9,
        offset @ 27..=35=>offset-27,
        _=>raw,
    }
}

fn slot_type(raw:i32,size:i32)->&'static str{
    if raw<0{"OUTSIDE"}else if raw>=size+27{"QUICKBAR"}else{"CONTAINER"}
}

impl InventoryClick{
    fn click_type(self)->&'static str{
        let right=self.button==1;
        match self.input{
            InventoryInput::PickUp if self.raw<0=>if right{"WINDOW_BORDER_RIGHT"}else{"WINDOW_BORDER_LEFT"},
            InventoryInput::PickUp=>if right{"RIGHT"}else{"LEFT"},
            InventoryInput::Move=>if right{"SHIFT_RIGHT"}else{"SHIFT_LEFT"},
            InventoryInput::Swap if self.button==40=>"SWAP_OFFHAND",
            InventoryInput::Swap=>"NUMBER_KEY",
            InventoryInput::Clone=>"MIDDLE",
            InventoryInput::Drop=>if right{"CONTROL_DROP"}else{"DROP"},
            InventoryInput::Drag=>"UNKNOWN",
            InventoryInput::Collect=>"DOUBLE_CLICK",
        }
    }

    fn action(self,current:&Item,cursor:&Item,limit:i32)->&'static str{
        let right=self.button==1;
        match self.input{
            InventoryInput::PickUp if self.raw<0=>if cursor.is_empty(){"NOTHING"}else if right{"DROP_ONE_CURSOR"}else{"DROP_ALL_CURSOR"},
            InventoryInput::PickUp if cursor.is_empty()=>if current.is_empty(){"NOTHING"}else if right{"PICKUP_HALF"}else{"PICKUP_ALL"},
            InventoryInput::PickUp=>{
                if !current.is_empty()&&(cursor.kind!=current.kind||cursor.encoded!=current.encoded){"SWAP_WITH_CURSOR"}
                else if limit<=current.amount{"NOTHING"}
                else if right{"PLACE_ONE"}
                else if cursor.amount>limit-current.amount{"PLACE_SOME"}
                else{"PLACE_ALL"}
            }
            InventoryInput::Swap=>"HOTBAR_SWAP",
            InventoryInput::Collect=>"COLLECT_TO_CURSOR",
            InventoryInput::Drag=>"UNKNOWN",
            _ if current.is_empty()=>"NOTHING",
            InventoryInput::Move=>"MOVE_TO_OTHER_INVENTORY",
            InventoryInput::Drop=>if right{"DROP_ALL_SLOT"}else{"DROP_ONE_SLOT"},
            InventoryInput::Clone=>"CLONE_STACK",
        }
    }
}

impl Plugins{
    pub fn begin_click(&mut self,server:&mut dyn Server,uuid:u128,click:InventoryClick)->MenuAction{
        let Some(&window)=self.bindings.windows.get(&uuid)else{return MenuAction::Vanilla;};
        if window.id!=click.id{return MenuAction::Cancel;}
        if !((0..window.size+36).contains(&click.raw)||matches!(click.raw,-999|-1)){return MenuAction::Cancel;}
        self.attempt(Some(server),window.owner,"inventory click",|exec|exec.prepare_click(uuid,window,click)).unwrap_or(MenuAction::Cancel)
    }

    pub fn finish_click(&mut self,server:&mut dyn Server,action:MenuAction){
        if let MenuAction::Close(uuid)=action{self.inventory_closed(server,uuid,"PLAYER");return;}
        let MenuAction::Apply(edit)=action else{return;};
        let Some(&window)=self.bindings.windows.get(&edit.player).filter(|w|w.id==edit.menu) else{return;};
        let Some(after)=server.menu_items(edit.player,edit.menu)else{self.inventory_closed(server,edit.player,"CANT_USE");return;};
        let mut written=Vec::new();
        let applied=self.attempt(Some(server),window.owner,"inventory changes",|exec|{
            for (index,(old,item)) in edit.before.iter().zip(&after).enumerate(){
                if &old.item==item{continue;}
                if (!old.pickup&&!old.item.is_empty()&&(old.item.kind!=item.kind||old.item.amount>item.amount))
                    ||(!old.place&&!item.is_empty()&&(old.item.kind!=item.kind||old.item.amount<item.amount)){return Err(invalid_slot());}
                written.push(index);
                exec.write_menu_slot(window,index,item)?;
            }
            Ok(())
        });
        if applied.is_none(){
            for index in written.into_iter().rev(){
                self.attempt(Some(server),window.owner,"restore slot",|exec|exec.write_menu_slot(window,index,&edit.before[index].item));
            }
            for (index,item) in edit.inventory{
                if server.item(edit.player,index).unwrap_or_else(Item::empty)!=item{server.set_item(edit.player,index,&item);}
            }
            server.update_inventory(edit.player,edit.menu,&edit.before,true);
        }
    }
}

impl Execution<'_>{
    fn write_menu_slot(&mut self,window:Window,index:usize,item:&Item)->Result<()>{
        if window.handle==Value::Null{
            let stack=if item.is_empty(){Value::Null}else{self.item_value(item.clone())?};
            self.virtual_call(window.top,"setItem","(ILorg/bukkit/inventory/ItemStack;)V",&[Value::Int(index as i32),stack])?;
        }else{
            let slot=*self.vm.heap.values(self.field(window.handle,"slots"))?.get(index).ok_or_else(invalid_slot)?;
            let stack=self.native_stack(item.clone())?;
            self.virtual_call(slot,"set","(Lnet/minecraft/world/item/ItemStack;)V",&[stack])?;
            let value=self.virtual_call(slot,"getItem","()Lnet/minecraft/world/item/ItemStack;",&[])?;
            let actual=self.item_data(value)?;
            if actual.kind!=item.kind||actual.amount!=item.amount||actual.components()?!=item.components()?{return Err(invalid_slot());}
        }
        Ok(())
    }

    fn prepare_click(&mut self,id:u128,window:Window,click:InventoryClick)->Result<MenuAction>{
        use Value::{Int,Null};
        let Some(current)=self.server()?.menu_items(id,window.id)else{return Ok(MenuAction::Cancel);};
        let player=self.sender(Sender::Player(id))?;
        let bottom=self.virtual_call(player,"getInventory","()Lorg/bukkit/inventory/PlayerInventory;",&[])?;
        let top=click.raw<window.size;
        let local=local_slot(click.raw,window.size);
        let stack=if top{current.get(local as usize).cloned()}else{self.server()?.item(id,local)}.unwrap_or_else(Item::empty);
        let cursor=self.server()?.item(id,499).unwrap_or_else(Item::empty);
        let proposal=match click.input{
            InventoryInput::Swap=>self.server()?.item(id,click.button),
            InventoryInput::Move if !top=>Some(stack.clone()),
            _=>Some(cursor.clone()),
        };
        let event=self.new_object(CLICK)?;
        self.inventory_event(event,window.view)?;
        let action=click.action(&stack,&cursor,cursor.max_stack_size());
        let kind=self.enum_value(CLICK_TYPE,click.click_type())?;
        let action=self.enum_value(ACTION,action)?;
        let category=self.enum_value(SLOT_TYPE,slot_type(click.raw,window.size))?;
        self.put(event,"raw",Int(click.raw))?;
        self.put(event,"local",Int(local))?;
        self.put(event,"button",Int(if click.input==InventoryInput::Swap{click.button}else{-1}))?;
        self.put(event,"click",kind)?;
        self.put(event,"action",action)?;
        self.put(event,"slotType",category)?;
        self.put(event,"clicked",if click.raw<0{Null}else if top{window.top}else{bottom})?;
        let allow=self.fire_checked(event)?&&!self.cancelled(event);
        if self.vm.bindings.windows.get(&id).is_none_or(|w|w.view!=window.view){return Ok(MenuAction::Cancel);}
        let before=self.window_slots(id,window,proposal.as_ref())?;
        let changed=current.iter().ne(before.iter().map(|s|&s.item));
        if !self.server_mut()?.update_inventory(id,window.id,&before,false)||!allow||changed{return Ok(MenuAction::Cancel);}
        let server=self.server()?;
        let inventory=(0..=40).chain([499]).map(|i|(i,server.item(id,i).unwrap_or_else(Item::empty))).collect();
        Ok(MenuAction::Apply(Edit{player:id,menu:window.id,before,inventory}))
    }

    pub(super) fn click_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let class=self.vm.heap.class(this).unwrap_or(m.class);
        if class==CLICK_TYPE||class==CLICK&&matches!(m.name,"isLeftClick"|"isRightClick"|"isShiftClick"){
            let kind=self.text(if class==CLICK{self.field(this,"click")}else{this})?;
            return Ok(Some(match m.name{
                "isLeftClick"=>matches!(kind,"LEFT"|"SHIFT_LEFT"|"DOUBLE_CLICK"|"CREATIVE").into(),
                "isRightClick"=>matches!(kind,"RIGHT"|"SHIFT_RIGHT").into(),
                "isShiftClick"=>matches!(kind,"SHIFT_LEFT"|"SHIFT_RIGHT"|"CONTROL_DROP").into(),
                "isKeyboardClick"=>matches!(kind,"NUMBER_KEY"|"DROP"|"CONTROL_DROP"|"SWAP_OFFHAND").into(),
                "isMouseClick"=>matches!(kind,"LEFT"|"RIGHT"|"SHIFT_LEFT"|"SHIFT_RIGHT"|"DOUBLE_CLICK"|"MIDDLE"|"WINDOW_BORDER_LEFT"|"WINDOW_BORDER_RIGHT").into(),
                "isCreativeAction"=>matches!(kind,"CREATIVE"|"MIDDLE").into(),
                _=>return Ok(None),
            }));
        }
        if class!=CLICK{return Ok(None);}
        Ok(Some(match m.name{
            "getClick"=>self.field(this,"click"),
            "getAction"=>self.field(this,"action"),
            "getClickedInventory"=>self.field(this,"clicked"),
            "getRawSlot"=>self.field(this,"raw"),
            "getSlotType"=>self.field(this,"slotType"),
            "getSlot"=>self.field(this,"local"),
            "getHotbarButton"=>self.field(this,"button"),
            "getCursor"|"setCursor"=>{
                let id=self.id(self.field(this,"player"))?;
                if m.name=="getCursor"{self.read_slot(id,499,true)?}else{self.write_slot(id,499,first()?)?;Null}
            }
            "getCurrentItem"|"setCurrentItem"=>{
                let inv=self.field(this,"clicked");
                let index=self.field(this,"local");
                if inv==Null{Null}else if m.name=="getCurrentItem"{self.virtual_call(inv,"getItem","(I)Lorg/bukkit/inventory/ItemStack;",&[index])?}
                else{self.virtual_call(inv,"setItem","(ILorg/bukkit/inventory/ItemStack;)V",&[index,first()?])?}
            }
            "getResult"=>if self.cancelled(this){self.enum_value(RESULT,"DENY")?}else if self.field(this,"allowed").truth(){self.enum_value(RESULT,"ALLOW")?}else{self.enum_value(RESULT,"DEFAULT")?},
            "setResult"|"setCancelled"=>{
                let result=if m.name=="setResult"{self.text(first()?)?}else if first()?.truth(){"DENY"}else{"ALLOW"};
                let (cancelled,allowed)=(result=="DENY",result=="ALLOW");
                self.put(this,"cancelled",cancelled.into())?;
                self.put(this,"allowed",allowed.into())?;
                Null
            }
            _=>return Ok(None),
        }))
    }
}
