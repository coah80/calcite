use super::{color::DYE, location::illegal};
use crate::{Message,Sender,TileFormat,java::arg,message::message_tag,vm::{Execution,Fault,Member,Result,Value}};
use calcite_nbt::{Compound,Tag};

pub(super) const CHANGE:&str="org/bukkit/event/block/SignChangeEvent";
const SIGN:&str="org/bukkit/block/Sign";
const HANGING_SIGN:&str="org/bukkit/block/HangingSign";
const SIDE:&str="org/bukkit/block/sign/Side";
pub(super) const SIGN_SIDE:&str="org/bukkit/block/sign/SignSide";
const FRONT:&str="front_text";
const BACK:&str="back_text";
const LINES:[&str;4]=["line0","line1","line2","line3"];

pub(super) fn sign_class(kind:&str)->Option<&'static str>{
    if kind.ends_with("_hanging_sign"){Some(HANGING_SIGN)}else if kind.ends_with("_sign"){Some(SIGN)}else{None}
}

pub(super) fn is_sign(name:&str)->bool{matches!(name,SIGN|HANGING_SIGN)}

pub(super) fn native(name:&str)->bool{is_sign(name)||matches!(name,SIGN_SIDE|SIDE|"org/bukkit/material/Colorable")}

pub(super) fn assignable(name:&str,target:&str)->bool{
    is_sign(name)&&matches!(target,SIGN|super::worlds::SNAPSHOT|"org/bukkit/block/TileState")
        ||(name==SIGN_SIDE||is_sign(name))&&target=="org/bukkit/material/Colorable"
}

fn flag(data:&Compound,key:&str)->bool{matches!(data.get(key),Some(Tag::Byte(n)) if *n!=0)}

fn line_key(index:i32)->Result<&'static str>{
    LINES.get(index as usize).copied().ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException",index.to_string()))
}

impl crate::Plugins{
    pub fn change_sign(&mut self,server:&mut dyn crate::Server,id:u128,level:usize,pos:[i32;3],front:bool,lines:Vec<Message>)->super::Change<Vec<Option<Message>>>{
        if !self.listens(CHANGE){return super::Change::Keep;}
        self.event(server,CHANGE,|exec,event|{
            exec.set_block_event(event,id,level,pos)?;
            let side=exec.enum_value(SIDE,if front{"FRONT"}else{"BACK"})?;
            exec.put(event,"side",side)?;
            for (key,line) in LINES.into_iter().zip(lines){
                let value=exec.component(line)?;
                exec.put(event,key,value)?;
            }
            if !exec.fire_checked(event)?||exec.cancelled(event){return Ok(None);}
            let changed=exec.field(event,"edited").int().unwrap_or_default();
            let mut result=Vec::new();
            for (i,key) in LINES.iter().enumerate(){
                result.push(if changed&(1<<i)==0{None}else{Some(exec.message(exec.field(event,key))?)});
            }
            Ok(Some(result))
        }).map_or(super::Change::Cancel,super::Change::Replace)
    }
}

impl Execution<'_>{
    pub(super) fn capture_sign(&mut self,sign:Value,level:usize,pos:[i32;3])->Result<()>{
        let data=self.server_mut()?.tile_data(level,pos,TileFormat::Custom).ok_or_else(||illegal("missing sign"))?;
        for key in [FRONT,BACK]{
            let side=self.new_object(SIGN_SIDE)?;
            let empty=Compound::new();
            let value=match data.get(key){Some(Tag::Compound(tag))=>tag,_=>&empty};
            let messages=match value.get("messages"){Some(Tag::List(list))=>list.as_slice(),_=>&[]};
            for (i,name) in LINES.iter().enumerate(){
                let message=messages.get(i).map(Message::from_tag).unwrap_or_default();
                let line=self.component(message)?;
                self.put(side,name,line)?;
            }
            let color=match value.get("color"){Some(Tag::String(color))=>color.to_ascii_uppercase(),_=>"BLACK".to_owned()};
            let color=self.enum_value(DYE,&color)?;
            self.put(side,"color",color)?;
            self.put(side,"glow",flag(value,"has_glowing_text").into())?;
            self.put(sign,key,side)?;
        }
        for name in ["is_waxed","allow_op_features"]{self.put(sign,name,flag(&data,name).into())?;}
        if let Some(editor)=self.server_mut()?.sign_editor(level,pos){
            let uuid=self.uuid(editor)?;
            self.put(sign,"editor",uuid)?;
        }
        Ok(())
    }

    pub(super) fn apply_sign(&mut self,sign:Value,level:usize,pos:[i32;3])->Result<bool>{
        if !is_sign(self.vm.heap.class(sign)?){return Ok(true);}
        let Some(mut data)=self.server_mut()?.tile_data(level,pos,TileFormat::Custom)else{return Ok(false);};
        for key in [FRONT,BACK]{
            let side=self.field(sign,key);
            let mut value=match data.remove(key){Some(Tag::Compound(tag))=>tag,_=>Compound::new()};
            let mut messages=Vec::with_capacity(4);
            for name in LINES{
                let line=self.message(self.field(side,name))?;
                messages.push(message_tag(&line));
            }
            let edited=self.field(side,"edited").int().unwrap_or_default();
            if let Some(Tag::List(mut filtered))=value.remove("filtered_messages"){
                for (i,entry) in filtered.iter_mut().take(4).enumerate(){
                    if edited&(1<<i)!=0{*entry=messages[i].copy();}
                }
                if filtered!=messages{value.insert("filtered_messages".into(),Tag::List(filtered));}
            }
            value.insert("messages".into(),Tag::List(messages));
            value.insert("color".into(),Tag::String(self.text(self.field(side,"color"))?.to_ascii_lowercase()));
            value.insert("has_glowing_text".into(),Tag::Byte(self.field(side,"glow").truth() as i8));
            data.insert(key.into(),Tag::Compound(value));
        }
        for name in ["is_waxed","allow_op_features"]{
            data.insert(name.into(),Tag::Byte(self.field(sign,name).truth() as i8));
        }
        if !self.server_mut()?.update_tile(level,pos,&data,true){return Ok(false);}
        if self.field(sign,"changedEditor").truth(){
            let uuid=self.field(sign,"editor");
            let editor=if uuid==Value::Null{None}else{Some(self.id(uuid)?)};
            return Ok(self.server_mut()?.set_sign_editor(level,pos,editor));
        }
        Ok(true)
    }

    fn sign_front(&mut self,sign:Value,args:&[Value])->Result<bool>{
        let (x,z)=if args.len()==2{(args[0].number()?,args[1].number()?)}else{
            let input=arg(args,0)?;
            let [x,_,z]=if self.is_entity_class(self.vm.heap.class(input)?){self.entity_location(input)?.position}else{self.coordinates(input)?};
            (x,z)
        };
        let [sx,_,sz]=self.position_from(&[sign])?;
        let block=self.resolve_block(self.text(self.field(sign,"snapshot"))?)?;
        let rotation=super::block_data::rotation(&block)?;
        let [dx,_,dz]=crate::Location::direction([rotation as f32*22.5,0.]);
        Ok(dx*(x-f64::from(sx)-0.5)+dz*(z-f64::from(sz)-0.5)>=-1e-10)
    }

    pub(super) fn sign_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let side=if matches!(self.vm.heap.class(this)?,SIGN_SIDE|CHANGE){this}else{self.field(this,FRONT)};
        let result=match m.name{
            "isWaxed"=>self.field(this,"is_waxed"),
            "isEditable"=>(!self.field(this,"is_waxed").truth()).into(),
            "setWaxed"|"setEditable"=>{
                self.put(this,"is_waxed",(first()?.truth()==(m.name=="setWaxed")).into())?;
                Null
            }
            "isOperatorFeaturesAllowed"=>self.field(this,"allow_op_features"),
            "setOperatorFeaturesAllowed"=>{self.put(this,"allow_op_features",first()?)?;Null}
            "getSide"=>self.field(this,if self.text(first()?)?=="BACK"{BACK}else{FRONT}),
            "getTargetSide"|"getInteractableSideFor"=>{
                let front=self.sign_front(this,args)?;
                if m.name=="getTargetSide"{self.field(this,if front{FRONT}else{BACK})}
                else{self.enum_value(SIDE,if front{"FRONT"}else{"BACK"})?}
            }
            "getAllowedEditorUniqueId"=>self.field(this,"editor"),
            "getAllowedEditor"=>{
                let id=self.field(this,"editor");
                if id==Null||self.server()?.location(self.id(id)?).is_none(){Null}else{self.sender(Sender::Player(self.id(id)?))?}
            }
            "setAllowedEditorUniqueId"=>{self.put(this,"editor",first()?)?;self.put(this,"changedEditor",true.into())?;Null}
            "isGlowingText"=>self.field(side,"glow"),
            "setGlowingText"=>{self.put(side,"glow",first()?)?;Null}
            "getColor"=>self.field(side,"color"),
            "setColor"=>{if first()?==Null{return Err(illegal("color cannot be null"));}self.put(side,"color",first()?)?;Null}
            "getLines"|"lines"=>{
                let mut lines=Vec::new();
                for name in LINES{
                    let line=self.field(side,name);
                    lines.push(if m.name=="lines"{line}else{self.legacy_sign_line(line)?});
                }
                if m.name=="lines"{self.list(lines)?}else{self.allocate("[Ljava/lang/String;",crate::vm::Data::Values(lines))?}
            }
            "getLine"|"line"|"setLine"=>{
                let index=first()?.int()?;
                let key=line_key(index)?;
                if let Some(&input)=args.get(1){
                    let text=if input==Null{Message::default()}else{self.message(input)?};
                    let line=self.component(text)?;
                    self.put(side,key,line)?;
                    let edited=self.field(side,"edited").int().unwrap_or_default();
                    self.put(side,"edited",Value::Int(edited|(1<<index)))?;
                    Null
                }else if m.name=="getLine"{self.legacy_sign_line(self.field(side,key))?}else{self.field(side,key)}
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }

    fn legacy_sign_line(&mut self,line:Value)->Result<Value>{
        let text=self.message(line)?.serialize_legacy('§',false,false);
        self.string(text)
    }
}
