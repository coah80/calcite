use super::{PLAYER,INVENTORY,PLAYER_INVENTORY,invalid_slot,native::CRAFT_GRID};
use crate::java::arg;
use crate::vm::{Data,Execution,Member,Result,Value};

pub(super) const VIEW:&str="org/bukkit/inventory/InventoryView";
const CRAFT_VIEW:&str="org/bukkit/craftbukkit/inventory/CraftInventoryView";
pub(super) const TYPE:&str="org/bukkit/event/inventory/InventoryType";
pub(super) const OPEN:&str="org/bukkit/event/inventory/InventoryOpenEvent";
pub(super) const CLOSE:&str="org/bukkit/event/inventory/InventoryCloseEvent";
pub(super) const CLICK:&str="org/bukkit/event/inventory/InventoryClickEvent";
pub(in crate::api) const CUSTOM:&str="org/bukkit/craftbukkit/inventory/CraftInventoryCustom";
pub(in crate::api) const MINECRAFT_INVENTORY:&str="org/bukkit/craftbukkit/inventory/CraftInventoryCustom$MinecraftInventory";

pub(super) fn inventory_type(name:&str)->(i32,&'static str,&'static str,Option<&'static str>){
    match name{
        "CHEST"=>(27,"Chest","container.chest",Some("generic_9x3")),
        "DISPENSER"=>(9,"Dispenser","container.dispenser",Some("generic_3x3")),
        "DROPPER"=>(9,"Dropper","container.dropper",Some("generic_3x3")),
        "FURNACE"=>(3,"Furnace","container.furnace",Some("furnace")),
        "WORKBENCH"=>(10,"Crafting","container.crafting",Some("crafting")),
        "CRAFTING"=>(5,"Crafting","container.crafting",None),
        "ENCHANTING"=>(2,"Enchant","container.enchant",Some("enchantment")),
        "BREWING"=>(5,"Brewing Stand","container.brewing",Some("brewing_stand")),
        "PLAYER"=>(41,"Inventory","container.inventory",None),
        "CREATIVE"=>(9,"Item Selection","itemGroup.search",None),
        "MERCHANT"=>(3,"Villager","entity.minecraft.villager",Some("merchant")),
        "ENDER_CHEST"=>(27,"Ender Chest","container.enderchest",Some("generic_9x3")),
        "ANVIL"=>(3,"Repair & Name","container.repair",Some("anvil")),
        "SMITHING"|"SMITHING_NEW"=>(4,"Upgrade Gear","container.upgrade",Some("smithing")),
        "BEACON"=>(1,"Beacon","container.beacon",Some("beacon")),
        "HOPPER"=>(5,"Item Hopper","container.hopper",Some("hopper")),
        "SHULKER_BOX"=>(27,"Shulker Box","container.shulkerBox",Some("shulker_box")),
        "BARREL"=>(27,"Barrel","container.barrel",Some("generic_9x3")),
        "BLAST_FURNACE"=>(3,"Blast Furnace","container.blast_furnace",Some("blast_furnace")),
        "LECTERN"=>(1,"Lectern","block.minecraft.lectern",Some("lectern")),
        "SMOKER"=>(3,"Smoker","container.smoker",Some("smoker")),
        "LOOM"=>(4,"Loom","container.loom",Some("loom")),
        "CARTOGRAPHY"=>(3,"Cartography Table","container.cartography_table",Some("cartography_table")),
        "GRINDSTONE"=>(3,"Repair & Disenchant","container.grindstone_title",Some("grindstone")),
        "STONECUTTER"=>(2,"Stonecutter","container.stonecutter",Some("stonecutter")),
        "CHISELED_BOOKSHELF"=>(6,"Chiseled Bookshelf","block.minecraft.chiseled_bookshelf",None),
        "SHELF"=>(3,"Shelf","block.minecraft.oak_shelf",None),
        "JUKEBOX"=>(1,"Jukebox","block.minecraft.jukebox",None),
        "DECORATED_POT"=>(1,"Decorated Pot","block.minecraft.decorated_pot",None),
        "CRAFTER"=>(9,"Crafter","container.crafter",Some("crafter_3x3")),
        _=>(1,"Composter","block.minecraft.composter",None),
    }
}

pub(super) fn recognized(name:&str)->bool{
    matches!(name,VIEW|CRAFT_VIEW|CUSTOM|MINECRAFT_INVENTORY|OPEN|CLOSE|CLICK)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    match target{
        VIEW=>name==CRAFT_VIEW,
        "net/minecraft/world/Container"=>name==MINECRAFT_INVENTORY,
        INVENTORY|"org/bukkit/craftbukkit/inventory/CraftInventory"=>name==CUSTOM,
        "org/bukkit/event/inventory/InventoryEvent"=>matches!(name,OPEN|CLOSE|CLICK),
        "org/bukkit/event/Cancellable"=>matches!(name,OPEN|CLICK),
        "org/bukkit/event/inventory/InventoryInteractEvent"=>name==CLICK,
        _=>false,
    }
}

impl Execution<'_>{
    pub(in crate::api) fn inventory_handle(&mut self,this:Value)->Result<Value>{
        let handle=self.field(this,"inventory");
        if handle!=Value::Null||self.vm.heap.class(this)?!=CUSTOM{return Ok(handle);}
        let cached=self.field(this,"minecraftInventory");
        if cached!=Value::Null{return Ok(cached);}
        let handle=self.new_object(MINECRAFT_INVENTORY)?;
        self.put(handle,"bukkit",this)?;
        self.put(this,"minecraftInventory",handle)?;
        Ok(handle)
    }

    pub(in crate::api) fn custom_title(&mut self,handle:Value,write:Option<Value>)->Result<Value>{
        let inventory=self.field(handle,"bukkit");
        if let Some(title)=write{self.put(inventory,"title",title)?;}
        let title=self.field(inventory,"title");
        if title==Value::Null||self.vm.heap.class(title)?=="java/lang/String"{return Ok(title);}
        let message=self.message(title)?;
        self.string(message.serialize_legacy('§',true,true))
    }

    pub(super) fn build_view(&mut self, player:Value,top:Value,title:Value)->Result<Value>{
        let view=self.new_object(CRAFT_VIEW)?;
        let bottom=self.virtual_call(player,"getInventory","()Lorg/bukkit/inventory/PlayerInventory;",&[])?;
        self.put(view,"player",player)?;
        self.put(view,"top",top)?;
        self.put(view,"bottom",bottom)?;
        self.put(view,"title",title)?;
        Ok(view)
    }

    pub(super) fn current_view(&mut self,player:Value)->Result<Value>{
        let opened=self.field(player,"opened");
        if opened!=Value::Null{return Ok(opened);}
        let cached=self.field(player,"defaultView");
        if cached!=Value::Null{return Ok(cached);}
        let top=self.crafting_grid(self.id(player)?)?;
        let title=self.string("Crafting")?;
        let view=self.build_view(player,top,title)?;
        self.put(player,"defaultView",view)?;
        Ok(view)
    }

    pub(super) fn top_inventory(&mut self,view:Value)->Result<Value>{
        self.virtual_call(view,"getTopInventory","()Lorg/bukkit/inventory/Inventory;",&[])
    }

    pub(super) fn inventory_event(&mut self,event:Value,view:Value)->Result<()>{
        let player=self.virtual_call(view,"getPlayer","()Lorg/bukkit/entity/HumanEntity;",&[])?;
        let top=self.top_inventory(view)?;
        self.put(event,"view",view)?;
        self.put(event,"player",player)?;
        self.put(event,"inventory",top)
    }

    pub(super) fn view_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let class=self.vm.heap.class(this).unwrap_or(m.class);
        let first=||arg(args,0);
        let value=match (class,m.name){
            (TYPE,name)=>{
                let (size,title,key,menu)=inventory_type(self.text(this)?);
                match name{
                    "getDefaultSize"=>Int(size),
                    "getDefaultTitle"=>self.string(title)?,
                    "defaultTitle"=>self.component(crate::Message::content(crate::message::Content::Language{
                        key:key.into(),fallback:Some(title.into()),arguments:Vec::new()
                    }))?,
                    "isCreatable"=>menu.is_some().into(),
                    "getMenuType"=>if let Some(menu)=menu{self.named("org/bukkit/inventory/MenuType",menu)?}else{Null},
                    _=>return Ok(None),
                }
            }
            (super::super::BUKKIT|super::super::CRAFT_SERVER|super::super::SERVER,"createInventory")=>{
                let size=match arg(args,1)?{
                    Int(n)=>n,
                    kind if self.text(kind)?=="CHEST"=>27,
                    _=>return Ok(None),
                };
                if !(9..=54).contains(&size)||size%9!=0{return Err(invalid_slot());}
                let inv=self.allocate(CUSTOM,Data::Values(vec![Null;size as usize]))?;
                let title=if let Some(&v)=args.get(2){v}else{self.string("Chest")?};
                self.put(inv,"title",title)?;
                self.put(inv,"holder",first()?)?;
                inv
            }
            (PLAYER,"openInventory") if m.descriptor.starts_with("(Lorg/bukkit/inventory/Inventory;")=>self.open_window(this,first()?)?,
            (PLAYER,"closeInventory")=>{self.close_window(self.id(this)?,"PLUGIN",true)?;Null}
            (CUSTOM|INVENTORY|PLAYER_INVENTORY,"getViewers")=>{
                let owner=self.id(this).ok();
                let mut ids=self.vm.bindings.windows.iter().filter_map(|(&id,w)|{
                    let same=owner.is_some()&&self.id(w.top).ok()==owner&&self.field(w.top,"base")==self.field(this,"base");
                    (w.top==this||same).then_some(id)
                }).collect::<Vec<_>>();
                if class==PLAYER_INVENTORY&&let Some(owner)=owner&&self.server()?.online().contains(&owner)&&!ids.contains(&owner){ids.push(owner);}
                let players=ids.into_iter().map(|id|self.sender(crate::Sender::Player(id))).collect::<Result<_>>()?;
                self.list(players)?
            }
            (PLAYER,"getOpenInventory")=>self.current_view(this)?,
            (PLAYER,"getItemOnCursor")=>self.read_slot(self.id(this)?,499,true)?,
            (PLAYER,"setItemOnCursor")=>{self.write_slot(self.id(this)?,499,first()?)?;Null}
            (CRAFT_GRID,"getType")=>self.enum_value(TYPE,"CRAFTING")?,
            (PLAYER_INVENTORY,"getType")=>self.enum_value(TYPE,"PLAYER")?,
            (INVENTORY,"getType") if self.field(this,"base")==Int(200)=>self.enum_value(TYPE,"ENDER_CHEST")?,
            (CRAFT_VIEW,"getTopInventory")=>self.field(this,"top"),
            (CRAFT_VIEW,"getBottomInventory")=>self.field(this,"bottom"),
            (CRAFT_VIEW,"getPlayer")=>self.field(this,"player"),
            (CRAFT_VIEW,"getType")=>self.virtual_call(self.field(this,"top"),"getType","()Lorg/bukkit/event/inventory/InventoryType;",&[])?,
            (CRAFT_VIEW,"getTitle"|"getOriginalTitle"|"title")=>{
                let title=self.field(this,"title");
                if m.name!="title"&&self.vm.heap.class(title).ok()==Some("java/lang/String"){title}else{
                    let message=self.message(title)?;
                    if m.name=="title"{self.component(message)?}else{self.string(message.serialize_legacy('§',true,true))?}
                }
            }
            (CRAFT_VIEW,"getCursor")=>self.read_slot(self.id(self.field(this,"player"))?,499,false)?,
            (CRAFT_VIEW,"setCursor")=>{self.write_slot(self.id(self.field(this,"player"))?,499,first()?)?;Null}
            (OPEN|CLOSE,"<init>")=>{
                self.inventory_event(this,first()?)?;
                if let Some(&reason)=args.get(1){self.put(this,"reason",reason)?;}
                Null
            }
            (OPEN|CLOSE|CLICK,"getView")=>self.field(this,"view"),
            (OPEN|CLOSE|CLICK,"getInventory")=>self.field(this,"inventory"),
            (OPEN|CLOSE|CLICK,"getWhoClicked"|"getPlayer")=>self.field(this,"player"),
            (CLOSE,"getReason")=>self.field(this,"reason"),
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
