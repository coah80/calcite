use crate::vm::{Execution,Fault,Member,Result,Value};

pub(crate) const VECTOR:&str="org/joml/Vector3f";
pub(crate) const QUATERNION:&str="org/joml/Quaternionf";
pub(crate) const DOUBLE_VECTOR:&str="org/joml/Vector3d";
pub(crate) const COMPONENTS:[&str;4]=["x","y","z","w"];

pub(super) fn native(name:&str)->bool{
    matches!(name.strip_suffix('c').unwrap_or(name),VECTOR|QUATERNION|DOUBLE_VECTOR)
}

fn quaternion_product([x,y,z,w]:[f64;4],[i,j,k,r]:[f64;4])->[f64;4]{
    [w*i+x*r+y*k-z*j,w*j-x*k+y*r+z*i,w*k+x*j-y*i+z*r,w*r-x*i-y*j-z*k]
}

fn width(class:&str)->usize{
    if class==QUATERNION{4}else{3}
}

fn component_key(double:bool,axis:&str)->String{
    if double{format!("{DOUBLE_VECTOR}.{axis}")}else{axis.to_owned()}
}

impl Execution<'_>{
    fn joml_base(&mut self,value:Value)->Result<Option<&'static str>>{
        let class=self.vm.heap.class(value)?;
        let bases=[VECTOR,QUATERNION,DOUBLE_VECTOR];
        if let Some(base)=bases.into_iter().find(|&base|class.strip_suffix('c').unwrap_or(class)==base){return Ok(Some(base));}
        let class=class.to_owned();
        let owner=self.object(value)?.owner;
        for base in bases{if self.vm.classes.is_a(owner,&class,base)?{return Ok(Some(base));}}
        Ok(None)
    }

    fn vector_values(&self,obj:Value,n:usize,double:bool)->Result<[f64;4]>{
        self.object(obj)?;
        let mut result=[0.;4];
        for (i,&axis) in COMPONENTS[..n].iter().enumerate(){result[i]=self.field(obj,&component_key(double,axis)).number()?;}
        Ok(result)
    }

    fn vector_input(&mut self,args:&[Value],n:usize)->Result<[f64;4]>{
        match args{
            []=>Ok([0.,0.,0.,1.]),
            [Value::Float(value)]=>Ok([f64::from(*value);4]),
            [Value::Double(value)]=>Ok([*value;4]),
            [v] if matches!(self.vm.heap.class(*v).ok(),Some("[F"|"[D"))=>{
                let values=self.vm.heap.values(*v)?.get(..n).ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException","short vector"))?.to_vec();
                self.vector_input(&values,n)
            }
            [v]=>{
                let double=self.joml_base(*v)?==Some(DOUBLE_VECTOR);
                self.vector_values(*v,n,double)
            }
            values if values.len()==n=>{
                let mut result=[0.;4];
                for (out,&v) in result.iter_mut().zip(values){*out=v.number()?;}
                Ok(result)
            }
            _=>Err(Fault::invalid("invalid vector components")),
        }
    }

    pub(super) fn vector_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let Some(base)=self.joml_base(this)? else{return Ok(None)};
        let class=self.vm.heap.class(this)?;
        let n=width(base);
        let double=base==DOUBLE_VECTOR;
        let component=|v:f64|if double{Value::Double(v)}else{Value::Float(v as f32)};
        let result=match m.name{
            "x"|"y"|"z"|"w" if args.is_empty()=>self.field(this,&component_key(double,m.name)),
            "get" if matches!(args,[Value::Int(_)])=>{
                let key=COMPONENTS[..n].get(args[0].int()? as usize).ok_or_else(||Fault::new("java/lang/IllegalArgumentException","bad component index"))?;
                self.field(this,&component_key(double,key))
            }
            "equals" if args.len()==1=>{
                if self.vm.heap.class(args[0]).ok()!=Some(class){return Ok(Some(false.into()));}
                let a=self.vector_values(this,n,double)?;
                let b=self.vector_values(args[0],n,double)?;
                a.iter().zip(b).all(|(a,b)|a.to_bits()==b.to_bits()).into()
            }
            "hashCode"=>{
                let data=self.vector_values(this,n,double)?;
                Value::Int(data[..n].iter().fold(1i32,|hash,v|hash.wrapping_mul(31).wrapping_add(if double{(v.to_bits()^(v.to_bits()>>32)) as i32}else{(*v as f32).to_bits() as i32})))
            }
            "length"|"lengthSquared"|"dot"|"distance"|"distanceSquared"=>{
                let a=self.vector_values(this,n,double)?;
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
            "transform" if base == QUATERNION && m.result() == "Lorg/joml/Vector3f;" => {
                let (source, dest) = match args {
                    [vector] => (args, *vector),
                    [_, dest] | [_, _, _, dest] => (&args[..args.len()-1], *dest),
                    [_, _, _] => (args, self.new_object(VECTOR)?),
                    _ => return Ok(None),
                };
                let q @ [x, y, z, w] = self.vector_values(this, 4, false)?;
                let scale = x*x + y*y + z*z + w*w;
                let product = quaternion_product(q, self.vector_input(source, 3)?);
                let rotated = quaternion_product(product, [-x, -y, -z, w]);
                self.object(dest)?;
                for (&axis, value) in COMPONENTS[..3].iter().zip(rotated) {
                    self.put(dest, axis, component(value / scale))?;
                }
                dest
            }
            "conjugate" if base==QUATERNION=>{
                let dest=args.first().copied().unwrap_or(this);
                let [x,y,z,w]=self.vector_values(this,4,false)?;
                for (key,num) in COMPONENTS.into_iter().zip([-x,-y,-z,w]){self.put(dest,key,component(num))?;}
                dest
            }
            "rotationZYX"|"rotateZYX"|"setAngleAxis" if n==4=>{
                let (rotation,dest)=if m.name=="setAngleAxis"{
                    let [angle,x,y,z]=self.vector_input(args,4)?;
                    let (s,c)=(angle*0.5).sin_cos();
                    ([x*s,y*s,z*s,c],this)
                }else{
                    let [z,y,x,rest @ ..]=args else{return Err(Fault::missing(&m));};
                    let (sz,cz)=(z.number()?*0.5).sin_cos();
                    let (sy,cy)=(y.number()?*0.5).sin_cos();
                    let (sx,cx)=(x.number()?*0.5).sin_cos();
                    let rotation=[cz*cy*sx-sz*sy*cx,cz*sy*cx+sz*cy*sx,sz*cy*cx-cz*sy*sx,cz*cy*cx+sz*sy*sx];
                    if m.name=="rotateZYX"{
                        (quaternion_product(self.vector_values(this,4,false)?,rotation),rest.first().copied().unwrap_or(this))
                    }else{(rotation,this)}
                };
                for (key,num) in COMPONENTS.into_iter().zip(rotation){self.put(dest,key,component(num))?;}
                dest
            }
            "<init>"|"set"|"zero"|"identity"|"add"|"sub"|"mul"|"div"|"min"|"max"|"normalize"|"negate"|"absolute"=>{
                let (args,dest)=if !matches!(m.name,"<init>"|"set")&&let Some((&dest,params))=args.split_last()
                    && self.vm.heap.class(dest).ok()==Some(class)&&(args.len()>1||matches!(m.name,"normalize"|"negate"|"absolute")){
                    (params,dest)
                }else{(args,this)};
                let b=self.vector_input(args,n)?;
                let data=match m.name{
                    "<init>"|"set"|"identity"=>b,
                    "zero"=>[0.;4],
                    _=>{
                        let a=self.vector_values(this,n,double)?;
                        let length=if m.name=="normalize"{a[..n].iter().map(|v|v*v).sum::<f64>().sqrt()}else{1.};
                        if m.name=="mul"&&n==4&&args.len()==1&&matches!(args[0],Value::Ref(_)){
                            quaternion_product(a,b)
                        }else{
                            std::array::from_fn(|i|match m.name{
                                "add"=>a[i]+b[i],
                                "sub"=>a[i]-b[i],
                                "mul"=>a[i]*b[i],
                                "div"=>a[i]/b[i],
                                "min"=>if a[i]<b[i]{a[i]}else{b[i]},
                                "max"=>if a[i]>b[i]{a[i]}else{b[i]},
                                "negate"=>-a[i],
                                "absolute"=>a[i].abs(),
                                _=>a[i]/length*if args.is_empty(){1.}else{b[0]},
                            })
                        }
                    }
                };
                for (&key,num) in COMPONENTS[..n].iter().zip(data){self.put(dest,&component_key(double,key),component(num))?;}
                if m.name=="<init>"{Value::Null}else{dest}
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
