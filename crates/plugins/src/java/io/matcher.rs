use crate::vm::{Execution,Fault,Result,Value};

pub(in crate::java) const MATCHER:&str="java/nio/file/PathMatcher";

fn invalid()->Fault{
    Fault::new("java/util/regex/PatternSyntaxException","invalid file glob")
}

fn glob_regex(glob:&str)->Result<String>{
    let mut regex=String::new();
    let mut chars=glob.chars().peekable();
    let mut group=false;
    while let Some(c)=chars.next(){
        match c{
            '*' if chars.next_if_eq(&'*').is_some()=>regex.push_str("(?s:.*)"),
            '*'=>regex.push_str("[^/]*"),
            '?'=>regex.push_str("[^/]"),
            '{' if group=>return Err(invalid()),
            '{'=>{group=true;regex.push_str("(?:");}
            ',' if group=>regex.push('|'),
            '}' if group=>{group=false;regex.push(')');}
            '['=>{
                regex.push_str("(?!/)[");
                if chars.next_if_eq(&'!').is_some(){regex.push('^');}
                loop{
                    let next=chars.next().ok_or_else(invalid)?;
                    if next=='/'{return Err(invalid());}
                    if matches!(next,'^'|'['|'&'|'\\'){regex.push('\\');}
                    regex.push(next);
                    if next==']'{break;}
                }
            }
            _=>{
                let literal=if c=='\\'{chars.next().ok_or_else(invalid)?}else{c};
                regex.push_str(&fancy_regex::escape(&literal.to_string()));
            }
        }
    }
    if group{return Err(invalid());}
    Ok(regex)
}

impl Execution<'_>{
    pub(super) fn path_matcher(&mut self,spec:Value)->Result<Value>{
        let (syntax,source)=self.text(spec)?.split_once(':').filter(|(name,_)|!name.is_empty())
            .ok_or_else(||Fault::new("java/lang/IllegalArgumentException","expected syntax:pattern"))?;
        let regex=match syntax.to_ascii_lowercase().as_str(){
            "glob"=>glob_regex(source)?,
            "regex"=>source.to_owned(),
            _=>return Err(Fault::new("java/lang/UnsupportedOperationException",syntax))
        };
        let pattern=self.regex_pattern(&regex,0)?;
        let matcher=self.new_object(MATCHER)?;
        self.put(matcher,"pattern",pattern)?;
        Ok(matcher)
    }

    pub(super) fn matches_path(&mut self,matcher:Value,path:Value)->Result<Value>{
        let input=self.string(self.text(path)?.to_owned())?;
        let regex=self.regex_matcher(self.field(matcher,"pattern"),input)?;
        self.virtual_call(regex,"matches","()Z",&[])
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn file_globs(){
        for (pattern,path,expected) in [
            ("**.{zip,mcpack}","packs/example.mcpack",true),
            ("**.{zip,mcpack}","example.zip",true),
            ("**.{zip,mcpack}","example.zip.old",false),
            ("*.zip","packs/example.zip",false),
            ("[!x]?.zip","ab.zip",true),
            ("[!x]?.zip","xb.zip",false),
            (r"\*.zip","*.zip",true)
        ]{
            let regex=fancy_regex::Regex::new(&format!("^{}$",glob_regex(pattern).unwrap())).unwrap();
            assert_eq!(regex.is_match(path).unwrap(),expected);
        }
    }
}
