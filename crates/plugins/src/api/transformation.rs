use crate::java::arg;
use crate::java::vectors::{QUATERNION,VECTOR};
use crate::vm::{Execution,Member,Result,Value};

pub(super) const TRANSFORMATION:&str="com/mojang/math/Transformation";
const PARTS:[(&str,&str,[f64;4]);4]=[
    ("translation",VECTOR,[0.,0.,0.,0.]),
    ("leftRotation",QUATERNION,[0.,0.,0.,1.]),
    ("scale",VECTOR,[1.,1.,1.,0.]),
    ("rightRotation",QUATERNION,[0.,0.,0.,1.]),
];

impl Execution<'_>{
    pub(super) fn joml(&mut self,class:&str,components:[f64;4])->Result<Value>{
        let object=self.new_object(class)?;
        let width=if class==QUATERNION{4}else{3};
        for (axis,value) in ["x","y","z","w"].into_iter().zip(components).take(width){
            self.put(object,axis,Value::Float(value as f32))?;
        }
        Ok(object)
    }

    fn fill_transformation(&mut self,transformation:Value,parts:&[Value])->Result<()>{
        for (index,(name,class,default)) in PARTS.into_iter().enumerate(){
            let part=match parts.get(index).copied().unwrap_or(Value::Null){
                Value::Null=>self.joml(class,default)?,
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
                if other==Value::Null||self.vm.heap.class(other)?!=TRANSFORMATION{return Ok(Some(false.into()));}
                let mut same=true;
                for (name,_,_) in PARTS{
                    same&=self.virtual_call(self.field(this,name),"equals","(Ljava/lang/Object;)Z",&[self.field(other,name)])?.truth();
                }
                same.into()
            }
            _=>return Ok(None),
        }))
    }
}
