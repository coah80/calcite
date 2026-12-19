use std::fmt::Write as _;
use super::{error,Result};

#[derive(Debug,Clone,PartialEq,Eq,Hash)]
pub(super) struct Artifact{
    pub group:String,
    pub name:String,
    pub version:String,
    pub classifier:String,
    pub extension:String,
}

fn segment(s:&str)->bool{
    !s.is_empty() && s.len()<=192 && !s.starts_with('.') && !s.ends_with('.') && s.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'_'|b'-'|b'+'))
}

impl Artifact {
    pub fn parse(value:&str)->Result<Self>{
        if value.len()>768{return Err(error("Maven coordinate is too long"));}
        let fields=value.split(':').collect::<Vec<_>>();
        let (group,name,extension,classifier,version)=match fields.as_slice(){
            [g,n,v]=>(*g,*n,"jar","",*v),
            [g,n,e,v]=>(*g,*n,*e,"",*v),
            [g,n,e,c,v]=>(*g,*n,*e,*c,*v),
            _=>return Err(error(format!("invalid Maven coordinate {value}"))),
        };
        if !segment(group)||!group.split('.').all(segment)||!segment(name)||!segment(version)||!segment(extension)||!classifier.is_empty()&&!segment(classifier){
            return Err(error(format!("invalid Maven coordinate {value}")));
        }
        Ok(Self{group:group.into(),name:name.into(),version:version.into(),classifier:classifier.into(),extension:extension.into()})
    }

    pub fn pom(&self)->Self{
        Self{extension:"pom".into(),classifier:String::new(),..self.clone()}
    }

    pub fn key(&self)->String{format!("{}:{}:{}:{}",self.group,self.name,self.extension,self.classifier)}

    pub fn relative(&self)->String{self.filename_version(&self.version)}

    fn filename_version(&self,file_version:&str)->String{
        let Self{group,name,version,classifier,extension}=self;
        let mut path=format!("{}/{name}/{version}/{name}-{file_version}",group.replace('.',"/"));
        if !classifier.is_empty(){path.push('-');path.push_str(classifier);}
        let _=write!(path,".{extension}");
        path
    }

    pub fn snapshot_path(&self,bytes:&[u8])->Result<Option<String>>{
        #[derive(serde::Deserialize)]
        struct Metadata{versioning:Versioning}
        #[derive(serde::Deserialize)]
        #[serde(rename_all="camelCase")]
        struct Versioning{snapshot_versions:Versions}
        #[derive(serde::Deserialize)]
        struct Versions{#[serde(rename="snapshotVersion",default)] entries:Vec<Entry>}
        #[derive(serde::Deserialize)]
        struct Entry{extension:String,#[serde(default)] classifier:String,value:String}

        let Some(prefix)=self.version.strip_suffix("SNAPSHOT") else{return Ok(None)};
        let metadata:Metadata=super::pom::parse_xml(bytes)?;
        for entry in metadata.versioning.snapshot_versions.entries{
            if entry.extension!=self.extension||entry.classifier!=self.classifier{continue;}
            if !segment(&entry.value)||!entry.value.starts_with(prefix){return Err(error("invalid Maven snapshot version"));}
            return Ok(Some(self.filename_version(&entry.value)));
        }
        Ok(None)
    }

    pub fn from_url(url:&str)->Result<Self>{
        let path=url.strip_prefix(super::CENTRAL).ok_or_else(||error("unknown library origin"))?;
        let mut parts=path.rsplitn(4,'/');
        let fail=||error("invalid library catalog entry");
        let file=parts.next().ok_or_else(fail)?;
        let version=parts.next().ok_or_else(fail)?;
        let name=parts.next().ok_or_else(fail)?;
        let group=parts.next().ok_or_else(fail)?.replace('/',".");
        let suffix=file.strip_prefix(&format!("{name}-{version}")).ok_or_else(fail)?;
        let (classifier,extension)=suffix.rsplit_once('.').ok_or_else(fail)?;
        let classifier=classifier.strip_prefix('-').unwrap_or(classifier);
        let value=Self::parse(&format!("{group}:{name}:{extension}:{classifier}:{version}"))?;
        if value.relative()!=path{return Err(fail());}
        Ok(value)
    }
}

impl std::fmt::Display for Artifact{
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{
        write!(f,"{}:{}:{}",self.group,self.name,self.extension)?;
        if !self.classifier.is_empty(){write!(f,":{}",self.classifier)?;}
        write!(f,":{}",self.version)
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn coordinates_stay_in_cache(){
        assert_eq!(Artifact::parse("org.example:server:1.0").unwrap().relative(),"org/example/server/1.0/server-1.0.jar");
        assert_eq!(Artifact::parse("org.example:api:jar:linux-x86:2").unwrap().relative(),"org/example/api/2/api-2-linux-x86.jar");
        for invalid in ["g:a","..:a:1","g:a:..","g::1","g:a/b:1","g:abc%2F:1","g:a:jar:..:1","g:a:1?","g:a:\\\\x"]{assert!(Artifact::parse(invalid).is_err());}
    }

    #[test]
    fn pinned_coordinates_are_reversible(){
        for row in calcite_http::artifacts::LIBRARIES.lines(){
            let url=row.split_ascii_whitespace().nth(2).unwrap();
            if url.starts_with(super::super::CENTRAL)&&url.ends_with(".jar"){assert!(Artifact::from_url(url).is_ok(),"{url}");}
        }
    }
}
