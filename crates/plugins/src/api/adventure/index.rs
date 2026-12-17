use super::{INDEX,NAMED_COLOR};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

impl Execution<'_>{
    fn initialize_index(&mut self,index:Value,pairs:Vec<(Value,Value)>)->Result<Value>{
        let forward=self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?;
        let reverse=self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?;
        for (key,value) in pairs{
            self.charge(3)?;
            if key==Value::Null||value==Value::Null{return Err(Fault::null());}
            if self.map_put(forward,key,value)?!=Value::Null||self.map_put(reverse,value,key)?!=Value::Null{
                return Err(Fault::new("java/lang/IllegalStateException","duplicate index entry"));
            }
        }
        for (name,map) in [("forward",forward),("reverse",reverse)]{
            self.put(map,"immutable",true.into())?;
            self.put(index,name,map)?;
        }
        Ok(index)
    }

    fn create_index(&mut self,args:&[Value])->Result<Value>{
        let input=arg(args,0)?;
        let (source,function)=if self.vm.heap.class(input)?=="java/lang/Class"{
            let source=if let Some(&source)=args.get(2){source}else{
                self.virtual_call(input,"getEnumConstants","()[Ljava/lang/Object;",&[])?
            };
            (source,arg(args,1)?)
        }else if args.len()==3{(input,arg(args,2)?)}else{(arg(args,1)?,input)};
        let entries=self.iterable_items(source)?;
        let mut pairs=Vec::with_capacity(entries.len());
        for value in entries{
            let key=self.virtual_call(function,"apply","(Ljava/lang/Object;)Ljava/lang/Object;",&[value])?;
            pairs.push((key,value));
        }
        let index=self.new_object(INDEX)?;
        self.initialize_index(index,pairs)
    }

    fn platform_index(&mut self,index:Value)->Result<()>{
        let mut entries=Vec::new();
        match self.text(index)?{
            super::super::features::FLAG=>{
                for name in self.server()?.feature_flags(true){
                    entries.push((self.key(name)?,self.named(super::super::features::FLAG,name)?));
                }
            }
            NAMED_COLOR=>{
                for name in crate::message::COLORS{
                    entries.push((self.string(name)?,self.named(NAMED_COLOR,&name.to_ascii_lowercase())?));
                }
            }
            class=>{
                let class=class.to_owned();
                let names=super::super::enums::variants(&class).ok_or_else(||Fault::invalid("unknown index"))?;
                for name in names{
                    let id=self.string(name.to_ascii_lowercase())?;
                    let value=self.enum_value(&class,name)?;
                    entries.push((id,value));
                }
            }
        }
        self.initialize_index(index,entries)?;
        Ok(())
    }

    pub(super) fn adventure_index(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if m.name=="create"{return self.create_index(args).map(Some);}
        if this==Value::Null{return Ok(None);}
        if self.field(this,"forward")==Value::Null{self.platform_index(this)?;}
        let forward=self.field(this,"forward");
        let reverse=self.field(this,"reverse");
        Ok(Some(match m.name{
            "keyToValue"=>forward,
            "valueToKey"=>reverse,
            "keys"|"values"=>{
                let map=if m.name=="keys"{forward}else{reverse};
                let set=self.set(self.pairs(map)?.iter().map(|p|p.0).collect())?;
                self.put(set,"immutable",true.into())?;
                set
            }
            "value"|"valueOr"|"valueOrThrow"|"key"|"keyOr"|"keyOrThrow"=>{
                let map=if m.name.starts_with("key"){reverse}else{forward};
                let input=arg(args,0)?;
                let found=self.virtual_call(map,"get","(Ljava/lang/Object;)Ljava/lang/Object;",&[input])?;
                if found!=Value::Null{found}
                else if m.name.ends_with("OrThrow"){
                    return Err(Fault::new("java/util/NoSuchElementException",self.describe(input,"")?))
                }else{args.get(1).copied().unwrap_or_default()}
            }
            _=>return Ok(None)
        }))
    }
}
