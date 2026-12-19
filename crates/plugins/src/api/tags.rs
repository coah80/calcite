use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};
use super::inventory::material_id;

pub(super) const TAG:&str="org/bukkit/Tag";
const BLOCKS:&str="minecraft:block";
const ITEMS:&str="minecraft:item";
const ENTITIES:&str="minecraft:entity_type";
const FLUIDS:&str="minecraft:fluid";

fn registry(id:&str)->Option<&'static str>{
    Some(match id{
        "blocks"=>BLOCKS,
        "items"=>ITEMS,
        "entity_types"=>ENTITIES,
        "fluids"=>FLUIDS,
        _=>return None,
    })
}

pub(super) fn tag_named(registry:&str,constant:&str)->Option<String>{
    let constant_of=|name:&str|name.strip_prefix("minecraft:").unwrap_or(name).to_ascii_uppercase().replace(['/','.'],"_");
    calcite_data::tags().names(registry).find(|name|constant_of(name)==constant).map(str::to_owned)
}

impl Execution<'_>{
    fn tag_value(&mut self,registry:&str,name:&str)->Result<Value>{
        let tag=self.named(TAG,&format!("{registry}/{name}"))?;
        if self.field(tag,"registry")==Value::Null{
            let registry=self.string(registry)?;
            let key=self.key(name)?;
            self.put(tag,"registry",registry)?;
            self.put(tag,"key",key)?;
        }
        Ok(tag)
    }

    pub(super) fn tag_constant(&mut self,name:&str)->Result<Value>{
        if let Some(field)=name.strip_prefix("REGISTRY_"){
            return self.string(field.to_ascii_lowercase());
        }
        let (registry,key)=[("ITEMS_",ITEMS),("ENTITY_TYPES_",ENTITIES),("FLUIDS_",FLUIDS)]
            .into_iter().find_map(|(prefix,kind)|name.strip_prefix(prefix).map(|s|(kind,s))).unwrap_or((BLOCKS,name));
        let id=tag_named(registry,key).unwrap_or_else(||material_id(key));
        self.tag_value(registry,&id)
    }

    pub(super) fn tag_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let result=match m.name{
            "getTag"|"getTags"=>{
                let Some(kind)=registry(self.text(arg(args,0)?)?)else{return Ok(Some(Null));};
                if m.name=="getTags"{
                    let mut tags=Vec::new();
                    for name in self.server()?.tag_names(kind){tags.push(self.tag_value(kind,&name)?);}
                    self.list(tags)?
                }else{
                    let name=self.text(arg(args,1)?)?.to_owned();
                    if self.server()?.tag_entries(kind,&name).is_some(){self.tag_value(kind,&name)?}else{Null}
                }
            }
            "getKey"|"key"=>self.field(this,"key"),
            "isTagged"|"getValues"=>{
                let registry=self.text(self.field(this,"registry"))?.to_owned();
                let name=self.text(self.field(this,"key"))?;
                let entries=self.server()?.tag_entries(&registry,name).unwrap_or_default();
                if m.name=="isTagged"{
                    let key=material_id(self.text(arg(args,0)?)?);
                    (self.vm.environment.entry_id)(&registry,&key).is_some_and(|id|entries.contains(&id)).into()
                }else{
                    let all=(self.vm.environment.registry)(&registry);
                    let mut values=Vec::new();
                    for id in entries{
                        if let Some(&key)=all.get(id as usize){
                            values.push(match registry.as_str(){
                                ENTITIES=>self.registry_entry("org/bukkit/entity/EntityType",key)?,
                                FLUIDS=>self.registry_entry("org/bukkit/Fluid",key)?,
                                _=>self.material(key)?,
                            });
                        }
                    }
                    self.set(values)?
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
