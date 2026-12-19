use calcite_items::{ItemStack,component_id,encode_component};
use calcite_nbt::{Compound,Tag};
use crate::api::{attributes::group_matches,location::illegal};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use super::{material_id,set_tag};

const ATTRIBUTE:&str="org/bukkit/attribute/Attribute";
pub(super) const ATTRIBUTES:&str="io/papermc/paper/datacomponent/item/ItemAttributeModifiers";
pub(super) const BUILDER:&str="io/papermc/paper/datacomponent/item/ItemAttributeModifiers$Builder";
pub(super) const KEY:&str="minecraft:attribute_modifiers";
const OPERATIONS:&[&str]=&["add_value","add_multiplied_base","add_multiplied_total"];

fn modifier(tag:&Tag)->Result<&Compound>{
    match tag{Tag::Compound(value)=>Ok(value),_=>Err(illegal("invalid item modifier"))}
}

fn applies(fields:&Compound,slot:&str)->bool{
    group_matches(&fields.string("slot").unwrap_or("any").to_ascii_uppercase(),slot)
}

impl Execution<'_>{
    fn item_modifier(&mut self,fields:&Compound)->Result<Value>{
        let operation=fields.string("operation").and_then(|s|OPERATIONS.iter().position(|&v|v==s)).ok_or_else(||illegal("invalid modifier operation"))?;
        let id=fields.string("id").ok_or_else(||illegal("missing modifier id"))?;
        let modifier=crate::AttributeModifier{
            id:id.into(),amount:fields.double("amount").ok_or_else(||illegal("missing modifier amount"))?,
            operation:operation as u8,permanent:true,
        };
        let value=self.modifier_value(&modifier,false)?;
        let group=self.slot_group(&fields.string("slot").unwrap_or("any").to_ascii_uppercase())?;
        self.put(value,"group",group)?;
        Ok(value)
    }

    fn modifier_tag(&mut self,attribute:Value,value:Value)->Result<Tag>{
        let modifier=self.read_modifier(value,true)?;
        let group=self.modifier_group(value)?;
        let mut fields=Compound::new();
        fields.insert("type".into(),Tag::String(self.text(self.field(attribute,"registryKey"))?.into()));
        fields.insert("id".into(),Tag::String(modifier.id));
        fields.insert("amount".into(),Tag::Double(modifier.amount));
        fields.insert("operation".into(),Tag::String(OPERATIONS[modifier.operation as usize].into()));
        fields.insert("slot".into(),Tag::String(self.text(group)?.to_ascii_lowercase()));
        Ok(Tag::Compound(fields))
    }

    pub(super) fn modifier_component(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        Ok(Some(match m.name{
            "itemAttributes"=>self.allocate(BUILDER,Data::Map(Vec::new()))?,
            "addModifier"=>{
                let attribute=arg(args,0)?;
                let value=arg(args,1)?;
                let key=self.modifier_key(value)?;
                for &(a,other) in self.pairs(this)?{
                    if a==attribute&&self.modifier_key(other)?==key{return Err(illegal("duplicate attribute modifier"));}
                }
                let Data::Map(entries)=&mut self.object_mut(this)?.data else{return Err(illegal("expected attributes"));};
                entries.push((attribute,value));
                this
            }
            "build"=>self.allocate(ATTRIBUTES,Data::Map(self.pairs(this)?.to_vec()))?,
            _=>return Ok(None)
        }))
    }

    pub(super) fn modifier_component_tag(&mut self,object:Value)->Result<Tag>{
        let entries=self.pairs(object)?.to_vec();
        Ok(Tag::List(entries.into_iter().map(|(a,v)|self.modifier_tag(a,v)).collect::<Result<_>>()?))
    }

    pub(super) fn modifier_component_value(&mut self,tag:&Tag)->Result<Value>{
        let Tag::List(entries)=tag else{return Err(illegal("invalid attribute list"));};
        let mut pairs=Vec::with_capacity(entries.len());
        for entry in entries{
            let fields=modifier(entry)?;
            let name=fields.string("type").ok_or_else(||illegal("missing modifier attribute"))?;
            pairs.push((self.registry_entry(ATTRIBUTE,name)?,self.item_modifier(fields)?));
        }
        self.allocate(ATTRIBUTES,Data::Map(pairs))
    }

    fn modifier_map(&mut self,entries:&[Tag],args:&[Value],defaults:bool)->Result<Value>{
        let attribute=args.first().copied().filter(|&v|self.vm.heap.class(v).ok()==Some(ATTRIBUTE));
        let slot=if attribute.is_none(){args.first().copied().map(|v|self.text(v).map(str::to_owned)).transpose()?}else{None};
        let map=self.allocate("com/google/common/collect/ImmutableListMultimap",Data::Map(Vec::new()))?;
        let mut found=Vec::new();
        for entry in entries{
            let fields=modifier(entry)?;
            if slot.as_deref().is_some_and(|s|!applies(fields,s)){continue;}
            let name=fields.string("type").ok_or_else(||illegal("missing modifier attribute"))?;
            let key=self.registry_entry(ATTRIBUTE,name)?;
            if let Some(attribute)=attribute{
                if key==attribute{found.push(self.item_modifier(fields)?);}
            }else{
                let value=self.item_modifier(fields)?;
                self.multi_add(map,key,value)?;
            }
        }
        if attribute.is_some(){
            return if found.is_empty(){Ok(Value::Null)}else{self.list(found)};
        }
        if !defaults&&self.pairs(map)?.is_empty(){return Ok(Value::Null);}
        self.freeze_multi(map)?;
        Ok(map)
    }

    pub(super) fn default_modifiers(&mut self,material:Value,args:&[Value])->Result<Value>{
        let kind=material_id(self.text(material)?);
        let id=(self.vm.environment.entry_id)("minecraft:item",&kind).ok_or_else(||illegal("material is not an item"))?;
        let stack=ItemStack::new(id,1,Default::default());
        let component=component_id(KEY).ok_or_else(||illegal("attribute modifiers unavailable"))?;
        let values=stack.component_by_id(component).map(|value|encode_component(component,value));
        self.modifier_map(match &values{Some(Tag::List(entries))=>entries,_=>&[]},args,true)
    }

    pub(super) fn meta_modifiers(&mut self,m:Member<'_>,this:Value,args:&[Value],data:&mut Compound)->Result<Value>{
        let mut entries=data.list(KEY).unwrap_or_default().to_vec();
        let first=||arg(args,0);
        let result=match m.name{
            "hasAttributeModifiers"=>return Ok((!entries.is_empty()).into()),
            "getAttributeModifiers"=>return self.modifier_map(&entries,args,false),
            "setAttributeModifiers"=>{
                entries.clear();
                if first()?!=Value::Null{
                    for (key,value) in self.multi_pairs(first()?)?{
                        if key!=Value::Null&&value!=Value::Null{entries.push(self.modifier_tag(key,value)?);}
                    }
                }
                Value::Null
            }
            "addAttributeModifier"=>{
                let tag=self.modifier_tag(first()?,arg(args,1)?)?;
                let next=modifier(&tag)?;
                for old in &entries{
                    let old=modifier(old)?;
                    if old.string("type")==next.string("type")&&old.string("id")==next.string("id"){
                        return Err(illegal("duplicate attribute modifier"));
                    }
                }
                entries.push(tag);
                true.into()
            }
            "removeAttributeModifier"=>{
                let target=first()?;
                let attribute=self.vm.heap.class(target)?==ATTRIBUTE;
                let filter=self.text(if attribute{self.field(target,"registryKey")}else{target})?;
                let id=args.get(1).map(|&value|self.modifier_key(value)).transpose()?;
                let before=entries.len();
                entries.retain(|tag|modifier(tag).is_ok_and(|fields|{
                    if attribute{fields.string("type")!=Some(filter)||id.as_deref().is_some_and(|id|fields.string("id")!=Some(id))}
                    else{!applies(fields,filter)}
                }));
                if before==entries.len(){return Ok(false.into());}
                true.into()
            }
            _=>return Err(Fault::missing(&m)),
        };
        set_tag(data,KEY,(!entries.is_empty()).then_some(Tag::List(entries)));
        self.set_item_data(this,data)?;
        Ok(result)
    }
}
