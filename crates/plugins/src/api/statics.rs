use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use ristretto_classfile::attributes::{Attribute, Instruction};

use super::{packets, providers};
use crate::vm::{Class, Execution, Member, Result, Value};

const FEATURES:&str="net/minecraft/data/worldgen/features/FeatureUtils";
const PLACEMENTS:&str="net/minecraft/data/worldgen/placement/PlacementUtils";

#[derive(Clone)]
enum Operand{Int(i32),Text(String)}

#[derive(Clone)]
struct Initializer{owner:String,name:String,operands:Vec<Operand>}

type Initializers=Arc<HashMap<String,Initializer>>;

fn operand(class:&Class,index:u16)->Option<Operand>{
    let pool=&class.file.constant_pool;
    pool.try_get_integer(index).ok().map(|&n|Operand::Int(n))
        .or_else(||pool.try_get_string(index).ok().map(|text|Operand::Text(text.to_rust_string())))
}

fn scan(class:&Class)->HashMap<String,Initializer>{
    let mut found=HashMap::new();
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
                        found.insert(field.name.to_owned(),Initializer{owner,name,operands:std::mem::take(&mut operands)});
                    }
                    operands.clear();
                }
                _=>{}
            }
        }
    }
    found
}

fn initializers(class:&str)->Option<Initializers>{
    static CACHE:OnceLock<Mutex<HashMap<String,Option<Initializers>>>>=OnceLock::new();
    let mut cache=CACHE.get_or_init(Default::default).lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(found)=cache.get(class){return found.clone();}
    let found=calcite_data::vanilla_class(class).and_then(|location|{
        let bytes=calcite_data::read_game_entry(location).ok()?;
        let parsed=Class::parse(usize::MAX,0,class,&bytes).ok()?;
        Some(Arc::new(scan(&parsed)))
    });
    cache.insert(class.to_owned(),found.clone());
    found
}

impl Execution<'_>{
    pub(super) fn vanilla_static(&mut self,field:Member<'_>)->Result<Option<Value>>{
        if !field.class.starts_with("net/minecraft/"){return Ok(None);}
        let Some(found)=initializers(field.class)else{return Ok(None)};
        let Some(initializer)=found.get(field.name)else{return Ok(None)};
        use Operand::{Int,Text};
        Ok(Some(match (initializer.owner.as_str(),initializer.name.as_str(),initializer.operands.as_slice()){
            (FEATURES,"createKey",[Text(id)])=>self.resource_key("minecraft:worldgen/feature",&format!("minecraft:{id}"))?,
            (PLACEMENTS,"createKey",[Text(id)])=>self.resource_key("minecraft:worldgen/placed_feature",&format!("minecraft:{id}"))?,
            (providers::UNIFORM,"of"|"<init>",&[Int(min),Int(max)])=>self.uniform_int(min,max)?,
            (providers::CONSTANT,"of"|"<init>",&[Int(value)])=>self.constant_int(value)?,
            (packets::position::BLOCK,"<init>",&[Int(x),Int(y),Int(z)])=>self.native_block_pos([x,y,z])?,
            _=>return Ok(None),
        }))
    }
}
