use std::borrow::Cow;
use std::io::{Cursor, Write};

use calcite_archive::zip::ZipArchive;
use ristretto_classfile::{Constant, ConstantPool, byte_reader::ByteReader};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

use crate::archive::MAX_ENTRY;
use super::io::MAX_TRANSFER;
use crate::vm::{Execution, Fault, Result, Value};

const SERVICES:&str="META-INF/services/";
const VERSIONS:&str="META-INF/versions/";
const MAX_UNPACKED:usize=128<<20;

struct Rule {
    path:String,
    destination:String,
    package:String,
    replacement:String,
}

use super::jars::zip_error;

struct Relocation(Vec<Rule>);

impl Relocation {
    fn prefix<'a>(&'a self,text:&str)->Option<(&'a str,usize)>{
        for rule in &self.0{
            for (prefix,replacement,sep) in [(&rule.path,&rule.destination,'/'),(&rule.package,&rule.replacement,'.')] {
                if let Some(rest)=text.strip_prefix(prefix)
                    && (rest.is_empty()||rest.starts_with(sep)||rest.starts_with(';')) {
                    return Some((replacement,prefix.len()));
                }
            }
        }
        None
    }

    fn entry<'a>(&self,text:&'a str)->Cow<'a,str>{
        let plain=if let Some(rest)=text.strip_prefix(VERSIONS)
            &&let Some((version,name))=rest.split_once('/')
            &&version.parse::<u16>().is_ok(){ name }
            else {text.strip_prefix(SERVICES).unwrap_or(text)};
        if let Some((replacement,n))=self.prefix(plain){
            return Cow::Owned(format!("{}{}{}",&text[..text.len()-plain.len()],replacement,&plain[n..]));
        }
        Cow::Borrowed(text)
    }

    fn symbol<'a>(&self,text:&'a str)->Cow<'a,str>{
        if let Some((replacement,n))=self.prefix(text){
            return Cow::Owned(format!("{}{}",replacement,&text[n..]));
        }
        let mut out=String::new();
        let mut last=0;
        for (i,_) in text.match_indices('L'){
            if i>=last && (i==0||b"[();<>:+-^BCDFIJSZ".contains(&text.as_bytes()[i-1]))
                &&let Some((replacement,n))=self.prefix(&text[i+1..]){
                out.push_str(&text[last..=i]);
                out.push_str(replacement);
                last=i+1+n;
            }
        }
        if last==0{return Cow::Borrowed(text);}
        out.push_str(&text[last..]);
        Cow::Owned(out)
    }

    fn class(&self,bytes:&[u8])->Result<Vec<u8>>{
        if bytes.len()<10||!bytes.starts_with(&0xcafebabeu32.to_be_bytes()){return Err(zip_error("invalid class header"));}
        let mut reader=ByteReader::new(&bytes[8..]);
        let mut pool=ConstantPool::from_bytes(&mut reader)?;
        let mut size=bytes.len();
        for index in 1..=pool.len() as u16{
            if let Some(Constant::Utf8(original))=pool.get(index)
                &&let Some(text)=original.as_str()
                &&let Cow::Owned(changed)=self.symbol(text){
                    size=size-text.len()+changed.len();
                    if size>MAX_ENTRY || changed.len()>u16::MAX as usize{return Err(zip_error("relocated class is too large"));}
                    pool.set(index,Constant::utf8(changed))?;
            }
        }
        let mut out=Vec::with_capacity(size);
        out.extend_from_slice(&bytes[..8]);
        pool.to_bytes(&mut out)?;
        out.extend_from_slice(reader.remaining_slice());
        Ok(out)
    }

    fn providers(&self,bytes:&[u8])->Result<Vec<u8>>{
        let source=std::str::from_utf8(bytes).map_err(zip_error)?;
        let mut result=String::new();
        for line in source.lines(){
            let name=line.split('#').next().unwrap_or_default().trim();
            if name.is_empty(){continue;}
            result.push_str(&self.entry(name));
            result.push('\n');
            if result.len()>MAX_ENTRY{return Err(zip_error("too many service providers"));}
        }
        Ok(result.into_bytes())
    }

    fn rewrite(&self,archive:ZipArchive,mut charge:impl FnMut(usize)->Result<()>)->Result<Vec<u8>>{
        let mut writer=ZipWriter::new(Cursor::new(Vec::new()));
        let options=SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).compression_level(Some(1));
        let mut remaining=MAX_UNPACKED;
        for entry in archive.entries(){
            let path=&entry.name;
            if entry.is_directory()||path.starts_with("META-INF/")&&[".SF",".RSA",".DSA",".EC"].iter().any(|s|path.ends_with(s)){continue;}
            let bytes=archive.read_limited(entry,remaining.min(MAX_ENTRY)).map_err(zip_error)?;
            charge(24+bytes.len()/4+bytes.len()*self.0.len()/128)?;
            let destination=self.entry(path);
            let data=if path.ends_with(".class"){self.class(&bytes)?}
                else if path.starts_with(SERVICES){self.providers(&bytes)?}
                else{bytes};
            remaining=remaining.checked_sub(data.len()+destination.len()+96).ok_or_else(||zip_error("library size exceeds limit"))?;
            writer.start_file(destination.as_ref(),options).map_err(zip_error)?;
            writer.write_all(&data)?;
            if writer.get_ref().is_some_and(|cursor|cursor.position()>MAX_TRANSFER as u64){return Err(zip_error("relocated library exceeds transfer limit"));}
        }
        let output=writer.finish().map_err(zip_error)?.into_inner();
        if output.len()>MAX_TRANSFER{return Err(zip_error("relocated library exceeds transfer limit"));}
        Ok(output)
    }
}

impl Execution<'_>{
    pub(crate) fn relocate_jar(&mut self,class:&str,this:Value)->Result<bool>{
        let base=class.trim_end_matches("JarRelocator");
        let remapper=self.field(this,&format!("{class}.remapper"));
        let rules=self.field(remapper,&format!("{base}RelocatingRemapper.rules"));
        if rules==Value::Null{return Ok(false);}
        let values=self.vm.heap.values(rules)?;
        if values.len()>128{return Err(zip_error("too many package rules"));}
        let mut mapped=Vec::new();
        for &value in values.iter(){
            let field=|name:&str|self.field(value,&format!("{base}Relocation.{name}"));
            for key in ["includes","excludes"]{
                let list=field(key);
                if list!=Value::Null&&!self.vm.heap.values(list)?.is_empty(){return Ok(false);}
            }
            let path=self.text(field("pathPattern"))?.trim_end_matches(['/','.']).to_owned();
            let destination=self.text(field("relocatedPathPattern"))?.trim_end_matches(['/','.']).to_owned();
            if path.is_empty()||destination.len()>512||destination.len()>path.len()*32{return Err(zip_error("invalid package relocation"));}
            mapped.push(Rule{package:path.replace('/',"."),replacement:destination.replace('/',"."),path,destination});
        }
        let used=self.field(this,&format!("{class}.used"));
        if self.virtual_call(used,"getAndSet","(Z)Z",&[true.into()])?.truth(){return Err(Fault::new("java/lang/IllegalStateException","relocator already used"));}
        let input=self.file_path(self.field(this,&format!("{class}.input")))?;
        let output=self.file_path(self.field(this,&format!("{class}.output")))?;
        let archive=ZipArchive::from_bytes(self.read_file(&input)?).map_err(zip_error)?;
        let relocated=Relocation(mapped).rewrite(archive,|amount|self.charge(amount))?;
        self.write_file(&output,&relocated)?;
        Ok(true)
    }
}
