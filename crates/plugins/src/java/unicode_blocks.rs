use std::collections::HashMap;
use std::sync::LazyLock;
use unicode_blocks::{UnicodeBlock,find_unicode_block};
use unicode_general_category::{GeneralCategory,get_general_category};
use crate::vm::{Execution,Fault,Result,Value};

pub(super) const SCRIPT:&str="java/lang/Character$UnicodeScript";
pub(super) const SCRIPTS:&[&str]=&[
    "COMMON","LATIN","GREEK","CYRILLIC","ARMENIAN","HEBREW","ARABIC","SYRIAC",
    "THAANA","DEVANAGARI","BENGALI","GURMUKHI","GUJARATI","ORIYA","TAMIL","TELUGU",
    "KANNADA","MALAYALAM","SINHALA","THAI","LAO","TIBETAN","MYANMAR","GEORGIAN",
    "HANGUL","ETHIOPIC","CHEROKEE","CANADIAN_ABORIGINAL","OGHAM","RUNIC","KHMER","MONGOLIAN",
    "HIRAGANA","KATAKANA","BOPOMOFO","HAN","YI","OLD_ITALIC","GOTHIC","DESERET",
    "INHERITED","TAGALOG","HANUNOO","BUHID","TAGBANWA","LIMBU","TAI_LE","LINEAR_B",
    "UGARITIC","SHAVIAN","OSMANYA","CYPRIOT","BRAILLE","BUGINESE","COPTIC","NEW_TAI_LUE",
    "GLAGOLITIC","TIFINAGH","SYLOTI_NAGRI","OLD_PERSIAN","KHAROSHTHI","BALINESE","CUNEIFORM","PHOENICIAN",
    "PHAGS_PA","NKO","SUNDANESE","BATAK","LEPCHA","OL_CHIKI","VAI","SAURASHTRA",
    "KAYAH_LI","REJANG","LYCIAN","CARIAN","LYDIAN","CHAM","TAI_THAM","TAI_VIET",
    "AVESTAN","EGYPTIAN_HIEROGLYPHS","SAMARITAN","MANDAIC","LISU","BAMUM","JAVANESE","MEETEI_MAYEK",
    "IMPERIAL_ARAMAIC","OLD_SOUTH_ARABIAN","INSCRIPTIONAL_PARTHIAN","INSCRIPTIONAL_PAHLAVI","OLD_TURKIC","BRAHMI","KAITHI","MEROITIC_HIEROGLYPHS",
    "MEROITIC_CURSIVE","SORA_SOMPENG","CHAKMA","SHARADA","TAKRI","MIAO","CAUCASIAN_ALBANIAN","BASSA_VAH",
    "DUPLOYAN","ELBASAN","GRANTHA","PAHAWH_HMONG","KHOJKI","LINEAR_A","MAHAJANI","MANICHAEAN",
    "MENDE_KIKAKUI","MODI","MRO","OLD_NORTH_ARABIAN","NABATAEAN","PALMYRENE","PAU_CIN_HAU","OLD_PERMIC",
    "PSALTER_PAHLAVI","SIDDHAM","KHUDAWADI","TIRHUTA","WARANG_CITI","AHOM","ANATOLIAN_HIEROGLYPHS","HATRAN",
    "MULTANI","OLD_HUNGARIAN","SIGNWRITING","ADLAM","BHAIKSUKI","MARCHEN","NEWA","OSAGE",
    "TANGUT","MASARAM_GONDI","NUSHU","SOYOMBO","ZANABAZAR_SQUARE","HANIFI_ROHINGYA","OLD_SOGDIAN","SOGDIAN",
    "DOGRA","GUNJALA_GONDI","MAKASAR","MEDEFAIDRIN","ELYMAIC","NANDINAGARI","NYIAKENG_PUACHUE_HMONG","WANCHO",
    "YEZIDI","CHORASMIAN","DIVES_AKURU","KHITAN_SMALL_SCRIPT","VITHKUQI","OLD_UYGHUR","CYPRO_MINOAN","TANGSA",
    "TOTO","KAWI","NAG_MUNDARI","TODHRI","GARAY","TULU_TIGALARI","SUNUWAR","GURUNG_KHEMA",
    "KIRAT_RAI","OL_ONAL","UNKNOWN",
];

pub(super) fn script_of(code:i32)->Result<&'static str>{
    if !(0..=0x10ffff).contains(&code){return Err(Fault::new("java/lang/IllegalArgumentException","invalid Unicode code point"));}
    let Some(ch)=char::from_u32(code as u32)else{return Ok("UNKNOWN")};
    if ch.is_ascii(){return Ok(if ch.is_ascii_alphabetic(){"LATIN"}else{"COMMON"});}
    static SCRIPTS_BY_REGEX:LazyLock<Vec<(fancy_regex::Regex,&str)>>=LazyLock::new(||{
        SCRIPTS.iter().filter_map(|&name|fancy_regex::Regex::new(&format!(r"\p{{sc={name}}}")).ok().map(|pattern|(pattern,name))).collect()
    });
    let mut bytes=[0;4];
    let text=ch.encode_utf8(&mut bytes);
    Ok(SCRIPTS_BY_REGEX.iter().find(|(pattern,_)|pattern.is_match(text).unwrap_or(false)).map_or("UNKNOWN",|entry|entry.1))
}

impl Execution<'_>{
    pub(super) fn unicode_script(&mut self,name:&str)->Result<Value>{
        let ordinal=SCRIPTS.iter().position(|&script|script==name)
            .ok_or_else(||Fault::new("java/lang/IllegalArgumentException",name))?;
        let script=self.named(SCRIPT,name)?;
        if self.field(script,"ordinal")==Value::Null{
            let name=self.string(name)?;
            self.put(script,"name",name)?;
            self.put(script,"ordinal",Value::Int(ordinal as i32))?;
        }
        Ok(script)
    }
}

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
