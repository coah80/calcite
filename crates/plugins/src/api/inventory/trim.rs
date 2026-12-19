use calcite_nbt::{Compound,Tag};
use crate::api::location::illegal;
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

pub(super) const KEY:&str="minecraft:trim";
pub(super) const ARMOR:&str="org/bukkit/inventory/meta/trim/ArmorTrim";
pub(super) const VALUE:&str="io/papermc/paper/datacomponent/item/ItemArmorTrim";
pub(super) const BUILDER:&str="io/papermc/paper/datacomponent/item/ItemArmorTrim$Builder";
const MATERIAL:&str="org/bukkit/inventory/meta/trim/TrimMaterial";
const PATTERN:&str="org/bukkit/inventory/meta/trim/TrimPattern";

impl Execution<'_>{
    fn fill_trim(&mut self,trim:Value,material:Value,pattern:Value)->Result<Value>{
        if material==Value::Null||pattern==Value::Null{return Err(Fault::null());}
        self.put(trim,"material",material)?;
        self.put(trim,"pattern",pattern)?;
        Ok(trim)
    }

    pub(super) fn armor_trim_value(&mut self,tag:&Tag)->Result<Value>{
        let Tag::Compound(fields)=tag else{return Err(illegal("invalid armor trim"))};
        let (Some(material),Some(pattern))=(fields.string("material"),fields.string("pattern")) else{
            return Err(illegal("inline armor trim entries are unsupported"));
        };
        let (material,pattern)=(material.to_owned(),pattern.to_owned());
        let material=self.registry_entry(MATERIAL,&material)?;
        let pattern=self.registry_entry(PATTERN,&pattern)?;
        let trim=self.new_object(ARMOR)?;
        self.fill_trim(trim,material,pattern)
    }

    pub(super) fn armor_trim_tag(&mut self,trim:Value)->Result<Tag>{
        let mut fields=Compound::new();
        for field in ["material","pattern"]{
            let entry=self.field(trim,field);
            let key=self.text(self.field(entry,"registryKey"))?.to_owned();
            fields.insert(field.into(),Tag::String(key.into()));
        }
        Ok(Tag::Compound(fields))
    }

    pub(super) fn trim_component_value(&mut self,tag:&Tag)->Result<Value>{
        let trim=self.armor_trim_value(tag)?;
        let value=self.new_object(VALUE)?;
        self.put(value,"armorTrim",trim)?;
        Ok(value)
    }

    pub(super) fn trim_component_tag(&mut self,value:Value)->Result<Tag>{
        self.armor_trim_tag(self.field(value,"armorTrim"))
    }

    pub(super) fn trim_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        Ok(Some(match (m.class,m.name){
            (ARMOR,"<init>")=>{
                self.fill_trim(this,first()?,arg(args,1)?)?;
                Value::Null
            }
            (ARMOR,"getMaterial")=>self.field(this,"material"),
            (ARMOR,"getPattern")=>self.field(this,"pattern"),
            (ARMOR,"equals")=>{
                let other=first()?;
                (other!=Value::Null&&self.vm.heap.class(other)?==ARMOR
                    &&self.field(other,"material")==self.field(this,"material")
                    &&self.field(other,"pattern")==self.field(this,"pattern")).into()
            }
            (ARMOR,"hashCode")=>{
                let material=self.virtual_call(self.field(this,"material"),"hashCode","()I",&[])?.int()?;
                let pattern=self.virtual_call(self.field(this,"pattern"),"hashCode","()I",&[])?.int()?;
                Value::Int(material.wrapping_mul(31).wrapping_add(pattern))
            }
            (VALUE,"itemArmorTrim")=>{
                let trim=first()?;
                if trim==Value::Null{return Err(Fault::null());}
                let builder=self.new_object(BUILDER)?;
                self.put(builder,"armorTrim",trim)?;
                builder
            }
            (VALUE|BUILDER,"armorTrim") if args.is_empty()=>self.field(this,"armorTrim"),
            (BUILDER,"armorTrim")=>{
                if first()?==Value::Null{return Err(Fault::null());}
                self.put(this,"armorTrim",first()?)?;
                this
            }
            (BUILDER,"build")=>self.copy_object(this,VALUE)?,
            _=>return Ok(None),
        }))
    }
}
