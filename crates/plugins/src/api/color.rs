use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const AWT:&str="java/awt/Color";
pub(super) const COLOR:&str="org/bukkit/Color";
pub(super) const DYE:&str="org/bukkit/DyeColor";
const FIELDS:[&str;4]=["ALPHA","RED","GREEN","BLUE"];

fn channel(value:Value)->Result<u8>{
    value.int()?.try_into().map_err(|_|Fault::new("java/lang/IllegalArgumentException","color component must be between 0 and 255"))
}

pub(super) fn decode(name:&str,args:&[Value])->Result<i32>{
    let mut channels=match args{
        [v] if name=="fromARGB"=>return v.int(),
        [v]=>{
            let [extra,r,g,b]=v.int()?.to_be_bytes();
            if extra!=0{return Err(Fault::new("java/lang/IllegalArgumentException","color exceeds 24 bits"));}
            [255,r,g,b]
        }
        [r,g,b]=>[255,channel(*r)?,channel(*g)?,channel(*b)?],
        [a,r,g,b]=>[channel(*a)?,channel(*r)?,channel(*g)?,channel(*b)?],
        _=>return Err(Fault::invalid("invalid color constructor")),
    };
    if name=="fromBGR"{channels.swap(1,3);}
    Ok(i32::from_be_bytes(channels))
}

impl Execution<'_>{
    pub(super) fn color(&mut self,value:i32)->Result<Value>{
        self.boxed(COLOR,Value::Int(value))
    }

    pub(super) fn color_constant(&mut self,class:&str,name:&str)->Result<Value>{
        let name=if class==AWT{name.replace('_',"").to_ascii_uppercase()}else{name.to_owned()};
        let rgb=match name.as_str(){
            "LIGHTGRAY" if class==AWT=>0xc0c0c0,
            "DARKGRAY" if class==AWT=>0x404040,
            "PINK" if class==AWT=>0xffafaf,
            "CYAN" if class==AWT=>0x00ffff,
            "MAGENTA" if class==AWT=>0xff00ff,
            "GREEN" if class==AWT=>0x00ff00,
            "ORANGE" if class==AWT=>0xffc800,
            "SILVER"|"NAVY"|"AQUA"|"MAROON"|"OLIVE"|"LIME"|"TEAL"|"FUCHSIA"|"PURPLE" if class==AWT=>return Err(Fault::new("java/lang/NoSuchFieldError",name)),
            "WHITE"=>0xffffff,"SILVER"=>0xc0c0c0,"GRAY"=>0x808080,"BLACK"=>0x000000,
            "RED"=>0xff0000,"MAROON"=>0x800000,"YELLOW"=>0xffff00,"OLIVE"=>0x808000,
            "LIME"=>0x00ff00,"GREEN"=>0x008000,"AQUA"=>0x00ffff,"TEAL"=>0x008080,
            "BLUE"=>0x0000ff,"NAVY"=>0x000080,"FUCHSIA"=>0xff00ff,"PURPLE"=>0x800080,
            "ORANGE"=>0xffa500,
            _=>return Err(Fault::new("java/lang/NoSuchFieldError",name)),
        };
        let key=(class.to_owned(),name);
        if let Some(&color)=self.vm.heap.constants.get(&key){return Ok(color);}
        let color=self.boxed(class,Value::Int(rgb|!0xffffff))?;
        self.vm.heap.constants.insert(key,color);
        Ok(color)
    }

    fn dye_rgb(&self,value:Value,firework:bool)->Result<i32>{
        let id=self.field(value,"ordinal").int()?;
        if !(0..16).contains(&id){return Err(Fault::invalid("invalid dye index"));}
        Ok((self.vm.environment.dye_color)(id as usize,firework)&0xffffff)
    }

    pub(super) fn deserialize_color(&mut self,map:Value)->Result<Value>{
        let mut components=[255;4];
        for (i,name)in FIELDS.iter().enumerate(){
            let value=self.section_value(map,name);
            if i==0&&value==Value::Null{continue;}
            components[i]=channel(self.field(value,"value"))?;
        }
        self.color(i32::from_be_bytes(components))
    }

    pub(super) fn color_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (AWT,"<init>")=>{
                let packed=match args{
                    [Value::Float(_),..] if matches!(args.len(),3|4)=>{
                        let mut rgba=[1.0f32;4];
                        for (channel,arg) in rgba.iter_mut().zip(args){
                            *channel=arg.float()?;
                            if !(0.0..=1.0).contains(channel){
                                return Err(Fault::new("java/lang/IllegalArgumentException","color component out of range"));
                            }
                        }
                        let components=self.allocate("[F",Data::Values(rgba.map(Value::Float).to_vec()))?;
                        self.put(this,"components",components)?;
                        let [r,g,b,a]=rgba.map(|n|(n*255.0+0.5) as u8);
                        i32::from_be_bytes([a,r,g,b])
                    }
                    [value]=>value.int()?|!0xffffff,
                    [value,alpha]=>value.int()?|if alpha.truth(){0}else{!0xffffff},
                    [r,g,b,a]=>decode("fromARGB",&[*a,*r,*g,*b])?,
                    _=>decode("fromRGB",args)?,
                };
                self.put(this,"value",Value::Int(packed))?;
                Value::Null
            }
            (AWT,"decode")=>{
                let value=crate::java::numbers::decode("java/lang/Integer",self.text(first()?)?)?.int()?;
                self.boxed(AWT,Value::Int(value|!0xffffff))?
            }
            (AWT,"getRGB")=>self.field(this,"value"),
            (AWT,"getRGBColorComponents"|"getRGBComponents"|"getColorComponents"|"getComponents") if args.len()==1=>{
                let count=if m.name.contains("Color"){3}else{4};
                let original=self.field(this,"components");
                let values=if original==Value::Null{
                    let [a,r,g,b]=self.field(this,"value").int()?.to_be_bytes();
                    [r,g,b,a].map(|v|Value::Float(f32::from(v)/255.0))[..count].to_vec()
                }else{self.vm.heap.values(original)?[..count].to_vec()};
                let out=first()?;
                if out==Value::Null{self.allocate("[F",Data::Values(values))?}else{
                    self.vm.heap.values_mut(out)?.get_mut(..count)
                        .ok_or_else(||Fault::new("java/lang/ArrayIndexOutOfBoundsException","color components"))?
                        .copy_from_slice(&values);
                    out
                }
            }
            (DYE,"getColor"|"getFireworkColor")=>self.color(self.dye_rgb(this,m.name=="getFireworkColor")?|!0xffffff)?,
            (DYE,"getByColor"|"getByFireworkColor")=>{
                let rgb=self.field(first()?,"value").int()?&0xffffff;
                let palette=self.vm.environment.dye_color;
                if let Some(id)=(0..16).find(|&id|palette(id,m.name=="getByFireworkColor")&0xffffff==rgb){self.enum_at(DYE,id as i32)?}else{Value::Null}
            }
            (COLOR,"fromRGB"|"fromARGB"|"fromBGR")=>self.color(decode(m.name,args)?)?,
            (COLOR,"deserialize")=>self.deserialize_color(first()?)?,
            (_,name) if matches!(self.vm.heap.class(this),Ok(COLOR|AWT))=>{
                let packed=self.field(this,"value").int()?;
                let mut bytes=packed.to_be_bytes();
                match name{
                    "asARGB"=>Value::Int(packed),
                    "asRGB"=>Value::Int(packed&0xffffff),
                    "asBGR"=>{bytes.swap(1,3);Value::Int(i32::from_be_bytes(bytes)&0xffffff)}
                    "mixColors"|"mixDyes"=>{
                        let colors=self.vm.heap.values(first()?)?.iter().map(|&value|if name=="mixDyes"{self.dye_rgb(value,false)}else{self.field(value,"value").int()}).collect::<Result<Vec<_>>>()?;
                        let rgb=(self.vm.environment.mix_dyes)(Some(packed),&colors);
                        self.color(rgb|(packed&!0xffffff))?
                    }
                    "serialize"=>{
                        let map=self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?;
                        for (name,component)in FIELDS.iter().zip(bytes){
                            let value=self.boxed("java/lang/Integer",Value::Int(component.into()))?;
                            self.map_property(map,name,value)?;
                        }
                        map
                    }
                    _ if name.starts_with("get")||name.starts_with("set")=>{
                        let Some(i)=FIELDS.iter().position(|text|text.eq_ignore_ascii_case(&name[3..]))else{return Ok(None);};
                        if name.starts_with("get"){Value::Int(bytes[i].into())}else{
                            bytes[i]=channel(first()?)?;
                            self.color(i32::from_be_bytes(bytes))?
                        }
                    }
                    _=>return Ok(None)
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use Value::Int;

    #[test]
    fn packed_channels_are_unsigned_and_alpha_is_independent(){
        assert_eq!(decode("fromRGB",&[Int(0x123456)]).unwrap().to_be_bytes(),[255,18,52,86]);
        assert_eq!(decode("fromBGR",&[Int(86),Int(52),Int(18)]).unwrap().to_be_bytes(),[255,18,52,86]);
        assert_eq!(decode("fromARGB",&[Int(0x80123456u32 as i32)]).unwrap().to_be_bytes(),[128,18,52,86]);
        assert!(decode("fromRGB",&[Int(-1)]).is_err());
        assert!(decode("fromARGB",&[Int(256),Int(1),Int(2),Int(3)]).is_err());
    }
}
