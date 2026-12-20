use crate::DisplayTransformation;
use crate::java::arg;
use crate::java::vectors::{COMPONENTS,QUATERNION,VECTOR};
use crate::vm::{Execution,Fault,Member,Result,Value};

pub(super) const TRANSFORMATION:&str="com/mojang/math/Transformation";
pub(crate) const BUKKIT:&str="org/bukkit/util/Transformation";
const PARTS:[(&str,&str,[f64;4]);4]=[
    ("translation",VECTOR,[0.,0.,0.,0.]),
    ("leftRotation",QUATERNION,[0.,0.,0.,1.]),
    ("scale",VECTOR,[1.,1.,1.,0.]),
    ("rightRotation",QUATERNION,[0.,0.,0.,1.]),
];

pub(super) fn native(class:&str)->bool{
    matches!(class,TRANSFORMATION|BUKKIT)
}

fn widen<const N:usize>(values:[f32;N])->[f64;4]{
    let mut wide=[0.;4];
    for (slot,value) in wide.iter_mut().zip(values){*slot=f64::from(value);}
    wide
}

impl Execution<'_>{
    pub(super) fn joml(&mut self,class:&str,components:[f64;4])->Result<Value>{
        let object=self.new_object(class)?;
        let width=if class==QUATERNION{4}else{3};
        for (axis,value) in COMPONENTS.into_iter().zip(components).take(width){
            self.put(object,axis,Value::Float(value as f32))?;
        }
        Ok(object)
    }

    fn rotation_part(&mut self,part:Value)->Result<Value>{
        if !self.vm.heap.class(part)?.ends_with("/AxisAngle4f"){return self.copy_object(part,QUATERNION);}
        let [angle,x,y,z]=["angle","x","y","z"].map(|name|self.field(part,name).number());
        let half=angle?/2.;
        let sin=half.sin();
        self.joml(QUATERNION,[x?*sin,y?*sin,z?*sin,half.cos()])
    }

    fn fill_transformation(&mut self,transformation:Value,parts:&[Value])->Result<()>{
        for (index,(name,class,default)) in PARTS.into_iter().enumerate(){
            let part=match parts.get(index).copied().unwrap_or(Value::Null){
                Value::Null=>self.joml(class,default)?,
                part if class==QUATERNION=>self.rotation_part(part)?,
                part=>self.copy_object(part,class)?,
            };
            self.put(transformation,name,part)?;
        }
        Ok(())
    }

    pub(super) fn identity_transformation(&mut self)->Result<Value>{
        let identity=self.named(TRANSFORMATION,"IDENTITY")?;
        if self.field(identity,"translation")==Value::Null{self.fill_transformation(identity,&[])?;}
        Ok(identity)
    }

    fn components<const N:usize>(&self,part:Value)->Result<[f32;N]>{
        let mut values=[0.;N];
        for (value,axis) in values.iter_mut().zip(COMPONENTS){*value=self.field(part,axis).number()? as f32;}
        Ok(values)
    }

    pub(super) fn display_transformation_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Value>{
        let id=self.id(this)?;
        if m.name=="getTransformation"{
            let transformation=self.new_object(BUKKIT)?;
            let Some(found)=self.server()?.display_transformation(id) else{
                self.fill_transformation(transformation,&[])?;
                return Ok(transformation);
            };
            let parts=[
                self.joml(VECTOR,widen(found.translation))?,
                self.joml(QUATERNION,widen(found.left_rotation))?,
                self.joml(VECTOR,widen(found.scale))?,
                self.joml(QUATERNION,widen(found.right_rotation))?,
            ];
            for ((name,_,_),part) in PARTS.into_iter().zip(parts){self.put(transformation,name,part)?;}
            return Ok(transformation);
        }
        let value=arg(args,0)?;
        if value==Value::Null{return Err(Fault::new("java/lang/IllegalArgumentException","Transformation cannot be null"));}
        let change=DisplayTransformation{
            translation:self.components(self.field(value,"translation"))?,
            left_rotation:self.components(self.field(value,"leftRotation"))?,
            scale:self.components(self.field(value,"scale"))?,
            right_rotation:self.components(self.field(value,"rightRotation"))?,
        };
        self.server_mut()?.set_display_transformation(id,change);
        Ok(Value::Null)
    }

    pub(super) fn transformation_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        Ok(Some(match m.name{
            "<init>" if args.len()==4=>{
                self.fill_transformation(this,args)?;
                Value::Null
            }
            "identity"=>self.identity_transformation()?,
            "translation"|"leftRotation"|"scale"|"rightRotation"=>self.field(this,m.name),
            "getTranslation"|"getLeftRotation"|"getScale"|"getRightRotation"=>{
                let name=m.name[3..].to_owned();
                let name=name[..1].to_ascii_lowercase()+&name[1..];
                let class=PARTS.iter().find(|part|part.0==name).map_or(VECTOR,|part|part.1);
                self.copy_object(self.field(this,&name),class)?
            }
            "equals"=>{
                let other=arg(args,0)?;
                if other==Value::Null||self.vm.heap.class(other)?!=self.vm.heap.class(this)?{return Ok(Some(false.into()));}
                let mut same=true;
                for (name,_,_) in PARTS{
                    same&=self.virtual_call(self.field(this,name),"equals","(Ljava/lang/Object;)Z",&[self.field(other,name)])?.truth();
                }
                same.into()
            }
            "hashCode" if self.vm.heap.class(this)?==BUKKIT=>{
                let mut hash=5i32;
                for (name,_,_) in PARTS{
                    let part=self.virtual_call(self.field(this,name),"hashCode","()I",&[])?.int()?;
                    hash=hash.wrapping_mul(11).wrapping_add(part);
                }
                Value::Int(hash)
            }
            "toString" if self.vm.heap.class(this)?==BUKKIT=>{
                let mut text=String::from("Transformation{");
                for (index,(name,_,_)) in PARTS.into_iter().enumerate(){
                    let part=self.virtual_call(self.field(this,name),"toString","()Ljava/lang/String;",&[])?;
                    if index>0{text.push_str(", ");}
                    text.push_str(&format!("{name}={}",self.text(part)?));
                }
                text.push('}');
                self.string(text)?
            }
            _=>return Ok(None),
        }))
    }
}
