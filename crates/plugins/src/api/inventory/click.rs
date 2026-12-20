use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};
use crate::{Item,MenuSlot,Plugins,Sender,Server};
use super::{invalid_slot,view::CLICK,windows::Window};

const CLICK_TYPE:&str="org/bukkit/event/inventory/ClickType";
const ACTION:&str="org/bukkit/event/inventory/InventoryAction";
const SLOT_TYPE:&str="org/bukkit/event/inventory/InventoryType$SlotType";
use crate::api::events::RESULT;
use crate::api::player_inventory::DRAG;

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
}

pub(in crate::api) fn local_slot(raw: i32, size: i32, player_menu: bool) -> i32 {
    if player_menu {
        return match raw {
            5..=8 => 44 - raw,
            36..=44 => raw - 36,
            45 => 40,
            _ => raw,
        };
    }
    match raw-size{
        offset @ 0..=26=>offset+9,
        offset @ 27..=35=>offset-27,
        _=>raw,
    }
}

pub(super) fn slot_type(raw: i32, size: i32, kind: &str) -> &'static str {
    if raw < 0 { return "OUTSIDE"; }
    if kind == "CRAFTING" && (5..=8).contains(&raw) { return "ARMOR"; }
    if kind == "CRAFTER" && raw == size + 36 { return "RESULT"; }
    if raw >= size {
        return if raw >= if kind == "CRAFTING" { 36 } else { size + 27 } { "QUICKBAR" } else { "CONTAINER" };
    }
    match (kind, raw) {
        ("CRAFTING" | "WORKBENCH", 0)
        | ("FURNACE" | "BLAST_FURNACE" | "SMOKER" | "ANVIL" | "GRINDSTONE" | "MERCHANT" | "CARTOGRAPHY", 2)
        | ("SMITHING" | "SMITHING_NEW" | "LOOM", 3)
        | ("STONECUTTER", 1) => "RESULT",
        ("FURNACE" | "BLAST_FURNACE" | "SMOKER", 1) | ("BREWING", 4) | ("BEACON", _) => "FUEL",
        ("CRAFTING" | "WORKBENCH" | "FURNACE" | "BLAST_FURNACE" | "SMOKER" | "ANVIL"
        | "SMITHING" | "SMITHING_NEW" | "GRINDSTONE" | "CARTOGRAPHY" | "STONECUTTER" | "LOOM" | "MERCHANT", _) => "CRAFTING",
        _ => "CONTAINER",
    }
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
        let window = self.bindings.windows.get(&uuid).copied();
        if window.is_some_and(|w| w.id != click.id) { return MenuAction::Cancel; }
        let live = window.is_none_or(|w| w.live(self));
        if live {
            if click.input == InventoryInput::Drag { return MenuAction::Vanilla; }
            return self.event(server, CLICK, |exec, event| {
                let player = exec.sender(Sender::Player(uuid))?;
                let view = exec.current_view(player)?;
                let size = window.map_or(5, |w| w.size);
                if exec.fire_inventory_click(event, view, click, size)?
                    && exec.vm.bindings.windows.get(&uuid).map(|w| w.view) == window.map(|w| w.view)
                {
                    Ok(MenuAction::Vanilla)
                } else {
                    Ok(MenuAction::Cancel)
                }
            });
        }
        let Some(window) = window else { return MenuAction::Vanilla };
        if click.input == InventoryInput::Drag && click.button & 3 == 1 { return MenuAction::Vanilla; }
        self.attempt(Some(server),window.owner,"inventory click",|exec|exec.prepare_click(uuid,window,click)).unwrap_or(MenuAction::Cancel)
    }

    pub fn finish_click(&mut self,server:&mut dyn Server,action:MenuAction){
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

    fn fire_inventory_click(&mut self, event: Value, view: Value, click: InventoryClick, size: i32) -> Result<bool> {
        use Value::Int;
        self.inventory_event(event, view)?;
        let id = self.id(self.field(event, "player"))?;
        let top = self.field(event, "inventory");
        let clicked = self.virtual_call(view, "getInventory", "(I)Lorg/bukkit/inventory/Inventory;", &[Int(click.raw)])?;
        let local = local_slot(click.raw, size, click.id == 0);
        let stack = self.server()?.menu_slot(id, click.id, click.raw).unwrap_or_else(Item::empty);
        let cursor = self.server()?.item(id, 499).unwrap_or_else(Item::empty);
        let slot = slot_type(click.raw, size, self.text(self.field(top, "type")).unwrap_or("CHEST"));
        self.populate_click(event, click, &stack, &cursor, clicked, local, slot)?;
        Ok(self.fire_checked(event)? && !self.cancelled(event))
    }

    fn prepare_click(&mut self,id:u128,window:Window,click:InventoryClick)->Result<MenuAction>{
        let Some(current)=self.server()?.menu_items(id,window.id)else{return Ok(MenuAction::Cancel);};
        let allow = if click.input == InventoryInput::Drag {
            true
        } else {
            let event = self.new_object(CLICK)?;
            self.fire_inventory_click(event, window.view, click, window.size)?
        };
        if self.vm.bindings.windows.get(&id).is_none_or(|w|w.view!=window.view){return Ok(MenuAction::Cancel);}
        let proposal = match click.input {
            InventoryInput::Swap => self.server()?.item(id, click.button),
            InventoryInput::Move if click.raw >= window.size => self.server()?.menu_slot(id, window.id, click.raw),
            _ => self.server()?.item(id, 499),
        };
        let before=self.window_slots(id,window,proposal.as_ref())?;
        let changed=current.iter().ne(before.iter().map(|s|&s.item));
        if !self.server_mut()?.update_inventory(id,window.id,&before,false)||!allow||changed{return Ok(MenuAction::Cancel);}
        if click.input == InventoryInput::Drag && click.button & 3 != 2 { return Ok(MenuAction::Vanilla); }
        let server=self.server()?;
        let inventory=(0..=40).chain([499]).map(|i|(i,server.item(id,i).unwrap_or_else(Item::empty))).collect();
        Ok(MenuAction::Apply(Edit{player:id,menu:window.id,before,inventory}))
    }

    pub(in crate::api) fn populate_click(&mut self,event:Value,click:InventoryClick,stack:&Item,cursor:&Item,clicked:Value,local:i32,slot:&str)->Result<()>{
        use Value::Int;
        let action=click.action(stack,cursor,cursor.max_stack_size());
        let kind=self.enum_value(CLICK_TYPE,click.click_type())?;
        let action=self.enum_value(ACTION,action)?;
        let category=self.enum_value(SLOT_TYPE,slot)?;
        self.put(event,"raw",Int(click.raw))?;
        self.put(event,"local",Int(local))?;
        self.put(event,"button",Int(if click.input==InventoryInput::Swap{click.button}else{-1}))?;
        self.put(event,"click",kind)?;
        self.put(event,"action",action)?;
        self.put(event,"slotType",category)?;
        self.put(event,"clicked",clicked)
    }

    pub(super) fn click_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let class=self.vm.heap.class(this).unwrap_or(m.class);
        let class=if class==crate::smp_events::CRAFT{CLICK}else{class};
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
        if class != CLICK && !(class == DRAG && matches!(m.name, "getResult" | "setResult" | "setCancelled")) {
            return Ok(None);
        }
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
                let view=self.field(this,"view");
                let raw=self.field(this,"raw");
                if m.name=="getCurrentItem"{self.virtual_call(view,"getItem","(I)Lorg/bukkit/inventory/ItemStack;",&[raw])?}
                else{self.virtual_call(view,"setItem","(ILorg/bukkit/inventory/ItemStack;)V",&[raw,first()?])?}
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
