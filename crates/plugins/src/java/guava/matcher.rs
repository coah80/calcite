use calcite_java_core::character;
use crate::vm::{Execution,Data,Fault,Member,Result,Value};
use super::arg;

impl Execution<'_>{
    fn matches_unit(&mut self,matcher:Value,c:u16,depth:u8)->Result<bool>{
        if depth>32{return Err(Fault::invalid("character matcher nesting too deep"));}
        self.charge(1)?;
        let a=self.field(matcher,"a");
        let b=self.field(matcher,"b");
        let as_char=char::from_u32(c.into());
        let result=match self.text(matcher)?{
            "is"=>c==a.int()? as u16,
            "isNot"=>c!=a.int()? as u16,
            "any"=>true,
            "none"=>false,
            "ascii"=>c<128,
            "inRange"=>(a.int()?..=b.int()?).contains(&i32::from(c)),
            "whitespace"=>as_char.is_some_and(char::is_whitespace),
            "breakingWhitespace"=>as_char.is_some_and(char::is_whitespace)&&!matches!(c,0xa0|0x2007|0x202f),
            "javaLetterOrDigit"=>character::is_letter_or_digit(c),
            "javaLetter"=>as_char.is_some_and(char::is_alphabetic),
            "javaUpperCase"=>as_char.is_some_and(char::is_uppercase),
            "javaLowerCase"=>as_char.is_some_and(char::is_lowercase),
            "digit"|"javaDigit"=>character::is_letter_or_digit(c)&&!as_char.is_some_and(char::is_alphabetic),
            "javaIsoControl"=>as_char.is_some_and(char::is_control),
            "anyOf"|"noneOf"=>{
                let negate=self.text(matcher)?=="noneOf";
                self.charge(self.text(a)?.len()/4)?;
                self.text(a)?.encode_utf16().any(|unit|unit==c)!=negate
            }
            "negate"=>!self.matches_unit(a,c,depth+1)?,
            "and"=>self.matches_unit(a,c,depth+1)?&&self.matches_unit(b,c,depth+1)?,
            "or"=>self.matches_unit(a,c,depth+1)?||self.matches_unit(b,c,depth+1)?,
            _=>return Err(Fault::invalid("invalid character matcher")),
        };
        Ok(result)
    }

    pub(super) fn matcher_split(&mut self,matcher:Value,text:&str,limit:i32)->Result<Vec<String>>{
        let mut result=Vec::new();
        let mut from=0;
        for (i,c) in text.char_indices(){
            if result.len()+1>=limit as usize{break;}
            if c.len_utf16()==1&&self.matches_unit(matcher,c as u16,0)?{
                result.push(text[from..i].into());
                from=i+c.len_utf8();
            }
        }
        result.push(text[from..].into());
        Ok(result)
    }

    pub(super) fn matcher_trim<'a>(&mut self,matcher:Value,mut text:&'a str)->Result<&'a str>{
        while let Some(c)=text.chars().next()&&c.len_utf16()==1&&self.matches_unit(matcher,c as u16,0)?{
            text=&text[c.len_utf8()..];
        }
        while let Some(c)=text.chars().next_back()&&c.len_utf16()==1&&self.matches_unit(matcher,c as u16,0)?{
            text=&text[..text.len()-c.len_utf8()];
        }
        Ok(text)
    }

    pub(super) fn char_matcher(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let first=||arg(args,0);
        let result=match m.name{
            "any"|"none"|"is"|"isNot"|"anyOf"|"noneOf"|"ascii"|"inRange"|"whitespace"|"breakingWhitespace"
            |"digit"|"javaDigit"|"javaLetter"|"javaLetterOrDigit"|"javaUpperCase"|"javaLowerCase"|"javaIsoControl"
            |"and"|"or"|"negate"=>{
                let matcher=self.allocate(m.class,Data::Text(m.name.into()))?;
                for (key,value) in ["a","b"].into_iter().zip([this].into_iter().filter(|v|*v!=Null).chain(args.iter().copied())){
                    self.put(matcher,key,value)?;
                }
                matcher
            }
            "precomputed"=>this,
            "matches"|"apply"=>{
                let unit=self.adapt(first()?,"C")?.int()? as u16;
                self.matches_unit(this,unit,0)?.into()
            }
            "matchesAnyOf"|"matchesNoneOf"|"matchesAllOf"|"countIn"|"indexIn"|"lastIndexIn"|"retainFrom"|"removeFrom"
            |"replaceFrom"|"collapseFrom"|"trimAndCollapseFrom"|"trimFrom"|"trimLeadingFrom"|"trimTrailingFrom"=>{
                let input=self.text(first()?)?.to_owned();
                let units=input.encode_utf16().collect::<Vec<_>>();
                let hits=units.iter().map(|&c|self.matches_unit(this,c,0)).collect::<Result<Vec<_>>>()?;
                match m.name{
                    "matchesAnyOf"=>hits.contains(&true).into(),
                    "matchesNoneOf"=>(!hits.contains(&true)).into(),
                    "matchesAllOf"=>(!hits.contains(&false)).into(),
                    "countIn"=>Int(hits.iter().filter(|&&b|b).count() as i32),
                    "indexIn"=>{
                        let from=args.get(1).copied().unwrap_or(Int(0)).int()? as usize;
                        if from>hits.len(){return Err(Fault::new("java/lang/IndexOutOfBoundsException","invalid start"));}
                        Int(hits[from..].iter().position(|&b|b).map_or(-1,|i|(i+from) as i32))
                    }
                    "lastIndexIn"=>Int(hits.iter().rposition(|&b|b).map_or(-1,|i|i as i32)),
                    _=>{
                        let start=if matches!(m.name,"trimFrom"|"trimAndCollapseFrom"|"trimLeadingFrom"){
                            hits.iter().position(|&b|!b).unwrap_or(units.len())
                        }else{0};
                        let end=if matches!(m.name,"trimFrom"|"trimAndCollapseFrom"|"trimTrailingFrom"){
                            hits.iter().rposition(|&b|!b).map_or(0,|i|i+1)
                        }else{units.len()};
                        let replacement=match args.get(1){
                            Some(Int(c))=>vec![*c as u16],
                            Some(&v)=>self.text(v)?.encode_utf16().collect(),
                            None=>Vec::new(),
                        };
                        let mut out=Vec::new();
                        for i in start..end{
                            let matching=hits[i];
                            match m.name{
                                "removeFrom" if matching=>{}
                                "retainFrom" if !matching=>{}
                                "collapseFrom"|"trimAndCollapseFrom" if matching&&i>start&&hits[i-1]=>{}
                                "collapseFrom"|"trimAndCollapseFrom"|"replaceFrom" if matching=>{
                                    self.charge(replacement.len())?;
                                    out.extend(&replacement);
                                }
                                _=>out.push(units[i]),
                            }
                        }
                        self.string(String::from_utf16_lossy(&out))?
                    }
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
