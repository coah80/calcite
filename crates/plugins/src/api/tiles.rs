use calcite_nbt::{Compound,Tag};
use super::worlds::LEVEL;
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};
use crate::TileFormat;

const WORLD:&str="net/minecraft/world/level/Level";
const GETTER:&str="net/minecraft/world/level/BlockGetter";
const TILE:&str="net/minecraft/world/level/block/entity/BlockEntity";
const INPUT:&str="net/minecraft/world/level/storage/TagValueInput";
const OUTPUT:&str="net/minecraft/world/level/storage/TagValueOutput";

pub(super) fn applies(class:&str)->bool{matches!(class,LEVEL|WORLD|GETTER|TILE|INPUT|OUTPUT)}

impl Execution<'_>{
    fn tile_location(&self,tile:Value)->Result<(usize,[i32;3])>{
        let level=self.level_index(self.field(tile,"level"))?;
        let pos=self.coordinates(self.field(tile,"pos"))?.map(|v|v as i32);
        Ok((level,pos))
    }

    pub(super) fn tile_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let missing=||Fault::new("java/lang/IllegalStateException","block entity no longer available");
        let value=match (m.class,m.name){
            (LEVEL|WORLD|GETTER,"getBlockEntity")=>{
                let level=self.level_index(this)?;
                let pos=self.coordinates(first()?)?.map(|v|v as i32);
                if self.server_mut()?.block_entity(level,pos).is_none(){Null}
                else{
                    let tile=self.new_object(TILE)?;
                    self.put(tile,"level",this)?;
                    let position=self.native_block_pos(pos)?;
                    self.put(tile,"pos",position)?;
                    tile
                }
            }
            (OUTPUT,"createWithContext"|"createWithoutContext")=>{
                let output=self.new_object(OUTPUT)?;
                let root=self.native_tag(&Tag::Compound(Compound::new()))?;
                self.put(output,"root",root)?;
                output
            }
            (OUTPUT,"buildResult")=>self.field(this,"root"),
            (INPUT,"create") if m.descriptor.contains("Lnet/minecraft/nbt/CompoundTag;")=>{
                let input=self.new_object(INPUT)?;
                self.put(input,"root",arg(args,2)?)?;
                input
            }
            (TILE,"getBlockPos")=>self.field(this,"pos"),
            (TILE,"getLevel")=>self.field(this,"level"),
            (TILE,"saveWithFullMetadata"|"saveWithoutMetadata"|"saveCustomOnly"|"saveWithId")=>{
                let (level,pos)=self.tile_location(this)?;
                let format=match m.name{
                    "saveCustomOnly"=>TileFormat::Custom,
                    "saveWithoutMetadata"=>TileFormat::Components,
                    _=>TileFormat::Full
                };
                let mut data=self.server_mut()?.tile_data(level,pos,format).ok_or_else(missing)?;
                if m.name=="saveWithId"{for key in ["x","y","z"]{data.remove(key);}}
                let tag=self.native_tag(&Tag::Compound(data))?;
                if m.result()=="V"{self.put(first()?,"root",tag)?;Null}else{tag}
            }
            (TILE,"loadWithComponents"|"loadCustomOnly")=>{
                let (level,pos)=self.tile_location(this)?;
                let data=self.native_compound(self.field(first()?,"root"))?;
                if !self.server_mut()?.update_tile(level,pos,&data,m.name=="loadCustomOnly"){return Err(missing());}
                Null
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
