use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};
use calcite_nbt::{Compound,Tag};

pub(super) const MANAGER:&str="org/bukkit/structure/StructureManager";
pub(super) const STRUCTURE:&str="org/bukkit/structure/Structure";

impl Execution<'_>{
    fn structure_value(&mut self,data:Compound)->Result<Value>{
        let structure=self.new_object(STRUCTURE)?;
        let contents=self.native_tag(&Tag::Compound(data))?;
        self.put(structure,"contents",contents)?;
        Ok(structure)
    }

    pub(super) fn structure_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        Ok(Some(match (m.class,m.name){
            (MANAGER,"createStructure")=>{
                let mut data=Compound::new();
                data.insert("DataVersion".into(),Tag::Int(self.vm.environment.data_version));
                data.insert("size".into(),Tag::List(vec![Tag::Int(0);3]));
                for key in ["blocks","palette","entities"]{data.insert(key.into(),Tag::List(Vec::new()));}
                self.structure_value(data)?
            }
            (MANAGER,"copy")=>{
                let data=self.native_compound(self.field(first()?,"contents"))?;
                self.structure_value(data)?
            }
            (MANAGER,"loadStructure") if m.descriptor.starts_with("(Ljava/io/")=>{
                let input=first()?;
                let bytes=if m.descriptor.starts_with("(Ljava/io/File;"){
                    self.read_file(&self.file_path(input)?)?
                }else{self.remaining_bytes(input)?};
                let (data,_)=self.decompress_nbt(&bytes,16<<20)?;
                self.structure_value(data)?
            }
            (MANAGER,"saveStructure") if m.descriptor.starts_with("(Ljava/io/")=>{
                let data=self.native_compound(self.field(arg(args,1)?,"contents"))?;
                let bytes=self.compress_nbt(&data)?;
                let output=first()?;
                if m.descriptor.starts_with("(Ljava/io/File;"){
                    self.write_file(&self.file_path(output)?,&bytes)?;
                }else{self.stream_write(output,&bytes)?;}
                Value::Null
            }
            (STRUCTURE,"getEntityCount"|"getPaletteCount")=>{
                let data=self.native_compound(self.field(this,"contents"))?;
                let count=if m.name=="getEntityCount"{data.list("entities").map_or(0,|v|v.len())}
                else{data.list("palettes").map_or_else(||usize::from(data.list("palette").is_some_and(|v|!v.is_empty())),|v|v.len())};
                Value::Int(count as i32)
            }
            _=>return Ok(None)
        }))
    }
}
