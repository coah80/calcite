use calcite_nbt::Tag;
use calcite_plugins::{Inventory, Item, MenuSlot, Message, message_tag};
use super::super::play::PluginSlot;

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
        if self.plugins.is_none()||!matches!(packet,Serverbound::ContainerClick(_)|Serverbound::ContainerClose(_)){return MenuAction::Vanilla;}
        if self.peers.get(&id).is_none_or(|peer|peer.closing.is_some()){return MenuAction::Vanilla;}
        let Some(player)=self.player(id)else{return MenuAction::Vanilla;};
        let uuid=player.profile.id;
        let Serverbound::ContainerClick(click)=packet else{return MenuAction::Close(uuid);};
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
        let action=self.with_plugins(|vm,game|vm.begin_click(game,uuid,click));
        if matches!(action,MenuAction::Cancel){
            self.with_player(id,|player,commands,shared|player.resync_menu(commands,shared));
        }
        action
    }

    pub(in crate::game) fn after_menu_packet(&mut self,action:MenuAction){
        if !matches!(action,MenuAction::Vanilla){
            self.with_plugins(|vm,game|vm.finish_click(game,action));
        }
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
