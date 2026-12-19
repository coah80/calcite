use sha1::{Digest,Sha1};

use crate::vm::{Fault, Result};
use super::invalid;

pub(super) const MAP:&str="java.util.HashMap";
pub(super) const LINKED:&str="java.util.LinkedHashMap";
pub(super) const LIST:&str="java.util.ArrayList";
pub(super) const SET:&str="java.util.HashSet";
pub(super) const NUMBER:&str="java.lang.Number";
pub(super) const WRAPPER:&str="org.bukkit.util.io.Wrapper";
pub(super) const IMMUTABLE_MAP:&str="com.google.common.collect.ImmutableMap$SerializedForm";
pub(super) const IMMUTABLE_LIST:&str="com.google.common.collect.ImmutableList$SerializedForm";
pub(super) const ARRAY_LIST:&str="java.util.Arrays$ArrayList";
pub(super) const UUID:&str="java.util.UUID";
pub(super) const DATE:&str="java.util.Date";

#[derive(Clone, Copy)]
pub(super) struct Layout{
    pub uid:i64,
    pub flags:u8,
    pub fields:&'static [(&'static str,&'static str)],
    pub parent:Option<&'static str>,
}

fn array_uid(name:&str)->Result<i64>{
    let mut data=Vec::new();
    calcite_java_core::mutf8::write(name,&mut data,&mut Vec::new());
    data.extend(0x411_i32.to_be_bytes());
    let hash=Sha1::digest(&data);
    Ok(i64::from_le_bytes(hash[..8].try_into().map_err(|_|invalid("bad class digest"))?))
}

pub(super) fn scalar(ty:&str)->Option<&'static str>{
    Some(match ty{
        "Z"=>"Boolean","B"=>"Byte","S"=>"Short","C"=>"Char","I"=>"Int","J"=>"Long","F"=>"Float","D"=>"Double",_=>return None,
    })
}

pub(super) fn layout(name:&str)->Result<Layout>{
    let basic=|uid,fields|Layout{uid,flags:2,fields,parent:None};
    let number=|uid,fields|Layout{parent:Some(NUMBER),..basic(uid,fields)};
    let custom=|uid,fields|Layout{flags:3,..basic(uid,fields)};
    Ok(match name{
        "java.lang.Enum"=>Layout{flags:0x12,..basic(0,&[])},
        NUMBER=>basic(-8742448824652078965,&[]),
        "java.lang.Boolean"=>basic(-3665804199014368530,&[("value","Z")]),
        "java.lang.Character"=>basic(3786198910865385080,&[("value","C")]),
        "java.lang.Byte"=>number(-7183698231559129828,&[("value","B")]),
        "java.lang.Short"=>number(7515723908773894738,&[("value","S")]),
        "java.lang.Integer"=>number(1360826667806852920,&[("value","I")]),
        "java.lang.Long"=>number(4290774380558885855,&[("value","J")]),
        "java.lang.Float"=>number(-2671257302660747028,&[("value","F")]),
        "java.lang.Double"=>number(-9172774392245257468,&[("value","D")]),
        UUID=>basic(-4856846361193249489,&[("leastSigBits","J"),("mostSigBits","J")]),
        DATE=>custom(7523967970034938905,&[]),
        WRAPPER=>basic(-986209235411767547,&[("map","Ljava/util/Map;")]),
        MAP=>custom(362498820763181265,&[("loadFactor","F"),("threshold","I")]),
        LINKED=>Layout{parent:Some(MAP),..basic(7373984972572414692,&[("accessOrder","Z")])},
        LIST=>custom(8683452581122892189,&[("size","I")]),
        SET=>custom(-5024744406713321676,&[]),
        ARRAY_LIST=>basic(-2764017481108945198,&[("a","[Ljava/lang/Object;")]),
        IMMUTABLE_MAP=>basic(0,&[("keys","Ljava/lang/Object;"),("values","Ljava/lang/Object;")]),
        IMMUTABLE_LIST=>basic(0,&[("elements","[Ljava/lang/Object;")]),
        _ if name.starts_with('[')&&name.len()<=1024=>{
            let tail=name.trim_start_matches('[');
            if name.len()-tail.len()>64||scalar(tail).is_none()&&!(tail.starts_with('L')&&tail.ends_with(';')&&tail.len()>2){
                return Err(invalid("invalid array descriptor"));
            }
            basic(array_uid(name)?,&[])
        }
        _=>return Err(Fault::new("java/io/InvalidClassException",format!("unsupported serialized class {name}")))
    })
}

#[cfg(test)]
mod tests{
    #[test]
    fn standard_array_identifiers(){
        for (name,uid) in [("[B",-5984413125824719648),("[I",5600894804908749477),("[Ljava.lang.Object;",-8012369246846506644),("[Ljava.lang.String;",-5921575005990323385)]{
            assert_eq!(super::array_uid(name).unwrap(),uid);
        }
    }
}
