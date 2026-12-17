use calcite_items::ItemStack;
use calcite_nbt::Tag;
use calcite_protocol::play;
use crate::game::{Shared,send};
use crate::outbox::Outbox;
use super::super::{Followup,PlayListener,Scores};
use super::{Acting,Kind,Menu,Storage,encoded,sync};

pub struct PluginSlot{
    pub item:Option<ItemStack>,
    pub place:bool,
    pub pickup:bool,
    pub limit:i32,
}

impl PlayListener{
    pub fn reserve_inventory(&mut self)->i32{
        self.menus.next_counter()
    }

    pub fn plugin_slots(&self, id:i32)->Option<&[PluginSlot]>{
        let menu=self.menus.open.as_ref()?;
        (menu.id==id&&!menu.contents.plugin.is_empty()).then_some(&menu.contents.plugin)
    }

    pub fn show_inventory(&mut self,screen:Option<(i32,&Tag,Vec<PluginSlot>)>,commands:&Outbox,shared:&mut Shared,scores:&mut Scores,followups:&mut Vec<Followup>)->bool{
        if let Some((id,_,slots))=&screen && (*id!=self.menus.counter||slots.is_empty()||slots.len()>54||!slots.len().is_multiple_of(9)){return false;}
        let mut acting=Acting::new(commands,false,shared,scores,self.level);
        if self.menus.open.is_some(){self.close_menu(&mut acting);}
        if let Some((id,title,slots))=screen{
            let kind=Kind::Chest{rows:slots.len()/9,storage:Storage::Plugin,jukebox:None};
            let mut menu=Menu::new(id,kind);
            menu.contents.plugin=slots;
            self.open_prepared_menu(menu,title,&mut acting);
        }
        acting.finish(followups);
        true
    }

    pub fn replace_plugin_slots(&mut self,id:i32,slots:Vec<PluginSlot>)->bool{
        let Some(menu)=&mut self.menus.open else{return false;};
        if menu.id!=id||slots.is_empty()||menu.contents.plugin.len()!=slots.len(){return false;}
        menu.contents.plugin=slots;
        true
    }

    pub fn retitle_menu(&mut self,commands:&Outbox,shared:&Shared,id:i32,title:&Tag)->bool{
        let Some(menu)=self.menus.open.as_ref().filter(|menu|menu.id==id)else{return false;};
        send(commands,play::open_screen(id,menu.kind.menu_type(),title));
        self.resync_menu(commands,shared);
        true
    }

    pub fn resync_menu(&mut self,commands:&Outbox,shared:&Shared){
        let holders=super::Holders{
            inventory:&self.inventory,
            ender:self.carried.ender_items(),
            level:&shared.world.levels[self.level],
        };
        for packet in self.menus.active_mut().content_packets(&holders){send(commands,packet);}
    }

    pub fn send_slot_overlay(&mut self,commands:&Outbox,id:i32,slot:i32,item:Option<&ItemStack>){
        let menu=self.menus.active_mut();
        if menu.id!=id||!(0..menu.slot_count() as i32).contains(&slot){return;}
        let state=sync::next_state(&mut menu.state_id);
        send(commands,play::container_set_slot(id,state,slot as i16,&encoded(item)));
    }
}
