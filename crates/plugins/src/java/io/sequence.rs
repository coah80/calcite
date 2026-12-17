use super::{MAX_FILE,arg};
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const SEQUENCE:&str="java/io/SequenceInputStream";

impl Execution<'_>{
    fn advance_sequence(&mut self,stream:Value)->Result<()>{
        let active=self.field(stream,"active");
        if active!=Value::Null{self.virtual_call(active,"close","()V",&[])?;}
        let sources=self.field(stream,"sources");
        let next=if self.virtual_call(sources,"hasMoreElements","()Z",&[])?.truth(){
            let value=self.virtual_call(sources,"nextElement","()Ljava/lang/Object;",&[])?;
            if value==Value::Null{return Err(Fault::null());}
            value
        }else{Value::Null};
        self.put(stream,"active",next)
    }

    pub(super) fn sequence_bytes(&mut self,stream:Value)->Result<Vec<u8>>{
        let mut bytes=Vec::new();
        while self.field(stream,"active")!=Value::Null{
            self.charge(8)?;
            let first=self.field(stream,"active");
            let value=self.virtual_call(first,"readAllBytes","()[B",&[])?;
            let part=self.bytes(value)?;
            if bytes.len()+part.len()>MAX_FILE{return Err(Fault::new("java/io/IOException","input exceeds 16 MiB"));}
            bytes.extend_from_slice(part);
            self.advance_sequence(stream)?;
        }
        Ok(bytes)
    }

    pub(super) fn sequence_io(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Long,Null};
        let result=match m.name{
            "<init>"=>{
                let sources=if args.len()==2{self.enumeration(args.to_vec())?}else{arg(args,0)?};
                self.put(this,"sources",sources)?;
                self.advance_sequence(this)?;
                Null
            }
            "close"=>{
                while self.field(this,"active")!=Null{
                    self.charge(8)?;
                    self.advance_sequence(this)?;
                }
                Null
            }
            "available"=>{
                let active=self.field(this,"active");
                if active==Null{Int(0)}else{self.virtual_call(active,"available","()I",&[])?}
            }
            "read"=>loop{
                let active=self.field(this,"active");
                if active==Null{break Int(-1);}
                let n=self.virtual_call(active,"read",m.descriptor,args)?.int()?;
                if n>=0{break Int(n);}
                self.advance_sequence(this)?;
            },
            "skip"=>{
                let limit=arg(args,0)?.long()?.max(0);
                let mut skipped=0;
                while skipped<limit&&self.field(this,"active")!=Null{
                    let active=self.field(this,"active");
                    let n=self.virtual_call(active,"skip","(J)J",&[Long(limit-skipped)])?.long()?;
                    if n>0{skipped+=n.min(limit-skipped);}
                    else if self.virtual_call(active,"read","()I",&[])?.int()?<0{self.advance_sequence(this)?;}
                    else{skipped+=1;}
                }
                Long(skipped)
            }
            "readAllBytes"=>{
                let data=self.sequence_bytes(this)?;
                self.allocate("[B",Data::Bytes(data))?
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
