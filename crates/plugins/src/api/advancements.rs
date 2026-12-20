use std::collections::{BTreeSet,HashMap};
use serde_json::Value as Json;
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

const ADVANCEMENT:&str="org/bukkit/craftbukkit/advancement/CraftAdvancement";
const PROGRESS:&str="org/bukkit/craftbukkit/advancement/CraftAdvancementProgress";
const API:&str="org/bukkit/advancement/Advancement";
const PROGRESS_API:&str="org/bukkit/advancement/AdvancementProgress";
const PREFIX:&str="advancement/";

#[derive(Default)]
pub(super) struct Advancements{
    loaded:Vec<(String,Json)>,
    awarded:HashMap<(u128,String),BTreeSet<String>>,
}

pub(super) fn native(class:&str)->bool{matches!(class,ADVANCEMENT|PROGRESS)}

pub(super) fn assignable(name:&str,target:&str)->bool{
    match target{
        API|"org/bukkit/Keyed"|"net/kyori/adventure/key/Keyed"=>name==ADVANCEMENT,
        PROGRESS_API=>name==PROGRESS,
        _=>false,
    }
}

pub(super) fn handles(class:&str,name:&str)->bool{
    matches!(class,ADVANCEMENT|PROGRESS|API|PROGRESS_API)||matches!(name,"getAdvancement"|"advancementIterator"|"loadAdvancement"|"removeAdvancement"|"getAdvancementProgress")
}

fn vanilla_ids()->impl Iterator<Item=String>{
    calcite_data::vanilla_pack_files().iter().filter_map(|file|{
        let path=file.path.strip_prefix(PREFIX)?.strip_suffix(".json")?;
        Some(format!("{}:{path}",file.namespace))
    })
}

fn vanilla_definition(id:&str)->Option<Json>{
    let (namespace,path)=id.split_once(':')?;
    let file=calcite_data::vanilla_pack_files().iter().find(|file|file.namespace==namespace&&file.path.strip_prefix(PREFIX).and_then(|p|p.strip_suffix(".json"))==Some(path))?;
    serde_json::from_str(&file.text().ok()?).ok()
}

fn requirements(definition:&Json)->Vec<Vec<String>>{
    let names=|value:&Json|value.as_array().map(|list|list.iter().filter_map(|n|n.as_str().map(str::to_owned)).collect::<Vec<_>>()).unwrap_or_default();
    match definition.get("requirements").and_then(Json::as_array){
        Some(groups)=>groups.iter().map(names).collect(),
        None=>criteria(definition).into_iter().map(|name|vec![name]).collect(),
    }
}

fn criteria(definition:&Json)->Vec<String>{
    definition.get("criteria").and_then(Json::as_object).map(|map|map.keys().cloned().collect()).unwrap_or_default()
}

impl Execution<'_>{
    fn advancement_definition(&self,id:&str)->Option<Json>{
        let loaded=&self.vm.bindings.advancements.loaded;
        loaded.iter().find(|(known,_)|known==id).map(|(_,json)|json.clone()).or_else(||vanilla_definition(id))
    }

    pub(super) fn advancement_value(&mut self,id:&str)->Result<Value>{
        if self.advancement_definition(id).is_none(){return Ok(Value::Null);}
        self.named(ADVANCEMENT,id)
    }

    fn advancement_ids(&self)->Vec<String>{
        let mut ids:Vec<String>=vanilla_ids().collect();
        ids.extend(self.vm.bindings.advancements.loaded.iter().map(|(id,_)|id.clone()));
        ids
    }

    fn key_text(&mut self,key:Value)->Result<String>{
        if key==Value::Null{return Err(Fault::new("java/lang/IllegalArgumentException","key cannot be null"));}
        let text=self.virtual_call(key,"asString","()Ljava/lang/String;",&[])?;
        Ok(self.text(text)?.to_owned())
    }

    fn definition_of(&self,advancement:Value)->Result<(String,Json)>{
        let id=self.text(advancement)?.to_owned();
        let definition=self.advancement_definition(&id).ok_or_else(||Fault::new("java/lang/IllegalStateException",format!("advancement {id} was removed")))?;
        Ok((id,definition))
    }

    fn string_set(&mut self,names:impl IntoIterator<Item=String>)->Result<Value>{
        let values=names.into_iter().map(|name|self.string(name)).collect::<Result<Vec<_>>>()?;
        self.set(values)
    }

    pub(super) fn advancement_api(&mut self,m:Member<'_>,this:Value,args:&[Value],server:bool)->Result<Option<Value>>{
        let first=||arg(args,0);
        let class=self.vm.heap.class(this).unwrap_or(m.class).to_owned();
        Ok(Some(match (class.as_str(),m.name){
            (ADVANCEMENT,"getKey"|"key")=>{let id=self.text(this)?.to_owned();self.key(&id)?}
            (ADVANCEMENT,"getCriteria")=>{let (_,definition)=self.definition_of(this)?;self.string_set(criteria(&definition))?}
            (ADVANCEMENT,"getParent")=>{
                let (_,definition)=self.definition_of(this)?;
                match definition.get("parent").and_then(Json::as_str){
                    Some(parent)=>{let parent=if parent.contains(':'){parent.to_owned()}else{format!("minecraft:{parent}")};self.advancement_value(&parent)?}
                    None=>Value::Null,
                }
            }
            (ADVANCEMENT,"getRoot")=>{
                let mut current=self.text(this)?.to_owned();
                while let Some(parent)=self.advancement_definition(&current).and_then(|d|d.get("parent").and_then(Json::as_str).map(str::to_owned)){
                    let parent=if parent.contains(':'){parent}else{format!("minecraft:{parent}")};
                    if self.advancement_definition(&parent).is_none(){break;}
                    current=parent;
                }
                self.named(ADVANCEMENT,&current)?
            }
            (ADVANCEMENT,"getChildren")=>{
                let id=self.text(this)?.to_owned();
                let mut children=Vec::new();
                for child in self.advancement_ids(){
                    let parent=self.advancement_definition(&child).and_then(|d|d.get("parent").and_then(Json::as_str).map(str::to_owned));
                    if parent.is_some_and(|p|p==id||format!("minecraft:{p}")==id){children.push(self.named(ADVANCEMENT,&child)?);}
                }
                self.list(children)?
            }
            (ADVANCEMENT,"getDisplay"|"displayName")=>Value::Null,
            (ADVANCEMENT,"getRequirements")=>{
                let (_,definition)=self.definition_of(this)?;
                let mut groups=Vec::new();
                for group in requirements(&definition){groups.push(self.string_set(group)?);}
                self.list(groups)?
            }
            (PROGRESS,"getAdvancement")=>self.field(this,"advancement"),
            (PROGRESS,"isDone"|"awardCriteria"|"revokeCriteria"|"getRemainingCriteria"|"getAwardedCriteria"|"getDateAwarded")=>{
                let advancement=self.field(this,"advancement");
                let (id,definition)=self.definition_of(advancement)?;
                let player=self.id(self.field(this,"player"))?;
                let known=criteria(&definition);
                let awarded=self.vm.bindings.advancements.awarded.get(&(player,id.clone())).cloned().unwrap_or_default();
                match m.name{
                    "awardCriteria"|"revokeCriteria"=>{
                        let name=self.text(first()?)?.to_owned();
                        if !known.contains(&name){return Ok(Some(false.into()));}
                        let entry=self.vm.bindings.advancements.awarded.entry((player,id)).or_default();
                        (if m.name=="awardCriteria"{entry.insert(name)}else{entry.remove(&name)}).into()
                    }
                    "isDone"=>requirements(&definition).iter().all(|group|group.iter().any(|name|awarded.contains(name))).into(),
                    "getAwardedCriteria"=>self.string_set(awarded)?,
                    "getRemainingCriteria"=>self.string_set(known.into_iter().filter(|name|!awarded.contains(name)))?,
                    _=>Value::Null,
                }
            }
            (_,"getAdvancementProgress") if self.is_entity_class(&class)=>{
                let advancement=first()?;
                if advancement==Value::Null{return Err(Fault::new("java/lang/IllegalArgumentException","advancement"));}
                let progress=self.new_object(PROGRESS)?;
                self.put(progress,"advancement",advancement)?;
                self.put(progress,"player",this)?;
                progress
            }
            (_,"getAdvancement") if server=>{let id=self.key_text(first()?)?;self.advancement_value(&id)?}
            (_,"advancementIterator") if server=>{
                let values=self.advancement_ids().iter().map(|id|self.named(ADVANCEMENT,id)).collect::<Result<Vec<_>>>()?;
                self.iterator_of(values)?
            }
            ("org/bukkit/UnsafeValues","loadAdvancement")=>{
                let id=self.key_text(first()?)?;
                if self.advancement_definition(&id).is_some(){return Err(Fault::new("java/lang/IllegalArgumentException",format!("Advancement {id} already exists")));}
                let definition:Json=serde_json::from_str(self.text(arg(args,1)?)?).map_err(|error|Fault::new("com/google/gson/JsonSyntaxException",error.to_string()))?;
                if !definition.get("criteria").is_some_and(Json::is_object){return Err(Fault::new("com/google/gson/JsonParseException","No key criteria in MapLike"));}
                self.vm.bindings.advancements.loaded.push((id.clone(),definition));
                self.named(ADVANCEMENT,&id)?
            }
            ("org/bukkit/UnsafeValues","removeAdvancement")=>{
                let id=self.key_text(first()?)?;
                let loaded=&mut self.vm.bindings.advancements.loaded;
                let before=loaded.len();
                loaded.retain(|(known,_)|*known!=id);
                let removed=loaded.len()!=before;
                if removed{self.vm.bindings.advancements.awarded.retain(|(_,known),_|*known!=id);}
                removed.into()
            }
            _=>return Ok(None),
        }))
    }
}
