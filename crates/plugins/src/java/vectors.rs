use crate::vm::{Execution,Fault,Member,Result,Value};

pub(crate) const VECTOR:&str="org/joml/Vector3f";
pub(crate) const QUATERNION:&str="org/joml/Quaternionf";
pub(super) const DOUBLE_VECTOR:&str="org/joml/Vector3d";
pub(super) const COMPONENTS:[&str;4]=["x","y","z","w"];

pub(super) fn native(name:&str)->bool{
    matches!(name.strip_suffix('c').unwrap_or(name),VECTOR|QUATERNION|DOUBLE_VECTOR)
}

fn width(class:&str)->usize{
    if class.starts_with(QUATERNION){4}else{3}
}

impl Execution<'_>{
    fn component_key(&self,obj:Value,axis:&str)->String{
        if self.vm.heap.class(obj).ok()==Some(DOUBLE_VECTOR){format!("{DOUBLE_VECTOR}.{axis}")}else{axis.to_owned()}
    }

    fn vector_values(&self,obj:Value,n:usize)->Result<[f64;4]>{
        self.object(obj)?;
        let mut result=[0.;4];
        for (i,&axis) in COMPONENTS[..n].iter().enumerate(){result[i]=self.field(obj,&self.component_key(obj,axis)).number()?;}
        Ok(result)
    }

    fn vector_input(&self,args:&[Value],n:usize)->Result<[f64;4]>{
        match args{
            []=>Ok([0.,0.,0.,1.]),
            [Value::Float(value)]=>Ok([f64::from(*value);4]),
            [Value::Double(value)]=>Ok([*value;4]),
            [v] if matches!(self.vm.heap.class(*v).ok(),Some("[F"|"[D"))=>{
                let data=self.vm.heap.values(*v)?;
                let values=data.get(..n).ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException","short vector"))?;
                self.vector_input(values,n)
            }
            [v]=>self.vector_values(*v,n),
            values if values.len()==n=>{
                let mut result=[0.;4];
                for (out,&v) in result.iter_mut().zip(values){*out=v.number()?;}
                Ok(result)
            }
            _=>Err(Fault::invalid("invalid vector components")),
        }
    }

    pub(super) fn vector_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let class=self.vm.heap.class(this)?;
        let n=width(class);
        let double=class==DOUBLE_VECTOR;
        let component=|v:f64|if double{Value::Double(v)}else{Value::Float(v as f32)};
        let result=match m.name{
            "x"|"y"|"z"|"w" if args.is_empty()=>self.field(this,&self.component_key(this,m.name)),
            "get" if matches!(args,[Value::Int(_)])=>{
                let key=COMPONENTS[..n].get(args[0].int()? as usize).ok_or_else(||Fault::new("java/lang/IllegalArgumentException","bad component index"))?;
                self.field(this,&self.component_key(this,key))
            }
            "equals" if args.len()==1=>{
                if self.vm.heap.class(args[0]).ok()!=Some(class){return Ok(Some(false.into()));}
                let a=self.vector_values(this,n)?;
                let b=self.vector_values(args[0],n)?;
                a.iter().zip(b).all(|(a,b)|a.to_bits()==b.to_bits()).into()
            }
            "hashCode"=>{
                let data=self.vector_values(this,n)?;
                Value::Int(data[..n].iter().fold(1i32,|hash,v|hash.wrapping_mul(31).wrapping_add(if double{(v.to_bits()^(v.to_bits()>>32)) as i32}else{(*v as f32).to_bits() as i32})))
            }
            "length"|"lengthSquared"|"dot"|"distance"|"distanceSquared"=>{
                let a=self.vector_values(this,n)?;
                let b=self.vector_input(args,n)?;
                let mut result=0.;
                for i in 0..n{
                    result+=match m.name{
                        "dot"=>a[i]*b[i],
                        "distance"|"distanceSquared"=>(a[i]-b[i]).powi(2),
                        _=>a[i]*a[i],
                    };
                }
                component(if matches!(m.name,"length"|"distance"){result.sqrt()}else{result})
            }
            "<init>"|"set"|"zero"|"identity"|"add"|"sub"|"mul"|"div"|"normalize"|"negate"|"absolute"=>{
                let (args,dest)=if !matches!(m.name,"<init>"|"set")&&let Some((&dest,params))=args.split_last()
                    && self.vm.heap.class(dest).ok()==Some(class)&&(args.len()>1||matches!(m.name,"normalize"|"negate"|"absolute")){
                    (params,dest)
                }else{(args,this)};
                let b=self.vector_input(args,n)?;
                let data=match m.name{
                    "<init>"|"set"|"identity"=>b,
                    "zero"=>[0.;4],
                    _=>{
                        let a=self.vector_values(this,n)?;
                        let length=if m.name=="normalize"{a[..n].iter().map(|v|v*v).sum::<f64>().sqrt()}else{1.};
                        if m.name=="mul"&&n==4&&args.len()==1&&matches!(args[0],Value::Ref(_)){
                            let [x,y,z,w]=a;
                            let [i,j,k,r]=b;
                            [w*i+x*r+y*k-z*j,w*j-x*k+y*r+z*i,w*k+x*j-y*i+z*r,w*r-x*i-y*j-z*k]
                        }else{
                            std::array::from_fn(|i|match m.name{
                                "add"=>a[i]+b[i],
                                "sub"=>a[i]-b[i],
                                "mul"=>a[i]*b[i],
                                "div"=>a[i]/b[i],
                                "negate"=>-a[i],
                                "absolute"=>a[i].abs(),
                                _=>a[i]/length*if args.is_empty(){1.}else{b[0]},
                            })
                        }
                    }
                };
                for (&key,num) in COMPONENTS[..n].iter().zip(data){self.put(dest,&self.component_key(dest,key),component(num))?;}
                if m.name=="<init>"{Value::Null}else{dest}
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
