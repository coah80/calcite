use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use ristretto_classfile::attributes::{Attribute, Instruction};

use super::{packets, providers};
use crate::vm::{Class, Execution, Member, Result, Value};

const FEATURES:&str="net/minecraft/data/worldgen/features/FeatureUtils";
const PLACEMENTS:&str="net/minecraft/data/worldgen/placement/PlacementUtils";

#[derive(Clone)]
enum Operand{Int(i32),Long(i64),Float(f32),Double(f64),Text(String)}

#[derive(Clone)]
struct Initializer{owner:String,name:String,operands:Vec<Operand>}

#[derive(Default)]
struct Statics{initializers:HashMap<String,Initializer>,constants:HashMap<String,Operand>}

fn operand(class:&Class,index:u16)->Option<Operand>{
    let pool=&class.file.constant_pool;
    pool.try_get_integer(index).ok().map(|&n|Operand::Int(n))
        .or_else(||pool.try_get_string(index).ok().map(|text|Operand::Text(text.to_rust_string())))
}

fn constant(class:&Class,index:u16)->Option<Operand>{
    let pool=&class.file.constant_pool;
    pool.try_get_long(index).ok().map(|&n|Operand::Long(n))
        .or_else(||pool.try_get_float(index).ok().map(|&n|Operand::Float(n)))
        .or_else(||pool.try_get_double(index).ok().map(|&n|Operand::Double(n)))
        .or_else(||operand(class,index))
}

fn scan(class:&Class)->Statics{
    let mut found=Statics::default();
    for field in &class.file.fields{
        for attribute in &field.attributes{
            if let Attribute::ConstantValue{constant_value_index,..}=attribute
                &&let (Ok(name),Some(value))=(class.utf8(field.name_index),constant(class,*constant_value_index)){
                found.constants.insert(name.to_owned(),value);
            }
        }
    }
    let codes=class.file.methods.iter().filter(|method|class.utf8(method.name_index).is_ok_and(|name|name=="<clinit>"))
        .flat_map(|method|&method.attributes).filter_map(|attribute|match attribute{Attribute::Code{code,..}=>Some(code),_=>None});
    for code in codes{
        let mut operands=Vec::new();
        let mut call=None;
        for instruction in code{
            match *instruction{
                Instruction::Iconst_m1=>operands.push(Operand::Int(-1)),
                Instruction::Iconst_0=>operands.push(Operand::Int(0)),
                Instruction::Iconst_1=>operands.push(Operand::Int(1)),
                Instruction::Iconst_2=>operands.push(Operand::Int(2)),
                Instruction::Iconst_3=>operands.push(Operand::Int(3)),
                Instruction::Iconst_4=>operands.push(Operand::Int(4)),
                Instruction::Iconst_5=>operands.push(Operand::Int(5)),
                Instruction::Bipush(n)=>operands.push(Operand::Int(n.into())),
                Instruction::Sipush(n)=>operands.push(Operand::Int(n.into())),
                Instruction::Ldc(index)=>operands.extend(operand(class,index.into())),
                Instruction::Ldc_w(index)=>operands.extend(operand(class,index)),
                Instruction::Invokestatic(index)|Instruction::Invokespecial(index)=>{
                    call=class.member(index).ok().map(|member|(member.class.to_owned(),member.name.to_owned()));
                }
                Instruction::Putstatic(index)=>{
                    if let (Ok(field),Some((owner,name)))=(class.member(index),call.take()){
                        found.initializers.insert(field.name.to_owned(),Initializer{owner,name,operands:std::mem::take(&mut operands)});
                    }
                    operands.clear();
                }
                _=>{}
            }
        }
    }
    found
}

fn statics(class:&str)->Option<Arc<Statics>>{
    static CACHE:OnceLock<Mutex<HashMap<String,Option<Arc<Statics>>>>>=OnceLock::new();
    let mut cache=CACHE.get_or_init(Default::default).lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(found)=cache.get(class){return found.clone();}
    let found=vanilla(class).map(|parsed|Arc::new(scan(&parsed)));
    cache.insert(class.to_owned(),found.clone());
    found
}

fn vanilla(class:&str)->Option<Class>{
    let bytes=calcite_data::read_game_entry(calcite_data::vanilla_class(class)?).ok()?;
    Class::parse(usize::MAX,0,class,&bytes).ok()
}

pub(super) fn paired_statics(class:&str,key_owner:&str,value_owner:&str)->HashMap<String,String>{
    let mut found=HashMap::new();
    let Some(parsed)=vanilla(class)else{return found};
    let codes=parsed.file.methods.iter().filter(|method|parsed.utf8(method.name_index).is_ok_and(|name|name=="<clinit>"))
        .flat_map(|method|&method.attributes).filter_map(|attribute|match attribute{Attribute::Code{code,..}=>Some(code),_=>None});
    for code in codes{
        let mut key=None;
        for instruction in code{
            let Instruction::Getstatic(index)=*instruction else{continue};
            let Ok(field)=parsed.member(index)else{continue};
            if field.class==key_owner{key=Some(field.name.to_owned());}
            else if field.class==value_owner&&let Some(name)=key.take(){found.entry(name).or_insert_with(||field.name.to_owned());}
        }
    }
    found
}

impl Execution<'_>{
    pub(super) fn vanilla_static(&mut self,field:Member<'_>)->Result<Option<Value>>{
        if !field.class.starts_with("net/minecraft/"){return Ok(None);}
        let Some(found)=statics(field.class)else{return Ok(None)};
        use Operand::{Double,Float,Int,Long,Text};
        if let Some(constant)=found.constants.get(field.name){
            return Ok(Some(match constant{
                Int(n)=>Value::Int(*n),
                Long(n)=>Value::Long(*n),
                Float(n)=>Value::Float(*n),
                Double(n)=>Value::Double(*n),
                Text(text)=>self.string(text)?,
            }));
        }
        let Some(initializer)=found.initializers.get(field.name)else{return Ok(None)};
        Ok(Some(match (initializer.owner.as_str(),initializer.name.as_str(),initializer.operands.as_slice()){
            (FEATURES,"createKey",[Text(id)])=>self.resource_key("minecraft:worldgen/feature",&format!("minecraft:{id}"))?,
            (PLACEMENTS,"createKey",[Text(id)])=>self.resource_key("minecraft:worldgen/placed_feature",&format!("minecraft:{id}"))?,
            (super::registry::game::REGISTRIES,"createRegistryKey",[Text(id)])=>self.resource_key("minecraft:root",&format!("minecraft:{id}"))?,
            (providers::UNIFORM,"of"|"<init>",&[Int(min),Int(max)])=>self.uniform_int(min,max)?,
            (providers::CONSTANT,"of"|"<init>",&[Int(value)])=>self.constant_int(value)?,
            (packets::position::BLOCK,"<init>",&[Int(x),Int(y),Int(z)])=>self.native_block_pos([x,y,z])?,
            _=>return Ok(None),
        }))
    }
}
