use crate::java::arg;
use crate::vm::{Data,Execution,Member,Result,Value};
use super::inventory::material_id;
mod materials;
pub(super) use materials::MATERIAL_TAGS;

pub(super) const TAG:&str="org/bukkit/Tag";
pub(super) const SET_TAG:&str="com/destroystokyo/paper/MaterialSetTag";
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

fn tag_reference(name:&str)->(&'static str,String){
    let (registry,key)=[("ITEMS_",ITEMS),("ENTITY_TYPES_",ENTITIES),("FLUIDS_",FLUIDS)]
        .into_iter().find_map(|(prefix,kind)|name.strip_prefix(prefix).map(|s|(kind,s))).unwrap_or((BLOCKS,name));
    (registry,tag_named(registry,key).unwrap_or_else(||material_id(key)))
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
        let (registry,id)=tag_reference(name);
        self.tag_value(registry,&id)
    }

    fn tagged_material(&mut self,value:Value)->Result<String>{
        let class=self.vm.heap.class(value)?.to_owned();
        let value=if self.is_instance(value,super::inventory::STACK)?{self.virtual_call(value,"getType","()Lorg/bukkit/Material;",&[])?}
            else if self.is_instance(value,"org/bukkit/block/data/BlockData")?{self.virtual_call(value,"getMaterial","()Lorg/bukkit/Material;",&[])?}
            else if class!=super::inventory::MATERIAL&&(self.is_instance(value,"org/bukkit/block/Block")?||self.is_instance(value,"org/bukkit/block/BlockState")?){
                self.virtual_call(value,"getType","()Lorg/bukkit/Material;",&[])?
            }else{value};
        Ok(material_id(self.text(value)?))
    }

    fn add_materials(&mut self,tag:Value,values:Vec<Value>,keep:bool)->Result<()>{
        let mut ids=Vec::with_capacity(values.len());
        for value in values{
            if self.is_instance(value,TAG)?{
                let nested=self.virtual_call(value,"getValues","()Ljava/util/Set;",&[])?;
                for item in self.iterable_items(nested)?{ids.push(self.tagged_material(item)?);}
            }else{ids.push(self.tagged_material(value)?);}
        }
        let mut current=self.vm.heap.values(tag).map(|v|v.to_vec()).unwrap_or_default();
        if keep{
            for id in ids{
                if !current.iter().any(|&v|self.text(v).ok().map(material_id).as_deref()==Some(id.as_str())){current.push(self.material(&id)?);}
            }
        }else{
            current.retain(|&v|self.text(v).map(material_id).is_ok_and(|key|!ids.contains(&key)));
        }
        self.object_mut(tag)?.data=Data::Values(current);
        Ok(())
    }

    pub(super) fn set_tag_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let result=match m.name{
            "<init>"=>{
                self.put(this,"key",first()?)?;
                self.object_mut(this)?.data=Data::Values(Vec::new());
                if let Some(&source)=args.get(1){
                    let values=if self.is_instance(source,"java/util/function/Predicate")?{
                        let all=self.invoke(Member::new(super::inventory::MATERIAL,"values","()[Lorg/bukkit/Material;"),None,&[],true)?;
                        let mut matched=Vec::new();
                        for material in self.vm.heap.values(all)?.to_vec(){
                            if self.virtual_call(source,"test","(Ljava/lang/Object;)Z",&[material])?.truth(){matched.push(material);}
                        }
                        matched
                    }else{self.iterable_items(source)?};
                    self.add_materials(this,values,true)?;
                }
                Value::Null
            }
            "add"|"not"=>{
                let values=if let [single]=args&&!self.is_instance(*single,"org/bukkit/Keyed")?{self.iterable_items(*single)?}else{args.to_vec()};
                self.add_materials(this,values,m.name=="add")?;
                this
            }
            "startsWith"|"endsWith"|"contains"=>{
                let pattern=self.text(first()?)?.to_ascii_lowercase();
                let all=self.invoke(Member::new(super::inventory::MATERIAL,"values","()[Lorg/bukkit/Material;"),None,&[],true)?;
                let mut matched=Vec::new();
                for material in self.vm.heap.values(all)?.to_vec(){
                    let id=material_id(self.text(material)?);
                    let name=id.strip_prefix("minecraft:").unwrap_or(&id);
                    let hit=match m.name{"startsWith"=>name.starts_with(&pattern),"endsWith"=>name.ends_with(&pattern),_=>name.contains(&pattern)};
                    if hit{matched.push(material);}
                }
                self.add_materials(this,matched,true)?;
                this
            }
            "lock"|"ensureSize"=>this,
            "getKey"|"key"=>self.field(this,"key"),
            "getValues"=>{let values=self.vm.heap.values(this)?.to_vec();self.set(values)?}
            "isTagged"=>{
                let id=self.tagged_material(first()?)?;
                self.vm.heap.values(this)?.to_vec().into_iter().any(|v|self.text(v).ok().map(material_id).as_deref()==Some(id.as_str())).into()
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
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
