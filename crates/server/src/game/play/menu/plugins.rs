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
    pub(in crate::game) fn active_menu_id(&self) -> i32 {
        self.menus.active().id
    }

    pub(in crate::game) fn accepts_menu_slot(&self, id: i32, raw: i32) -> bool {
        let menu = self.menus.active();
        menu.id == id && (0..menu.slot_count() as i32).contains(&raw)
    }

    pub(in crate::game) fn raw_menu_slot<'a>(&'a self, shared: &'a Shared, id: i32, raw: i32) -> Option<&'a ItemStack> {
        if !self.accepts_menu_slot(id, raw) { return None; }
        let menu = self.menus.active();
        let holders = self.holders(&shared.world.levels[self.level]);
        super::shown(menu.kind, &menu.contents, &menu.owners, &holders, raw as usize)
    }

    pub(in crate::game) fn write_menu_slot(&mut self, id: i32, raw: i32, stack: Option<ItemStack>, acting: &mut Acting) -> bool {
        if !self.accepts_menu_slot(id, raw) { return false; }
        self.set_slot_contents(raw as usize, stack, acting);
        if acting.anvil.is_none() {
            self.broadcast_inventory(acting.commands, acting.shared, acting.scores.board, &mut acting.others);
        }
        true
    }

    pub(in crate::game) fn reject_click(&mut self, commands: &Outbox, shared: &Shared) {
        self.menus.active_mut().reset_quick_craft();
        self.resync_menu(commands, shared);
    }

    pub(in crate::game) fn craft_snapshot(&mut self, click: Option<i32>, shared: &mut Shared) -> Option<(i32, Option<u16>, Vec<Option<ItemStack>>)> {
        let menu = self.menus.active();
        if !menu.kind.crafts() { return None; }
        if let Some(id) = click {
            if id != menu.id || menu.contents.result.is_none() || self.is_spectator() || !self.is_alive() || !self.menu_still_valid(shared) { return None; }
        } else if !menu.contents.prepare { return None; }
        let menu = self.menus.active_mut();
        menu.contents.prepare = false;
        let recipe = menu.contents.result.as_ref().and(menu.contents.recipe_used).and_then(|id| {
            let data = menu.contents.recipe_set.as_ref()?;
            calcite_data::recipes().id_of(&data.recipe(id).name)
        });
        let slots = std::iter::once(menu.contents.result.clone()).chain(menu.contents.craft.iter().cloned()).collect();
        Some((menu.id, recipe, slots))
    }

    pub(in crate::game) fn apply_crafting(&mut self, id: i32, before: &[Option<ItemStack>], slots: Vec<calcite_plugins::Item>, commands: &Outbox, shared: &Shared) -> bool {
        let menu = self.menus.active_mut();
        if menu.id != id || !menu.kind.crafts() || slots.len() != before.len() || menu.contents.result != before[0] || menu.contents.craft != before[1..] { return false; }
        let mut changed = false;
        for (i, slot) in slots.into_iter().enumerate() {
            let stack = slot.stack();
            if stack == before[i] { continue; }
            if i == 0 { menu.contents.result = stack; } else { menu.contents.craft[i - 1] = stack; }
            changed = true;
        }
        let exists = menu.contents.result.is_some();
        if changed { self.resync_menu(commands, shared); }
        exists
    }
    pub fn reserve_inventory(&mut self)->i32{
        self.menus.next_counter()
    }

    pub fn trading_menu(&self,trader:i32)->Option<i32>{
        (self.open_merchant_id()==Some(trader)).then(||self.menus.active().id)
    }

    pub fn trade_uses(&self,id:i32)->Option<Vec<i32>>{
        let menu=self.menus.open.as_ref().filter(|m|m.id==id)?;
        Some(menu.contents.merchant.offers.as_ref()?.iter().map(|o|o.uses).collect())
    }

    pub fn plugin_slots(&self,id:i32)->Option<impl Iterator<Item=Option<&ItemStack>>>{
        use super::layout::Place;
        let menu=self.menus.open.as_ref().filter(|m|m.id==id)?;
        let count=match menu.kind {
            Kind::Merchant(_)=>3,
            _ if !menu.contents.plugin.is_empty()=>menu.contents.plugin.len(),
            _=>return None,
        };
        Some((0..count).map(|index|match menu.kind.slot(index).0 {
            Place::Craft(i)=>menu.contents.craft[i].as_ref(),
            Place::Result=>menu.contents.result.as_ref(),
            Place::Plugin(i)=>menu.contents.plugin[i].item.as_ref(),
            _=>None,
        }))
    }

    pub fn show_inventory(&mut self,screen:Option<(i32,&Tag,Vec<PluginSlot>,calcite_plugins::MenuSpec)>,
        commands:&Outbox,shared:&mut Shared,scores:&mut Scores,followups:&mut Vec<Followup>)->bool {
        use calcite_plugins::MenuSpec;
        use super::Station;
        if let Some((id,_,slots,_))=&screen && (*id!=self.menus.counter||slots.is_empty()||slots.len()>54){return false;}
        let mut acting=Acting::new(commands,false,shared,scores,self.level);
        if self.menus.open.is_some(){self.close_menu(&mut acting);}
        if let Some((id,title,slots,spec))=screen{
            let kind=match &spec {
                MenuSpec::Storage(name)=>{
                    let Some(menu)=calcite_data::entry_id("minecraft:menu",&format!("minecraft:{name}"))else{return false};
                    let storage=Storage::Plugin{size:slots.len(),menu:menu as i32};
                    Kind::Chest{rows:slots.len()/9,storage,jukebox:None}
                }
                MenuSpec::Station("crafting",pos)=>Kind::Crafting(*pos),
                MenuSpec::Station(name,pos)=>{
                    let Some(station)=[Station::Stonecutter,Station::Loom,Station::Cartography,Station::Smithing,
                        Station::Grindstone,Station::Anvil,Station::Enchanting,Station::Beacon]
                        .into_iter().find(|s|s.menu_type().strip_prefix("minecraft:")==Some(*name))else{return false};
                    Kind::Station{pos:*pos,station}
                }
                MenuSpec::Merchant(_)=>Kind::Merchant(self.entity_id()),
            };
            let mut menu=Menu::new(id,kind);
            if let MenuSpec::Merchant(offers)=spec {menu.contents.merchant.offers=Some(offers);}
            menu.contents.plugin=slots;
            self.install_menu(menu, &acting);
            self.finish_open_menu(id, title, None, true, &mut acting);
            if let Some(offers)=&self.menus.active().contents.merchant.offers {
                let mut bytes=Vec::new();
                calcite_items::write_offers(offers,&mut bytes);
                let progress=play::MerchantProgress{level:0,xp:0,show_progress:false,can_restock:false};
                send(commands,play::merchant_offers(id,&bytes,&progress));
            }
        }
        acting.finish(followups);
        true
    }

    pub fn replace_plugin_slots(&mut self,id:i32,slots:Vec<PluginSlot>,commands:&Outbox,shared:&mut Shared,
        scores:&mut Scores,followups:&mut Vec<Followup>)->bool{
        let Some(menu)=&mut self.menus.open else{return false;};
        if menu.id!=id{return false;}
        let expected=if matches!(menu.kind,Kind::Merchant(_)){3}else{menu.contents.plugin.len()};
        if slots.is_empty()||expected!=slots.len(){return false;}
        if matches!(menu.kind,Kind::Merchant(_)|Kind::Crafting(_)|Kind::Station{..}){
            let mut acting=Acting::new(commands,false,shared,scores,self.level);
            let mut changed=0u32;
            for (index,(current,slot)) in self.plugin_slots(id).unwrap().zip(&slots).enumerate(){
                let same=match (current,&slot.item) {
                    (None,None)=>true,
                    (Some(a),Some(b))=>a.count==b.count&&a.same_item_same_components(b),
                    _=>false,
                };
                if !same{changed|=1<<index;}
            }
            for (index,slot) in slots.into_iter().enumerate(){
                if changed & (1<<index)!=0{self.set_slot_contents(index,slot.item,&mut acting);}
            }
            acting.finish(followups);
        }else{menu.contents.plugin=slots;}
        true
    }

    pub fn retitle_menu(&mut self,commands:&Outbox,shared:&Shared,id:i32,title:&Tag)->bool{
        let Some(menu)=self.menus.open.as_ref().filter(|menu|menu.id==id)else{return false;};
        send(commands,play::open_screen(id,menu.kind.menu_type(),title));
        self.resync_menu(commands,shared);
        true
    }

    pub fn resync_menu(&mut self,commands:&Outbox,shared:&Shared){
        if self.menus.active().suppressed { return; }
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
