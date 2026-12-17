use crate::EntityPacket;
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

const SLOT:&str="net/minecraft/world/entity/EquipmentSlot";
const PAIR:&str="com/mojang/datafixers/util/Pair";
const TYPE:&str="net/minecraft/world/entity/EquipmentSlot$Type";
const SLOTS:[(&str,&str,i32,i32);8]=[
    ("MAINHAND","HAND",0,0),("OFFHAND","HAND",1,5),("FEET","HUMANOID_ARMOR",0,1),("LEGS","HUMANOID_ARMOR",1,2),
    ("CHEST","HUMANOID_ARMOR",2,3),("HEAD","HUMANOID_ARMOR",3,4),("BODY","ANIMAL_ARMOR",0,6),("SADDLE","SADDLE",0,7),
];

pub(super) fn native(name:&str)->bool{ matches!(name,SLOT|PAIR) }

impl Execution<'_>{
    pub(super) fn equipment_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (SLOT,"byName")=>{
                let name=self.text(first()?)?.to_ascii_uppercase();
                self.enum_value(SLOT,&name)?
            }
            (SLOT,"getName"|"getSerializedName")=>self.string(self.text(this)?.to_ascii_lowercase())?,
            (SLOT,"getType"|"getIndex"|"getId"|"getFilterBit"|"isArmor"|"canIncreaseExperience")=>{
                let name=self.text(this)?;
                let &(_,kind,index,id)=SLOTS.iter().find(|slot|slot.0==name).ok_or_else(||Fault::invalid("unknown equipment slot"))?;
                match m.name{
                    "getType"=>self.enum_value(TYPE,kind)?,
                    "getIndex"=>Value::Int(index+args.first().map_or(Ok(0),|base|base.int())?),
                    "getId"=>Value::Int(id),
                    "getFilterBit"=>Value::Int(id+first()?.int()?),
                    "isArmor"=>kind.ends_with("_ARMOR").into(),
                    _=>(kind!="SADDLE").into(),
                }
            }
            (PAIR,"<init>"|"of")=>{
                let pair=if m.name=="of"{self.new_object(PAIR)?}else{this};
                self.put(pair,"first",first()?)?;
                self.put(pair,"second",arg(args,1)?)?;
                if m.name=="of"{pair}else{Value::Null}
            }
            (PAIR,"getFirst"|"getSecond")=>self.field(this,if m.name=="getFirst"{"first"}else{"second"}),
            _=>return Ok(None)
        };
        Ok(Some(value))
    }

    pub(super) fn equipment_packet(&mut self,id:i32,values:Value)->Result<EntityPacket>{
        let pairs=self.iterable_items(values)?;
        if !(1..=8).contains(&pairs.len()){return Err(Fault::invalid("invalid equipment list"));}
        let mut entries=Vec::with_capacity(pairs.len());
        for pair in pairs{
            let index=self.field(self.field(pair,"first"),"ordinal").int()?;
            if !(0..8).contains(&index){return Err(Fault::invalid("invalid equipment slot"));}
            let stack=self.item_data(self.field(pair,"second"))?.clone();
            entries.push((index as u8,stack));
        }
        Ok(EntityPacket::Equipment(id,entries))
    }

}
