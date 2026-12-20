use calcite_data::ContainerKind;
use calcite_items::ItemStack;
use calcite_nbt::{Compound,Tag};

use super::{containers::{container_type,CONTAINER},set_tag,view};
use crate::Item;
use crate::api::worlds::spawner;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const CONTENTS:&str="minecraft:container";
const TILE:&str="minecraft:block_entity_data";
const PERSISTENT:&str="PublicBukkitValues";

fn invalid()->Fault{Fault::new("java/lang/IllegalArgumentException","incompatible block state for item")}

impl Execution<'_>{
    fn stored_inventory(&mut self,state:Value,kind:&str,item:&Item)->Result<()>{
        let size=view::inventory_type(kind).0 as usize;
        let mut values=vec![Value::Null;size];
        let stack=item.stack().ok_or_else(invalid)?;
        if let Some(slots)=stack.container_items(ContainerKind::Container){
            for (slot,stack) in values.iter_mut().zip(&slots){
                if !stack.is_empty(){*slot=self.item_value(Item::from_stack(stack).ok_or_else(invalid)?)?;}
            }
        }
        let inventory=self.block_inventory_object(state,kind,false,Data::Values(values))?;
        self.put(state,"capturedInventory",inventory)
    }

    fn store_inventory(&mut self,state:Value,meta:Value,data:&mut Compound)->Result<()>{
        let inventory=self.field(state,"capturedInventory");
        let values=self.vm.heap.values(inventory)?;
        let items=values.iter().map(|&v|{
            if v==Value::Null||self.item_data(v)?.is_empty(){return Ok(ItemStack::new(0,0,Default::default()));}
            self.item_data(v)?.stack().ok_or_else(invalid)
        }).collect::<Result<Vec<_>>>()?;
        let mut stack=self.item_data(meta)?.stack().ok_or_else(invalid)?;
        stack.set_container_items(ContainerKind::Container,items).map_err(|_|invalid())?;
        let components=Item::from_stack(&stack).ok_or_else(invalid)?.components()?;
        set_tag(data,CONTENTS,components.get(CONTENTS).cloned());
        Ok(())
    }

    pub(super) fn item_block_state(&mut self,m:Member<'_>,this:Value,args:&[Value],data:&mut Compound)->Result<Value>{
        let item=self.item_data(this)?.clone();
        if item.kind=="minecraft:shield"{return self.shield_state(m,this,args,data);}
        let (class,kind)=if item.kind==spawner::BLOCK {(spawner::SPAWNER,"SPAWNER")} else {container_type(&item.kind)};
        if class==CONTAINER{return Err(Fault::missing(&m));}
        let mut tile=data.compound(TILE).cloned().unwrap_or_default();
        match m.name{
            "hasBlockState"=>Ok((!tile.is_empty()||data.contains_key(CONTENTS)).into()),
            "getBlockState"=>{
                let state=self.new_object(class)?;
                let block=self.block_data(self.resolve_block(&item.kind)?)?;
                self.put(state,"snapshot",block)?;
                let values=self.standalone_data(&tile.compound(PERSISTENT).cloned().unwrap_or_default())?;
                self.put(state,"persistentValues",values)?;
                if class==spawner::SPAWNER {self.read_spawner(state,&tile)?;}
                else {self.stored_inventory(state,kind,&item)?;}
                Ok(state)
            }
            _=>{
                let state=arg(args,0)?;
                if self.vm.heap.class(state)?!=class{return Err(invalid());}
                if class==spawner::SPAWNER {self.write_spawner(state,&mut tile)?;}
                else {self.store_inventory(state,this,data)?;}
                let values=self.persistent_values(self.field(state,"persistentValues"))?;
                set_tag(&mut tile,PERSISTENT,(!values.is_empty()).then_some(Tag::Compound(values)));
                if !tile.is_empty(){
                    let name=match kind {"SHULKER_BOX"=>"minecraft:shulker_box", "SPAWNER"=>"minecraft:mob_spawner",_=>&item.kind};
                    tile.insert("id".into(),Tag::String(name.into()));
                    set_tag(data,TILE,Some(Tag::Compound(tile)));
                }
                self.set_item_data(this,data)?;
                Ok(Value::Null)
            }
        }
    }
}
