use ristretto_classfile::attributes::{Attribute,Instruction};
use crate::vm::{Class,Data,Execution,Fault,Result,Value};

pub(in crate::api) const INFOS:&str="net/minecraft/commands/synchronization/ArgumentTypeInfos";
pub(in crate::api) const ARGUMENT:&str="net/minecraft/commands/arguments/SerializableArgumentType";
const SOURCE:&str="net/minecraft/commands/arguments/SerializableArgumentTypes";
const KEY:&str="minecraft:command_argument_type";

impl Execution<'_>{
    pub(in crate::api) fn argument_types(&mut self)->Result<Value>{
        let class=self.vm.heap.class_object(self.owner,INFOS)?;
        let saved=self.field(class,"BY_CLASS");
        if saved!=Value::Null{return Ok(saved);}
        let loc=calcite_data::vanilla_class(SOURCE).ok_or_else(||Fault::new("java/lang/ClassNotFoundException",SOURCE))?;
        let bytes=calcite_data::read_game_entry(loc)?;
        let metadata=Class::parse(usize::MAX,0,SOURCE,&bytes)?;
        let mut entries=Vec::new();
        for method in &metadata.file.methods{
            if metadata.utf8(method.name_index)?!="bootstrap"{continue;}
            for attribute in &method.attributes{
                let Attribute::Code{code,..}=attribute else{continue};
                for pair in code.windows(2){
                    let index=match pair[0]{Instruction::Ldc(i)=>u16::from(i),Instruction::Ldc_w(i)=>i,_=>continue};
                    let Instruction::Getstatic(field)=pair[1]else{continue};
                    let field=metadata.member(field)?;
                    if field.name!="TYPE"{continue;}
                    let name=metadata.file.constant_pool.try_get_string(index)?.to_rust_string();
                    let Some(id)=calcite_data::identifier::parse(&name)else{continue;};
                    if (self.vm.environment.entry_id)(KEY,&id).is_some(){
                        entries.push((self.vm.heap.class_object(self.owner,field.class)?,self.named(ARGUMENT,&id)?));
                    }
                }
            }
        }
        let map=self.allocate("java/util/LinkedHashMap",Data::Map(entries))?;
        self.put(map,"immutable",true.into())?;
        self.put(class,"BY_CLASS",map)?;
        Ok(map)
    }
}
