use super::{invalid_slot,view};
use crate::vm::{Data,Execution,Result,Value};
use crate::BlockInventory;

pub(in crate::api) const CONTAINER:&str="org/bukkit/block/Container";

const TYPES:&[(&str,&str,&str)]=&[
    ("chest","org/bukkit/block/Chest","CHEST"),
    ("trapped_chest","org/bukkit/block/Chest","CHEST"),
    ("barrel","org/bukkit/block/Barrel","BARREL"),
    ("hopper","org/bukkit/block/Hopper","HOPPER"),
    ("shulker_box","org/bukkit/block/ShulkerBox","SHULKER_BOX"),
    ("dispenser","org/bukkit/block/Dispenser","DISPENSER"),
    ("dropper","org/bukkit/block/Dropper","DROPPER"),
    ("furnace","org/bukkit/block/Furnace","FURNACE"),
    ("blast_furnace","org/bukkit/block/BlastFurnace","BLAST_FURNACE"),
    ("smoker","org/bukkit/block/Smoker","SMOKER"),
    ("brewing_stand","org/bukkit/block/BrewingStand","BREWING"),
    ("lectern","org/bukkit/block/Lectern","LECTERN"),
    ("crafter","org/bukkit/block/Crafter","CRAFTER"),
];

fn container_entry(kind:&str)->Option<&'static (&'static str,&'static str,&'static str)>{
    let key=kind.strip_prefix("minecraft:").unwrap_or(kind);
    let key=if key.ends_with("_shulker_box"){"shulker_box"}else{key};
    TYPES.iter().find(|entry|entry.0==key)
}

pub(super) fn container_type(kind:&str)->(&'static str,&'static str){
    container_entry(kind).map_or((CONTAINER,"CHEST"),|entry|(entry.1,entry.2))
}

pub(in crate::api) fn known_container(kind:&str)->Option<&'static str>{
    container_entry(kind).map(|entry|entry.1)
}

pub(in crate::api) fn is_container(class:&str)->bool{
    class==CONTAINER||TYPES.iter().any(|entry|entry.1==class)
}

pub(in crate::api) fn container_class(kind:&str)->&'static str{container_type(kind).0}

impl Execution<'_>{
    pub(in crate::api) fn block_inventory_object(&mut self,state:Value,kind:&str,double:bool,data:Data)->Result<Value>{
        let title=if double{"Large Chest"}else{view::inventory_type(kind).1};
        let inventory=self.allocate(view::CUSTOM,data)?;
        let label=self.string(title)?;
        let ty=self.enum_value(view::TYPE,kind)?;
        self.put(inventory,"title",label)?;
        self.put(inventory,"type",ty)?;
        self.put(inventory,"holder",state)?;
        Ok(inventory)
    }

    fn locate_container(&mut self,state:Value,combined:bool)->Result<Option<BlockInventory>>{
        let world=self.level_index(self.field(state,"world"))?;
        let pos=self.position_from(&[state])?;
        self.server_mut().map(|server|server.container(world,pos,combined))
    }

    pub(in crate::api) fn capture_inventory(&mut self,state:Value)->Result<()>{
        let Some(container)=self.locate_container(state,false)?else{return Ok(());};
        let mut slots=Vec::with_capacity(container.len());
        for slot in 0..container.len(){
            let value=match self.server_mut()?.container_item(container,slot,false){
                Some(item)=>self.item_value(item)?,
                None=>Value::Null
            };
            slots.push(value);
        }
        let inventory=self.block_inventory_object(state,container_type(container.block).1,container.second.is_some(),Data::Values(slots))?;
        self.put(state,"capturedInventory",inventory)
    }

    pub(in crate::api) fn block_inventory(&mut self,state:Value,method:&str)->Result<Value>{
        let snapshot=self.field(state,"capturedInventory");
        if method=="getSnapshotInventory"||self.field(state,"world")==Value::Null{return Ok(snapshot);}
        let Some(container)=self.locate_container(state,method=="getInventory")?else{return Ok(snapshot);};
        self.block_inventory_object(state,container_type(container.block).1,container.second.is_some(),Data::Container(Box::new(container)))
    }

    pub(in crate::api) fn apply_inventory(&mut self,state:Value)->Result<bool>{
        let snapshot=self.field(state,"capturedInventory");
        if snapshot==Value::Null{return Ok(true);}
        let Some(container)=self.locate_container(state,false)?else{return Ok(false);};
        let contents=self.vm.heap.values(snapshot)?.to_vec();
        if contents.len()!=container.len(){return Ok(false);}
        let items=contents.into_iter().map(|value|{
            if value==Value::Null{Ok(crate::Item::empty())}else{self.item_data(value)?.canonical().ok_or_else(invalid_slot)}
        }).collect::<Result<Vec<_>>>()?;
        for (index,item) in items.iter().enumerate(){
            let old=self.server_mut()?.container_item(container,index,false);
            if old.as_ref()==Some(item)||old.is_none()&&item.is_empty(){continue;}
            if !self.server_mut()?.set_container_item(container,index,item){return Ok(false);}
        }
        Ok(true)
    }
}
