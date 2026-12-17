use std::collections::HashMap;
use std::sync::LazyLock;
use unicode_blocks::{UnicodeBlock,find_unicode_block};
use unicode_general_category::{GeneralCategory,get_general_category};
use crate::vm::{Execution,Fault,Result,Value};

pub(super) const CLASS:&str="java/lang/Character$UnicodeBlock";

fn java_name(name:&str)->String{
    match name{
        "Greek and Coptic"=>"GREEK".into(),
        "Combining Diacritical Marks for Symbols"=>"COMBINING_MARKS_FOR_SYMBOLS".into(),
        "Cyrillic Supplement"=>"CYRILLIC_SUPPLEMENTARY".into(),
        _=>name.replace([' ','-'],"_").to_ascii_uppercase(),
    }
}

fn key(name:&str)->String{
    name.chars().filter(|c|!matches!(c,' '|'_'|'-')).map(|c|c.to_ascii_uppercase()).collect()
}

fn present(block:UnicodeBlock)->bool{
    (block.start()..=block.end()).filter_map(char::from_u32).any(|c|get_general_category(c)!=GeneralCategory::Unassigned)
}

static BLOCKS:LazyLock<HashMap<String,UnicodeBlock>>=LazyLock::new(||{
    let mut blocks=HashMap::new();
    let mut point=0;
    while point<=0x10ffff{
        if let Some(block)=char::from_u32(point).and_then(find_unicode_block){
            if present(block){
                blocks.insert(key(block.name()),block);
                blocks.insert(key(&java_name(block.name())),block);
            }
            point=block.end()+1;
        }else{point+=16;}
    }
    blocks
});

pub(super) fn named(name:&str)->Option<UnicodeBlock>{
    BLOCKS.get(&key(name)).copied()
}

pub(super) fn pattern(input:&str)->Option<(String,&str)>{
    let negative=match input.as_bytes().first()?{b'P'=>"^",b'p'=>"",_=>return None};
    let (property,rest)=input[1..].strip_prefix('{')?.split_once('}')?;
    let name=property.strip_prefix("In").or_else(||property.strip_prefix("blk=")).or_else(||property.strip_prefix("block="))?;
    let block=named(name)?;
    let range=format!(r"[{negative}\x{{{:X}}}-\x{{{:X}}}]",block.start(),block.end());
    Some((range,rest))
}

impl Execution<'_>{
    pub(super) fn char_block(&mut self,value:Value)->Result<Value>{
        let invalid=||Fault::new("java/lang/IllegalArgumentException","invalid Unicode block or code point");
        let block=match value{
            Value::Int(0xd800..=0xdb7f)=>return self.named(CLASS,"HIGH_SURROGATES"),
            Value::Int(0xdb80..=0xdbff)=>return self.named(CLASS,"HIGH_PRIVATE_USE_SURROGATES"),
            Value::Int(0xdc00..=0xdfff)=>return self.named(CLASS,"LOW_SURROGATES"),
            Value::Int(n)=>find_unicode_block(char::from_u32(n as u32).ok_or_else(invalid)?).filter(|b|named(b.name()).is_some()),
            _=>{
                let name=self.text(value)?;
                let normalized=key(name);
                for field in ["SURROGATES_AREA","HIGH_SURROGATES","HIGH_PRIVATE_USE_SURROGATES","LOW_SURROGATES"]{
                    if key(field)==normalized{return self.named(CLASS,field);}
                }
                Some(named(name).ok_or_else(invalid)?)
            }
        };
        if let Some(block)=block{self.named(CLASS,&java_name(block.name()))}else{Ok(Value::Null)}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn java_block_names_follow_the_character_database(){
        assert!(named("InBasicLatin").is_none());
        assert!(named("Basic Latin").unwrap().contains('Q'));
        assert_eq!(named("Greek"),named("GREEK_AND_COPTIC"));
        assert!(named("Todhri").is_some());
        assert!(named("Sidetic").is_none());
        assert_eq!(named("CJKUnifiedIdeographs").unwrap().start(),0x4e00);
        let (range,rest)=pattern("p{InCombiningDiacriticalMarks}+").unwrap();
        let re=fancy_regex::Regex::new(&format!("{range}{rest}")).unwrap();
        assert!(re.is_match("\u{0301}").unwrap());
        assert!(!re.is_match("a").unwrap());
    }
}
