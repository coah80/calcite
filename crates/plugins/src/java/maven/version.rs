use std::cmp::Ordering;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(in crate::java) const COMPARABLE:&str="org/apache/maven/artifact/versioning/ComparableVersion";

#[derive(Debug,PartialEq,Eq)]
enum Part<'a>{
    Number(&'a str,bool),
    Qualifier(&'a str),
}

fn qualifier(s:&str,number_follows:bool)->&str{
    match s{
        "final"|"ga"|"release"=>"",
        "cr"=>"rc",
        "a" if number_follows=>"alpha",
        "b" if number_follows=>"beta",
        "m" if number_follows=>"milestone",
        _=>s,
    }
}

fn order(s:&str)->(u8,&str){
    let index=["alpha","beta","milestone","rc","snapshot","","sp"].iter().position(|&value|value==s);
    (index.map_or(7,|n|n as u8),s)
}

fn parts(version:&str)->Vec<Part<'_>>{
    let mut parts=Vec::new();
    let mut start=0;
    let mut number=false;
    let mut hyphen=false;
    let mut trim=0;
    for (i,ch) in version.char_indices().chain([(version.len(),'-')]){
        let separator=matches!(ch,'.'|'-'|'_');
        let digit=ch.is_ascii_digit();
        if !separator&&(i==start||number==digit){number=digit;continue;}
        let s=&version[start..i];
        let part=if number||s.is_empty(){
            let digits=s.trim_start_matches('0');
            Part::Number(if digits.is_empty(){"0"}else{digits},hyphen)
        }else{Part::Qualifier(qualifier(s,digit))};
        if !matches!(part,Part::Number("0",_)|Part::Qualifier("")){trim=parts.len()+1;}
        parts.push(part);
        hyphen=ch!='.';
        if hyphen{parts.truncate(trim);}
        start=i+usize::from(separator);
        number=digit;
    }
    parts
}

fn compare(a:Option<&Part<'_>>,b:Option<&Part<'_>>)->Ordering{
    use Part::{Number,Qualifier};
    match (a,b){
        (Some(Number(x,sep_x)),Some(Number(y,sep_y)))=>sep_y.cmp(sep_x).then(x.len().cmp(&y.len())).then(x.cmp(y)),
        (Some(Qualifier(x)),Some(Qualifier(y)))=>order(x).cmp(&order(y)),
        (Some(Qualifier(x)),None)=>order(x).cmp(&order("")),
        (Some(Number("0",_)),None)=>Ordering::Equal,
        (Some(Number(..)),_)=>Ordering::Greater,
        (Some(Qualifier(_)),Some(Number(..)))=>Ordering::Less,
        (None,Some(_))=>compare(b,None).reverse(),
        (None,None)=>Ordering::Equal,
    }
}

pub(in crate::java) fn compare_versions(a:&str,b:&str)->Ordering{
    let (a,b)=(a.to_lowercase(),b.to_lowercase());
    let (a,b)=(parts(&a),parts(&b));
    (0..a.len().max(b.len())).map(|i|compare(a.get(i),b.get(i))).find(|result|!result.is_eq()).unwrap_or(Ordering::Equal)
}

fn canonical(version:&str)->String{
    let mut result=String::new();
    for part in parts(&version.to_lowercase()){
        let (sep,token)=match part{
            Part::Number(s,hyphen)=>(if hyphen{'-'}else{'.'},s),
            Part::Qualifier(q)=>('-',q),
        };
        if !result.is_empty(){result.push(sep);}
        result.push_str(token);
    }
    result
}

impl Execution<'_>{
    pub(in crate::java) fn maven_version(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let parsing=matches!(m.name,"<init>"|"parseVersion");
        if parsing&&m.descriptor!="(Ljava/lang/String;)V"||!parsing&&!self.object(this).is_ok_and(|object|matches!(object.data,Data::Text(_))){
            return Ok(None);
        }
        let result=match m.name{
            "<init>"|"parseVersion"=>{
                let raw=self.text(arg(args,0)?)?.to_owned();
                if raw.len()>65536{return Err(Fault::new("java/lang/IllegalArgumentException","version is too long"));}
                self.object_mut(this)?.data=Data::Text(raw);
                Value::Null
            }
            "compareTo"=>Value::Int(compare_versions(self.text(this)?,self.text(arg(args,0)?)?) as i32),
            "getCanonical"=>self.string(canonical(self.text(this)?))?,
            "hashCode"=>Value::Int(calcite_java_core::string_hash(&canonical(self.text(this)?))),
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn versions_follow_maven_order(){
        for (a,b) in [("1.0.0.Final","1"),("1.0-ga","1"),("1-a1","1-alpha-1"),("1-rc1","1.0-CR1"),("1-foo.0.0","1.0.0-foo"),("1.0.0","1.0.0-release")]{
            assert_eq!(compare_versions(a,b),Ordering::Equal,"{a} = {b}");
            assert_eq!(canonical(a),canonical(b));
        }
        for pair in ["1-alpha","1.0b1","1.0-m2","1.rc1","1-SNAPSHOT","1","1-sp","1-stable","1-1","1.1","1.0002","1.19","1.1234567890123456789012345","2"].windows(2){
            assert!(compare_versions(pair[0],pair[1]).is_lt(),"{pair:?}");
            assert!(compare_versions(pair[1],pair[0]).is_gt(),"{pair:?}");
        }
    }
}
