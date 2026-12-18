const C0: [&str;32]=[
    "NULL","START OF HEADING","START OF TEXT","END OF TEXT","END OF TRANSMISSION","ENQUIRY","ACKNOWLEDGE",
    "BEL","BACKSPACE","CHARACTER TABULATION","LINE FEED (LF)","LINE TABULATION","FORM FEED (FF)",
    "CARRIAGE RETURN (CR)","SHIFT OUT","SHIFT IN","DATA LINK ESCAPE","DEVICE CONTROL ONE","DEVICE CONTROL TWO",
    "DEVICE CONTROL THREE","DEVICE CONTROL FOUR","NEGATIVE ACKNOWLEDGE","SYNCHRONOUS IDLE","END OF TRANSMISSION BLOCK",
    "CANCEL","END OF MEDIUM","SUBSTITUTE","ESCAPE","INFORMATION SEPARATOR FOUR","INFORMATION SEPARATOR THREE",
    "INFORMATION SEPARATOR TWO","INFORMATION SEPARATOR ONE",
];
const C1: [&str;33]=[
    "DELETE","PADDING CHARACTER","HIGH OCTET PRESET","BREAK PERMITTED HERE","NO BREAK HERE","LATIN 1 SUPPLEMENT 84",
    "NEXT LINE (NEL)","START OF SELECTED AREA","END OF SELECTED AREA","CHARACTER TABULATION SET",
    "CHARACTER TABULATION WITH JUSTIFICATION","LINE TABULATION SET","PARTIAL LINE FORWARD","PARTIAL LINE BACKWARD",
    "REVERSE LINE FEED","SINGLE SHIFT TWO","SINGLE SHIFT THREE","DEVICE CONTROL STRING","PRIVATE USE ONE",
    "PRIVATE USE TWO","SET TRANSMIT STATE","CANCEL CHARACTER","MESSAGE WAITING","START OF GUARDED AREA",
    "END OF GUARDED AREA","START OF STRING","SINGLE GRAPHIC CHARACTER INTRODUCER","SINGLE CHARACTER INTRODUCER",
    "CONTROL SEQUENCE INTRODUCER","STRING TERMINATOR","OPERATING SYSTEM COMMAND","PRIVACY MESSAGE",
    "APPLICATION PROGRAM COMMAND",
];

fn derived(code:u32)->Option<&'static str>{
    Some(match code{
        0x3400..=0x4dbf=>"CJK UNIFIED IDEOGRAPHS EXTENSION A",
        0x4e00..=0x9fff=>"CJK UNIFIED IDEOGRAPHS",
        0xac00..=0xd7a3=>"HANGUL SYLLABLES",
        0xd800..=0xdb7f=>"HIGH SURROGATES",
        0xdb80..=0xdbff=>"HIGH PRIVATE USE SURROGATES",
        0xdc00..=0xdfff=>"LOW SURROGATES",
        0xe000..=0xf8ff=>"PRIVATE USE AREA",
        0x17000..=0x187f7=>"TANGUT",
        0x18d00..=0x18d08=>"TANGUT SUPPLEMENT",
        0x20000..=0x2a6df=>"CJK UNIFIED IDEOGRAPHS EXTENSION B",
        0x2a700..=0x2b739=>"CJK UNIFIED IDEOGRAPHS EXTENSION C",
        0x2b740..=0x2b81d=>"CJK UNIFIED IDEOGRAPHS EXTENSION D",
        0x2b820..=0x2cea1=>"CJK UNIFIED IDEOGRAPHS EXTENSION E",
        0x2ceb0..=0x2ebe0=>"CJK UNIFIED IDEOGRAPHS EXTENSION F",
        0x2ebf0..=0x2ee5d=>"CJK UNIFIED IDEOGRAPHS EXTENSION I",
        0x30000..=0x3134a=>"CJK UNIFIED IDEOGRAPHS EXTENSION G",
        0x31350..=0x323af=>"CJK UNIFIED IDEOGRAPHS EXTENSION H",
        0xf0000..=0xffffd=>"SUPPLEMENTARY PRIVATE USE AREA A",
        0x100000..=0x10fffd=>"SUPPLEMENTARY PRIVATE USE AREA B",
        _=>return None,
    })
}

pub fn character_name(code:u32)->Option<String>{
    Some(match code{
        0..=31=>C0[code as usize].to_owned(),
        0x7f..=0x9f=>C1[code as usize-0x7f].to_owned(),
        _=>if let Some(block)=derived(code){format!("{block} {code:X}")}
            else{unicode_names2::name(char::from_u32(code)?)?.to_string()},
    })
}

pub fn code_point_of(name:&str)->Option<u32>{
    let name=name.trim_matches(|c:char|c<=' ');
    if name.len()>384||name.starts_with('-'){return None;}
    let name=name.to_uppercase();
    if let Some(index)=C0.iter().position(|&s|s==name){return Some(index as u32);}
    if let Some(index)=C1.iter().position(|&s|s==name){return Some(index as u32+0x7f);}
    if let Some((block,hex))=name.rsplit_once(' ')
        && let Ok(code)=u32::from_str_radix(hex,16)
        && derived(code)==Some(block) && format!("{code:X}")==hex{
        return Some(code);
    }
    let code=unicode_names2::character(&name)? as u32;
    (character_name(code)?==name).then_some(code)
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn canonical_names_only(){
        for (name,code) in [("latin small letter a",97),("BEL",7),("BELL",0x1f514),("NEXT LINE (NEL)",0x85),
            ("HIGH SURROGATES D81A",0xd81a),("CJK UNIFIED IDEOGRAPHS 4E00",0x4e00),("HANGUL SYLLABLES AC00",0xac00),
            ("GRINNING FACE",0x1f600),("SUPPLEMENTARY PRIVATE USE AREA B 10FFFD",0x10fffd)]{
            assert_eq!(code_point_of(name),Some(code),"{name}");
            assert_eq!(character_name(code).as_deref(),Some(name.to_ascii_uppercase().as_str()));
        }
        for rejected in ["GRINNING_FACE","LF","CJK UNIFIED IDEOGRAPHS 04E00","HANGUL SYLLABLE GA",
            "CJK UNIFIED IDEOGRAPH-4E00","CJK UNIFIED IDEOGRAPHS EXTENSION I 2EE5E"]{
            assert_eq!(code_point_of(rejected),None);
        }
    }
}
