use super::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

fn invalid() -> Fault {
    Fault::new("java/lang/IndexOutOfBoundsException", "bit index out of bounds")
}

impl Execution<'_> {
    pub(super) fn bit_set(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int,Null};
        let first = || arg(args,0)?.int();
        if m.name == "<init>" {
            let n = args.first().copied().unwrap_or(Int(64)).int()? as usize;
            if n > 1 << 25 { return Err(invalid()); }
            let len = n.div_ceil(64) * 8;
            self.vm.heap.reserve(len)?;
            self.object_mut(this)?.data = Data::Bytes(vec![0;len]);
            return Ok(Some(Null));
        }
        if m.name=="valueOf"&&m.descriptor.starts_with("([B"){
            let bytes=self.bytes(arg(args,0)?)?;
            let mut bytes=bytes.to_vec();
            if bytes.len()>1<<22{return Err(invalid());}
            bytes.resize(bytes.len().div_ceil(8)*8,0);
            return self.allocate(m.class,Data::Bytes(bytes)).map(Some);
        }
        let bytes = self.bytes(this)?;
        let size = bytes.len() * 8;
        let get = |idx:usize| bytes.get(idx/8).is_some_and(|b| b & (1 << (idx%8)) != 0);
        let value = match m.name {
            "and"|"or"|"xor"|"andNot"|"intersects"=>{
                let rhs=self.bytes(arg(args,0)?)?;
                if m.name=="intersects"{return Ok(Some(bytes.iter().zip(rhs).any(|(a,b)|a&b!=0).into()))}
                let lhs=bytes.len();
                let len=if matches!(m.name,"or"|"xor"){lhs.max(rhs.len())}else{lhs};
                let rhs=rhs.to_vec();
                self.charge(len/4)?;
                self.vm.heap.reserve(len-lhs)?;
                let Data::Bytes(data)=&mut self.object_mut(this)?.data else{return Err(invalid())};
                data.resize(len,0);
                for (n,a) in data.iter_mut().enumerate(){
                    let b=rhs.get(n).copied().unwrap_or_default();
                    match m.name{
                        "and"=>*a&=b,
                        "or"=>*a|=b,
                        "xor"=>*a^=b,
                        _=>*a&=!b,
                    }
                }
                Null
            }
            "toByteArray"|"toLongArray"=>{
                let end=bytes.iter().rposition(|byte|*byte!=0).map_or(0,|n|n+1);
                if m.name=="toByteArray"{self.allocate("[B",Data::Bytes(bytes[..end].to_vec()))?}
                else{
                    let longs=bytes[..end].chunks(8).map(|part|{
                        let mut word=[0;8];
                        word[..part.len()].copy_from_slice(part);
                        Value::Long(i64::from_le_bytes(word))
                    }).collect();
                    self.allocate("[J",Data::Values(longs))?
                }
            }
            "isEmpty" => bytes.iter().all(|&b| b == 0).into(),
            "size" => Int(size as i32),
            "length" => Int(bytes.iter().rposition(|b| *b != 0).map_or(0,|i| ((i+1)*8 - bytes[i].leading_zeros() as usize) as i32)),
            "cardinality" => Int(bytes.iter().map(|b| b.count_ones() as i32).sum()),
            "get" if args.len() == 1 => get(usize::try_from(first()?).map_err(|_| invalid())?).into(),
            "previousSetBit"|"previousClearBit"=>{
                let from=first()?;
                if from< -1{return Err(invalid())}
                let set=m.name=="previousSetBit";
                if from== -1 || (!set&&from as usize>=size){Int(from)}
                else{
                    let end=(from as usize+1).min(size);
                    let bit=(0..end).rev().find(|&i|get(i)==set);
                    self.charge(end.saturating_sub(bit.unwrap_or(0))/32)?;
                    Int(bit.map_or(-1,|v|v as i32))
                }
            }
            "nextSetBit" | "nextClearBit" => {
                let from = usize::try_from(first()?).map_err(|_| invalid())?;
                let set = m.name == "nextSetBit";
                let next = (from..size).find(|&i| get(i) == set);
                self.charge(next.unwrap_or(size).saturating_sub(from) / 32)?;
                Int(next.map_or_else(|| if set { -1 } else { size.max(from) as i32 },|i|i as i32))
            }
            "clear" | "set" | "flip" => {
                let start = if args.is_empty() { 0 } else { first()? as usize };
                let end = if args.is_empty() { size } else if m.descriptor.starts_with("(II") { arg(args,1)?.int()? as usize }
                    else { start.checked_add(1).ok_or_else(invalid)? };
                if start > end || end > 1 << 25 { return Err(invalid()); }
                let set = m.name == "set" && (!m.descriptor.contains('Z') || args.last().is_some_and(|v| v.truth()));
                let len = end.div_ceil(64)*8;
                let old_len = bytes.len();
                let grow = len > old_len && (set || m.name == "flip");
                self.charge(end-start)?;
                if grow { self.vm.heap.reserve(len-old_len)?; }
                let Data::Bytes(data) = &mut self.object_mut(this)?.data else { return Err(invalid()); };
                if grow { data.resize(len,0); }
                for i in start..end.min(data.len()*8) {
                    let flag = 1 << (i%8);
                    if m.name == "flip" { data[i/8] ^= flag; }
                    else if set { data[i/8] |= flag; }
                    else { data[i/8] &= !flag; }
                }
                Null
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }
}
