use calcite_nbt::{Compound,Tag};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const KEY:&str="minecraft:equippable";
pub(super) const COMPONENT:&str="org/bukkit/inventory/meta/components/EquippableComponent";
const SLOT:&str="org/bukkit/inventory/EquipmentSlot";
const ENTITY_TYPE:&str="org/bukkit/entity/EntityType";
const EQUIP_SOUND:&str="minecraft:item.armor.equip_generic";
const SHEAR_SOUND:&str="minecraft:item.shears.snip";
const FLAGS:[(&str,&str,&str,&str,bool);5]=[
    ("dispensable","dispensable","isDispensable","setDispensable",true),
    ("swappable","swappable","isSwappable","setSwappable",true),
    ("damage_on_hurt","damageOnHurt","isDamageOnHurt","setDamageOnHurt",true),
    ("equip_on_interact","equipOnInteract","isEquipOnInteract","setEquipOnInteract",false),
    ("can_be_sheared","canBeSheared","canBeSheared","setCanBeSheared",false),
];

fn slot_name(slot:&str)->Option<&'static str>{
    Some(match slot{
        "mainhand"=>"HAND","offhand"=>"OFF_HAND","head"=>"HEAD","chest"=>"CHEST",
        "legs"=>"LEGS","feet"=>"FEET","body"=>"BODY","saddle"=>"SADDLE",
        _=>return None,
    })
}

fn slot_id(slot:&str)->Option<&'static str>{
    Some(match slot{
        "HAND"=>"mainhand","OFF_HAND"=>"offhand","HEAD"=>"head","CHEST"=>"chest",
        "LEGS"=>"legs","FEET"=>"feet","BODY"=>"body","SADDLE"=>"saddle",
        _=>return None,
    })
}

fn sound_id(tag:Option<&Tag>)->Option<&str>{
    match tag?{
        Tag::String(id)=>Some(id),
        Tag::Compound(sound)=>sound.string("sound_id"),
        _=>None,
    }
}

fn invalid(message:&str)->Fault{Fault::new("java/lang/IllegalArgumentException",message)}

impl Execution<'_>{
    pub(super) fn equippable_value(&mut self,data:Option<&Compound>)->Result<Value>{
        let fields=data.cloned().unwrap_or_else(||{
            let mut fields=Compound::new();
            fields.insert("slot".into(),Tag::String("head".into()));
            fields
        });
        let slot=slot_name(fields.string("slot").unwrap_or("head")).ok_or_else(||invalid("invalid equipment slot"))?;
        let value=self.allocate(COMPONENT,Data::Empty)?;
        let slot=self.enum_value(SLOT,slot)?;
        self.put(value,"slot",slot)?;
        for (key,field,default) in [("equip_sound","equipSound",Some(EQUIP_SOUND)),("shearing_sound","shearingSound",Some(SHEAR_SOUND))]{
            let sound=match sound_id(fields.get(key)).or(default){
                Some(id)=>self.registry_entry(super::super::registry::SOUND,id)?,
                None=>Value::Null,
            };
            self.put(value,field,sound)?;
        }
        for (key,field) in [("asset_id","assetId"),("camera_overlay","cameraOverlay")]{
            let id=match fields.string(key){Some(id)=>self.key(id)?,None=>Value::Null};
            self.put(value,field,id)?;
        }
        let allowed=match fields.get("allowed_entities"){
            Some(Tag::String(id)) if !id.starts_with('#')=>{
                let entity=self.registry_entry(ENTITY_TYPE,id)?;
                self.list(vec![entity])?
            }
            Some(Tag::List(ids))=>{
                let entities=ids.iter().filter_map(|tag|match tag{Tag::String(id)=>Some(id.clone()),_=>None}).collect::<Vec<_>>();
                let entities=entities.iter().map(|id|self.registry_entry(ENTITY_TYPE,id)).collect::<Result<Vec<_>>>()?;
                self.list(entities)?
            }
            _=>Value::Null,
        };
        self.put(value,"allowedEntities",allowed)?;
        for (key,field,_,_,default) in FLAGS{
            self.put(value,field,fields.boolean(key).unwrap_or(default).into())?;
        }
        Ok(value)
    }

    pub(super) fn equippable_tag(&mut self,value:Value)->Result<Tag>{
        let mut fields=Compound::new();
        let slot=slot_id(self.text(self.field(value,"slot"))?).ok_or_else(||invalid("invalid equipment slot"))?;
        fields.insert("slot".into(),Tag::String(slot.into()));
        for (key,field,default) in [("equip_sound","equipSound",EQUIP_SOUND),("shearing_sound","shearingSound",SHEAR_SOUND)]{
            let sound=self.field(value,field);
            if sound==Value::Null{continue;}
            let id=self.text(self.field(sound,"registryKey"))?.to_owned();
            if id!=default{fields.insert(key.into(),Tag::String(id));}
        }
        for (key,field) in [("asset_id","assetId"),("camera_overlay","cameraOverlay")]{
            let id=self.field(value,field);
            if id!=Value::Null{fields.insert(key.into(),Tag::String(self.text(id)?.to_owned()));}
        }
        let allowed=self.field(value,"allowedEntities");
        if allowed!=Value::Null{
            let ids=self.iterable_items(allowed)?.into_iter()
                .map(|entity|Ok(Tag::String(self.text(self.field(entity,"registryKey"))?.to_owned())))
                .collect::<Result<Vec<_>>>()?;
            fields.insert("allowed_entities".into(),Tag::List(ids));
        }
        for (key,field,_,_,default) in FLAGS{
            let flag=self.field(value,field).truth();
            if flag!=default{fields.insert(key.into(),Tag::Byte(i8::from(flag)));}
        }
        Ok(Tag::Compound(fields))
    }

    pub(super) fn equippable_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let field=match m.name{
            "getSlot"|"setSlot"=>"slot",
            "getEquipSound"|"setEquipSound"=>"equipSound",
            "getShearingSound"|"setShearingSound"=>"shearingSound",
            "getModel"|"setModel"|"getAssetId"|"setAssetId"=>"assetId",
            "getCameraOverlay"|"setCameraOverlay"=>"cameraOverlay",
            "getAllowedEntities"|"setAllowedEntities"=>"allowedEntities",
            name=>match FLAGS.iter().find(|(_,_,getter,setter,_)|name==*getter||name==*setter){
                Some((_,field,..))=>field,
                None=>return Ok(None),
            },
        };
        if !m.name.starts_with("set"){return Ok(Some(self.field(this,field)));}
        let mut input=arg(args,0)?;
        if field=="allowedEntities"&&input!=Value::Null&&self.vm.heap.class(input)?==ENTITY_TYPE{input=self.list(vec![input])?;}
        if field=="slot"&&input==Value::Null{return Err(invalid("slot cannot be null"));}
        self.put(this,field,input)?;
        Ok(Some(Value::Null))
    }
}
