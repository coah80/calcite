use sha1::{Digest,Sha1};

use super::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const SPLIT:&str="java/util/SplittableRandom";
pub(super) const RANDOM_ALGORITHMS:[&str;4]=["SHA1PRNG","NativePRNG","NativePRNGNonBlocking","Windows-PRNG"];
pub(super) const RANDOM:&str="java/security/SecureRandom";

pub(super) fn rng_error(_:getrandom::Error)->Fault{Fault::new("java/security/ProviderException","system randomness unavailable")}

#[derive(Debug,Clone,Copy,Default)]
pub(crate) struct Sha1Prng{
    state:Option<[u8;20]>,
    buffer:[u8;20],
    remaining:usize,
}

impl Sha1Prng{
    fn seed(&mut self,bytes:&[u8]){
        let mut digest=Sha1::new();
        if let Some(state)=self.state{digest.update(state)}
        self.state=Some(digest.chain_update(bytes).finalize().into());
        self.remaining=0;
    }

    fn fill(&mut self,mut target:&mut [u8])->Result<()>{
        if self.state.is_none(){
            let mut seed=[0;20];
            getrandom::fill(&mut seed).map_err(rng_error)?;
            self.seed(&seed);
        }
        let state=self.state.as_mut().ok_or_else(Fault::null)?;
        while !target.is_empty(){
            if self.remaining==0{
                self.buffer=Sha1::digest(&state[..]).into();
                let old=*state;
                let mut carry=1i16;
                for (slot,byte) in state.iter_mut().zip(self.buffer){
                    let sum=i16::from(*slot as i8)+i16::from(byte as i8)+carry;
                    *slot=sum as u8;
                    carry=sum>>8;
                }
                if *state==old{state[0]=state[0].wrapping_add(1);}
                self.remaining=self.buffer.len();
            }
            let count=target.len().min(self.remaining);
            let offset=self.buffer.len()-self.remaining;
            target[..count].copy_from_slice(&self.buffer[offset..offset+count]);
            self.remaining-=count;
            target=&mut target[count..];
        }
        Ok(())
    }
}

fn mix_int(seed:i64)->i32{
    let mut z=seed as u64;
    z=(z^(z>>33)).wrapping_mul(0x62a9d9ed799705f5);
    z=(z^(z>>28)).wrapping_mul(0xcb24d0a5c88c35b3);
    (z>>32) as i32
}

fn mix_gamma(seed:i64)->i64{
    let mut z=seed as u64;
    z=(z^(z>>33)).wrapping_mul(0xff51afd7ed558ccd);
    z=(z^(z>>33)).wrapping_mul(0xc4ceb9fe1a85ec53);
    z=(z^(z>>33))|1;
    if (z^(z>>1)).count_ones()<24{z^=0xaaaaaaaaaaaaaaaa;}
    z as i64
}

pub(super) fn bounded_long(args:&[Value],mut next:impl FnMut()->Result<i64>)->Result<i64>{
    let mut sample=next()?;
    let Some(end)=args.last()else{return Ok(sample)};
    let end=end.long()?;
    let start=if args.len()==2{args[0].long()?}else{0};
    if start>=end{return Err(Fault::new("java/lang/IllegalArgumentException","invalid random bound"));}
    let width=end.wrapping_sub(start);
    if width>0{
        let mask=width-1;
        if width&mask==0{sample=(sample&mask)+start;}
        else{
            let mut u=(sample as u64>>1) as i64;
            while (u-u%width).wrapping_add(mask)<0{u=(next()? as u64>>1) as i64;}
            sample=start+u%width;
        }
    }else{
        while sample<start||sample>=end{sample=next()?;}
    }
    Ok(sample)
}

impl Execution<'_>{
    fn split_seed(&mut self,rng:Value)->Result<i64>{
        let seed=self.field(rng,"seed").long()?.wrapping_add(self.field(rng,"gamma").long()?);
        self.put(rng,"seed",Value::Long(seed))?;
        Ok(seed)
    }

    pub(super) fn split_random(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use calcite_random::{GOLDEN_RATIO_64,mix_stafford13};
        use Value::{Int,Long,Float,Double,Null};
        let value=match m.name{
            "<init>"=>{
                let seed=if let Some(&v)=args.first(){v.long()?}else{getrandom::u64().map_err(rng_error)? as i64};
                self.put(this,"seed",Long(seed))?;
                self.put(this,"gamma",args.get(1).copied().unwrap_or(Long(GOLDEN_RATIO_64)))?;
                Null
            }
            "split" if args.is_empty()=>{
                let rng=self.new_object(SPLIT)?;
                let seed=mix_stafford13(self.split_seed(this)?);
                let gamma=mix_gamma(self.split_seed(this)?);
                self.put(rng,"seed",Long(seed))?;
                self.put(rng,"gamma",Long(gamma))?;
                rng
            }
            "nextLong"=>Long(bounded_long(args,||self.split_seed(this).map(mix_stafford13))?),
            "nextInt"=>{
                let mut n=mix_int(self.split_seed(this)?);
                if let Some(end)=args.last(){
                    let end=end.int()?;
                    let start=if args.len()==2{args[0].int()?}else{0};
                    if start>=end{return Err(Fault::new("java/lang/IllegalArgumentException","invalid random bound"));}
                    let width=end.wrapping_sub(start);
                    let mask=width.wrapping_sub(1);
                    if width&mask==0{n=(n&mask)+start;}
                    else if width>0{
                        let mut bits=(n as u32>>1) as i32;
                        while (bits-bits%width).wrapping_add(mask)<0{bits=(mix_int(self.split_seed(this)?) as u32>>1) as i32;}
                        n=start+bits%width;
                    }else{
                        while n<start||n>=end{n=mix_int(self.split_seed(this)?);}
                    }
                }
                Int(n)
            }
            "nextDouble" if args.is_empty()=>Double((mix_stafford13(self.split_seed(this)?) as u64>>11) as f64/(1u64<<53) as f64),
            "nextFloat" if args.is_empty()=>Float((mix_int(self.split_seed(this)?) as u32>>8) as f32/(1u32<<24) as f32),
            "nextBoolean"=>(mix_int(self.split_seed(this)?)<0).into(),
            _=>return Ok(None)
        };
        Ok(Some(value))
    }

    pub(super) fn random_fill(&mut self,rng:Value,bytes:&mut [u8])->Result<()>{
        if let Data::Random(generator)=&mut self.object_mut(rng)?.data{
            generator.fill(bytes)
        }else{
            getrandom::fill(bytes).map_err(rng_error)
        }
    }

    pub(super) fn secure_bits(&mut self,rng:Value,bits:u32)->Result<i32>{
        let mut bytes=[0;4];
        self.random_fill(rng,&mut bytes[..bits.div_ceil(8) as usize])?;
        Ok((u32::from_be_bytes(bytes)>>(32-bits)) as i32)
    }

    pub(super) fn secure_random(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let result=match m.name{
            "<init>"|"setSeed"=>{
                if let Data::Random(state)=&self.object(this)?.data && let Some(&seed)=args.first(){
                    let mut generator=**state;
                    match seed{
                        Value::Long(0)=>return Ok(Some(Null)),
                        Value::Long(value)=>generator.seed(&value.to_le_bytes()),
                        value=>generator.seed(self.bytes(value)?),
                    }
                    self.object_mut(this)?.data=Data::Random(Box::new(generator));
                }
                Null
            }
            "getInstance"|"getInstanceStrong"=>{
                let algorithm=if m.name=="getInstance"{self.text(first()?)?}else{"NativePRNG"};
                if algorithm.eq_ignore_ascii_case(RANDOM_ALGORITHMS[0]){
                    self.allocate(RANDOM,Data::Random(Box::default()))?
                }else if RANDOM_ALGORITHMS[1..].iter().any(|s|algorithm.eq_ignore_ascii_case(s)){
                    let algorithm=self.string(algorithm.to_owned())?;
                    let rng=self.new_object(RANDOM)?;
                    self.put(rng,"algorithm",algorithm)?;
                    rng
                }
                else{return Err(Fault::new("java/security/NoSuchAlgorithmException",algorithm))}
            }
            "getAlgorithm" if self.field(this,"algorithm")!=Null=>self.field(this,"algorithm"),
            "getAlgorithm"=>self.string(if matches!(self.object(this)?.data,Data::Random(_)){"SHA1PRNG"}else{"NativePRNG"})?,
            "getSeed"|"generateSeed"|"nextBytes"=>{
                let target=if m.name=="nextBytes"{first()?}else{self.array("[B",&[first()?])?};
                if self.vm.heap.class(target)?!="[B"{return Err(Fault::invalid("expected byte array"))}
                self.charge(self.bytes(target)?.len()/4+8)?;
                let Data::Bytes(mut bytes)=std::mem::take(&mut self.object_mut(target)?.data) else{return Err(Fault::invalid("expected byte array"))};
                let result=if m.name=="nextBytes"{self.random_fill(this,&mut bytes)}else{getrandom::fill(&mut bytes).map_err(rng_error)};
                self.object_mut(target)?.data=Data::Bytes(bytes);
                result?;
                if m.name=="nextBytes"{Null}else{target}
            }
            _=>return self.collections(Member::new("java/util/Random",m.name,m.descriptor),this,args),
        };
        Ok(Some(result))
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn seeded_stream_survives_partial_reads(){
        let mut single=Sha1Prng::default();
        single.seed(b"abc");
        let mut split=single;
        let mut full=[0;128];
        single.fill(&mut full).unwrap();
        assert_eq!(&full[..20],&Sha1::digest(Sha1::digest(b"abc"))[..]);
        let mut parts=[0;128];
        for chunk in parts.chunks_mut(13){
            split.fill(chunk).unwrap();
        }
        assert_eq!(parts,full);
        split.seed(b"second seed");
        single.seed(b"second seed");
        split.fill(&mut parts).unwrap();
        assert_ne!(parts,full);
        single.fill(&mut full).unwrap();
        assert_eq!(parts,full);
    }
}
