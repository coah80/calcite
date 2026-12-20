use calcite_nbt::Tag;
use calcite_plugins::{Inventory, Item, MenuSlot, Message, message_tag};
use super::super::play::{Acting, Drag, MenuKind, PlayListener, PluginSlot};
use calcite_plugins::Change;

use super::super::commands::broadcast_inventory;
use super::{Game,ConnectionId};
use calcite_protocol::play::{ClickInput,Serverbound};
use calcite_plugins::{InventoryClick,InventoryInput,MenuAction};

fn inventory_slot(slot: i32) -> Option<i32> {
    Some(match slot {
        0..=35 | 200..=226 | 499..=503 => slot,
        36..=39 => slot + 64,
        40 => 99,
        _ => return None,
    })
}

fn decode_slots(slots:&[MenuSlot])->Option<Vec<PluginSlot>>{
    slots.iter().map(|slot|{
        let item=slot.item.stack();
        if !slot.item.is_empty()&&item.is_none(){return None;}
        Some(PluginSlot{item,place:slot.place,pickup:slot.pickup,limit:slot.limit.clamp(1,99)})
    }).collect()
}

impl Game{
    pub(in crate::game) fn before_menu_packet(&mut self,id:ConnectionId,packet:&Serverbound)->MenuAction{
        if self.plugins.is_none()||!matches!(packet,Serverbound::ContainerClick(_)|Serverbound::ContainerClose(_)|Serverbound::ContainerButtonClick{..}){return MenuAction::Vanilla;}
        if self.peers.get(&id).is_none_or(|peer|peer.closing.is_some()){return MenuAction::Vanilla;}
        let Some(player)=self.player(id)else{return MenuAction::Vanilla;};
        let uuid = player.profile.id;
        let active = player.active_menu_id();
        if let Serverbound::ContainerButtonClick { container, button } = packet {
            return if self.cancel_menu_button(id, *container, *button) { MenuAction::Cancel } else { MenuAction::Vanilla };
        }
        let Serverbound::ContainerClick(click) = packet else {
            if !matches!(packet, Serverbound::ContainerClose(menu) if *menu == active) {
                return MenuAction::Cancel;
            }
            self.with_plugins(|vm, game| vm.close_container(game, uuid, active, "PLAYER"));
            return if self.player(id).is_some_and(|p| p.active_menu_id() == active) {
                MenuAction::Vanilla
            } else {
                MenuAction::Cancel
            };
        };
        if click.container != active
            || (!matches!(click.slot, -999 | -1) && !player.accepts_menu_slot(active, i32::from(click.slot)))
        {
            self.with_player(id, |p, commands, shared| p.reject_click(commands, shared));
            return MenuAction::Cancel;
        }
        let input=match click.input{
            ClickInput::Pickup=>InventoryInput::PickUp,
            ClickInput::QuickMove=>InventoryInput::Move,
            ClickInput::Swap=>InventoryInput::Swap,
            ClickInput::Clone=>InventoryInput::Clone,
            ClickInput::Throw=>InventoryInput::Drop,
            ClickInput::QuickCraft=>InventoryInput::Drag,
            ClickInput::PickupAll=>InventoryInput::Collect,
        };
        let click=InventoryClick{id:click.container,raw:i32::from(click.slot),button:i32::from(click.button),input};
        if click.raw==0 && click.input!=InventoryInput::Drag && self.listens_for(calcite_plugins::smp_events::CRAFT)
            && let Some(cancel)=self.craft_event(id,Some(click)) { return if cancel{MenuAction::Cancel}else{MenuAction::Vanilla}; }
        let action=self.with_plugins(|vm,game|vm.begin_click(game,uuid,click));
        if matches!(action, MenuAction::Cancel) {
            self.with_player(id, |player, commands, shared| player.reject_click(commands, shared));
        }
        action
    }

    pub(in crate::game) fn after_menu_packet(&mut self,action:MenuAction){
        if !matches!(action,MenuAction::Vanilla){
            self.with_plugins(|vm,game|vm.finish_click(game,action));
        }
    }

    pub(in crate::game) fn with_menu_actor<T>(&mut self, id: ConnectionId, act: impl FnOnce(&mut PlayListener, &mut Acting) -> T) -> Option<T> {
        let mut others = Vec::new();
        let mut followups = Vec::new();
        let result = self.with_scored_player(id, &mut others, |player, commands, shared, scores| {
            let mut acting = Acting::new(commands, false, shared, scores, player.level_index());
            let result = act(player, &mut acting);
            acting.finish(&mut followups);
            result
        });
        self.broadcast_from(id, &others);
        for followup in followups { self.follow_up(id, followup); }
        result
    }

    pub(in crate::game) fn notify_menu_close(&mut self, id: ConnectionId, reason: &str) {
        let Some(player) = self.player(id) else { return };
        let (uuid, menu) = (player.uuid(), player.active_menu_id());
        if menu != 0 {
            self.with_plugins(|vm, game| vm.close_container(game, uuid, menu, reason));
        }
    }

    pub(in crate::game) fn close_server_menu(&mut self, id: ConnectionId, menu: i32, reason: &str) {
        if !self.player(id).is_some_and(|p| p.active_menu_id() == menu) { return; }
        self.notify_menu_close(id, reason);
        self.with_menu_actor(id, |p, acting| {
            if p.active_menu_id() == menu { p.close_menu(acting); }
        });
    }

    pub(in crate::game) fn open_vanilla_menu(&mut self, id: ConnectionId, kind: MenuKind, title: Tag, stat: Option<&str>) {
        let Some(player) = self.player(id) else { return };
        let (uuid, level, previous) = (player.uuid(), player.level_index(), player.active_menu_id());
        self.notify_menu_close(id, "OPEN_NEW");
        if !self.player(id).is_some_and(|p| p.active_menu_id() == previous && p.level_index() == level) { return; }
        let Some(menu) = self.with_menu_actor(id, |p, acting| p.prepare_menu(kind, acting)) else { return };
        let ty = kind.inventory_type(&self.shared.world.levels[level]);
        let allowed = self.plugins.is_none() || self.with_plugins(|vm, game| {
            vm.open_container(game, uuid, menu, ty, kind.top_size(), Message::from_tag(&title))
        });
        self.with_menu_actor(id, |p, acting| p.finish_open_menu(menu, &title, stat, allowed, acting));
    }

    pub(in crate::game) fn menu_drag(&mut self, id: ConnectionId, drag: Drag) {
        let Some(player) = self.player(id).filter(|p| p.active_menu_id() == drag.menu) else { return };
        let uuid = player.uuid();
        let slots = drag.slots.iter().map(|(i, stack)| Some((*i as i32, Item::from_stack(stack)?))).collect::<Option<Vec<_>>>();
        let change = if let (Some(old), Some(slots)) = (Item::from_stack(&drag.old), slots) && !slots.is_empty() {
            let mut cursor = old.clone();
            cursor.amount = drag.remaining;
            self.with_plugins(|vm, game| vm.drag_items(game, uuid, drag.single, old, cursor, &slots))
        } else {
            Change::Cancel
        };
        self.with_menu_actor(id, |p, acting| p.apply_drag(drag, change, acting));
        self.sync_viewed_chest(id);
        self.sync_viewed_mount(id);
    }

    pub(in crate::game) fn swap_player_hands(&mut self, id: ConnectionId) {
        let Some(uuid) = self.player(id).map(PlayListener::uuid) else { return };
        let change = self.with_plugins(|vm, game| vm.swap_hands(game, uuid));
        self.with_menu_actor(id, |player, acting| player.swap_hands(change, acting));
    }

    pub(in crate::game) fn prepare_anvil(&mut self, id: ConnectionId, menu: i32) {
        if !self.pending_anvils.contains(&(id, menu)) {
            self.pending_anvils.push((id, menu));
        }
        if self.plugins.is_some() {
            self.with_plugins(|vm, game| game.prepare_anvils(vm));
        }
    }

    pub(super) fn prepare_anvils(&mut self, vm: &mut calcite_plugins::Plugins) {
        let mut index = 0;
        while let Some(&(id, menu)) = self.pending_anvils.get(index) {
            index += 1;
            let Some(player) = self.player(id).filter(|p| p.active_menu_id() == menu) else { continue };
            let uuid = player.uuid();
            let result = self.menu_slot(uuid, menu, 2).unwrap_or_else(Item::empty);
            if let Change::Replace(replacement) = vm.prepare_anvil(self, uuid, result) {
                self.set_menu_slot(uuid, menu, 2, &replacement);
            }
            self.with_player(id, |p, commands, shared| {
                if p.active_menu_id() == menu { p.resync_menu(commands, shared); }
            });
        }
        self.pending_anvils.clear();
    }

    fn show_inventory(&mut self,uuid:u128,screen:Option<(i32,&Tag,Vec<PluginSlot>,calcite_plugins::MenuSpec)>)->bool{
        let Some(id)=self.player_by_uuid(uuid)else{return false;};
        let mut others=Vec::new();
        let mut followups=Vec::new();
        let result=self.with_scored_player(id,&mut others,|player,commands,shared,scores|
            player.show_inventory(screen,commands,shared,scores,&mut followups)
        );
        self.broadcast_from(id,&others);
        for followup in followups{self.follow_up(id,followup);}
        result.unwrap_or(false)
    }
}

impl Inventory for Game {
    fn potion_contents(&self,item:&Item)->(i32,Vec<calcite_plugins::PotionEffect>){
        let stack=item.stack();
        let potion=crate::game::entities::projectile::brew(stack.as_ref().and_then(|item|item.potion_contents()));
        (potion.color,potion.effects.iter().map(|effect|effect.as_plugin_effect()).collect())
    }

    fn damage_item(&mut self,owner:Option<u128>,item:&Item,amount:i32)->Option<Item>{
        let mut stack=item.stack()?;
        if let Some(uuid)=owner {
            self.change_player(uuid,|player,arena|player.wear_stack(&mut stack,amount,arena))?;
        } else {
            let tool=stack.clone();
            let level=self.shared.world.levels.first()?;
            stack.hurt_and_break_unowned(amount,&mut super::super::enchanted_conditions::tool_checks(level,&tool));
        }
        if stack.count<=0{Some(Item::empty())}else{Item::from_stack(&stack)}
    }

    fn parse_predicate(&self,input:&str,block:bool)->Result<usize,String>{
        use super::super::commands::{parse_block_predicate,parse_item_predicate};
        let mut reader=calcite_brigadier::StringReader::new(input);
        if block{parse_block_predicate(&mut reader).map(|_|())}else{parse_item_predicate(&mut reader).map(|_|())}
            .map_err(|error|error.message.translation_key().unwrap_or("command.unknown.argument").to_owned())?;
        Ok(reader.cursor())
    }

    fn parse_item(&self,input:&str)->Result<(Item,usize),String>{
        use super::super::commands::{parse_item,create_stack};
        let mut reader=calcite_brigadier::StringReader::new(input);
        let stack=parse_item(&mut reader).and_then(|item|create_stack(&item,1))
            .map_err(|error|error.message.translation_key().unwrap_or("arguments.item.malformed").to_owned())?;
        Ok((Item::from_stack(&stack).ok_or("arguments.item.malformed")?,reader.cursor()))
    }
    fn next_menu_id(&mut self,uuid:u128)->i32{
        self.player_by_uuid(uuid).and_then(|id|self.player_mut(id)).map_or(-1,|player|player.reserve_inventory())
    }

    fn open_inventory(&mut self,uuid:u128,menu:i32,title:&Message,slots:&[MenuSlot],spec:calcite_plugins::MenuSpec)->bool{
        let Some(slots)=decode_slots(slots)else{return false;};
        self.show_inventory(uuid,Some((menu,&message_tag(title),slots,spec)))
    }

    fn open_trading(&mut self,player:u128,merchant:u128)->Option<i32>{
        let origin=self.player_by_uuid(player)?;
        let super::super::commands::Target::Entity(level,id)=self.target_by_uuid(merchant)? else{return None};
        if self.player(origin)?.level_index()!=level{return None;}
        self.ensure_villager_offers(level,id);
        self.ensure_wanderer_offers(level,id);
        self.start_trading(level,id,origin);
        self.player(origin)?.trading_menu(id)
    }

    fn trade_uses(&self,player:u128,menu:i32)->Option<Vec<i32>>{
        self.player(self.player_by_uuid(player)?)?.trade_uses(menu)
    }

    fn retitle_inventory(&mut self,uuid:u128,menu:i32,title:&Message)->bool{
        let Some(id)=self.player_by_uuid(uuid)else{return false;};
        let title=message_tag(title);
        self.with_player(id,|player,commands,shared|player.retitle_menu(commands,shared,menu,&title)).unwrap_or(false)
    }

    fn menu_slot(&self, uuid: u128, menu: i32, raw: i32) -> Option<Item> {
        let player = self.player(self.player_by_uuid(uuid)?)?;
        Item::from_stack(player.raw_menu_slot(&self.shared, menu, raw)?)
    }

    fn set_menu_slot(&mut self, uuid: u128, menu: i32, raw: i32, item: &Item) -> bool {
        let Some(id) = self.player_by_uuid(uuid) else { return false };
        let stack = item.stack();
        if stack.is_none() && !item.is_empty() { return false; }
        self.with_menu_actor(id, |p, acting| p.write_menu_slot(menu, raw, stack, acting)).unwrap_or(false)
    }

    fn menu_items(&self,uuid:u128,menu:i32)->Option<Vec<Item>>{
        self.player(self.player_by_uuid(uuid)?)?.plugin_slots(menu)?
            .map(|slot|match slot{Some(stack)=>Item::from_stack(stack),None=>Some(Item::empty())}).collect()
    }

    fn update_inventory(&mut self,uuid:u128,menu:i32,slots:&[MenuSlot],force:bool)->bool{
        let Some(id)=self.player_by_uuid(uuid)else{return false;};
        let Some(slots)=decode_slots(slots)else{return false;};
        let mut others=Vec::new();
        let mut followups=Vec::new();
        let updated=self.with_scored_player(id,&mut others,|player,commands,shared,scores|
            player.replace_plugin_slots(menu,slots,commands,shared,scores,&mut followups)
        );
        if updated!=Some(true){return false;}
        self.broadcast_from(id,&others);
        for followup in followups{self.follow_up(id,followup);}
        if force{
            self.with_player(id,|player,commands,shared|player.resync_menu(commands,shared));
        }else{broadcast_inventory(self,id);}
        true
    }

    fn close_inventory(&mut self,uuid:u128){self.show_inventory(uuid,None);}

    fn slot_overlay(&mut self,uuid:u128,menu:i32,slot:i32,item:&Item){
        if let Some(id)=self.player_by_uuid(uuid){
            let stack=item.stack();
            self.with_player(id,|player,commands,_|player.send_slot_overlay(commands,menu,slot,stack.as_ref()));
        }
    }

    fn crafting_menu(&self, uuid: u128) -> Option<(i32, usize)> {
        Some(self.player(self.player_by_uuid(uuid)?)?.plugin_crafting_menu())
    }

    fn crafting_item(&self, uuid: u128, menu:i32, slot:usize) -> Option<Item> {
        match self.player(self.player_by_uuid(uuid)?)?.plugin_crafting_item(menu,slot)? {
            Some(stack) => Item::from_stack(stack), None => Some(Item::empty()),
        }
    }

    fn edit_crafting(&mut self, uuid: u128, menu:i32, change:calcite_plugins::CraftingEdit) -> bool {
        let Some(id) = self.player_by_uuid(uuid) else { return false };
        if !self.with_player(id, |player, commands, shared| player.edit_crafting(menu,change,commands,shared)).unwrap_or(false) { return false; }
        broadcast_inventory(self,id);
        true
    }

    fn selected_slot(&self, uuid: u128) -> i32 {
        self.player_by_uuid(uuid).and_then(|id| self.player(id)).map_or(0, |p| i32::from(p.selected_hotbar_slot()))
    }

    fn item(&self, uuid: u128, slot: i32) -> Option<Item> {
        let player = self.player(self.player_by_uuid(uuid)?)?;
        let stack = player.slot_item(inventory_slot(slot)?)??;
        Item::from_stack(stack)
    }

    fn set_item(&mut self, uuid: u128, slot: i32, item: &Item) -> bool {
        let Some(id) = self.player_by_uuid(uuid) else { return false };
        let Some(slot) = inventory_slot(slot) else { return false };
        let Some(player) = self.player_mut(id) else { return false };
        let stack = item.stack();
        if !item.is_empty() && stack.is_none() { return false; }
        if (500..=503).contains(&slot) {
            return self.edit_crafting(uuid,0,calcite_plugins::CraftingEdit::Slot((slot-499) as usize,stack));
        }
        player.replace_slot_item(slot, stack);
        broadcast_inventory(self, id);
        true
    }

    fn add_item(&mut self, uuid: u128, item: &Item) -> i32 {
        let Some(id) = self.player_by_uuid(uuid) else { return item.amount };
        let Some(player) = self.player_mut(id) else { return item.amount };
        let Some(mut stack) = item.stack() else { return item.amount };
        player.insert_item(&mut stack, false);
        broadcast_inventory(self, id);
        stack.count
    }

    fn sync_inventory(&mut self, uuid: u128) {
        if let Some(id) = self.player_by_uuid(uuid) { broadcast_inventory(self, id); }
    }

}
