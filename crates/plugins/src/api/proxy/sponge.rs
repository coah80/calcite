use crate::api::messaging::{MAX_PAYLOAD,valid_channel};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::{Platform,Plugins,Server};

const KEY:&str="org/spongepowered/api/ResourceKey";
const MANAGER:&str="org/spongepowered/api/network/channel/ChannelManager";
const RAW:&str="org/spongepowered/api/network/channel/raw/RawDataChannel";
const PLAY:&str="org/spongepowered/api/network/channel/raw/play/RawPlayDataChannel";
const BUFFER:&str="org/spongepowered/api/network/channel/ChannelBuf";

impl Plugins{
    pub(super) fn sponge_payload(&mut self,server:&mut dyn Server,id:u128,name:&str,bytes:&[u8]){
        let owners=self.bindings.messaging.proxy.iter().filter_map(|(i,key)|
            (key==name&&self.plugins[*i].enabled&&self.plugins[*i].info.platform==Platform::Sponge).then_some(*i)).collect::<Vec<_>>();
        for owner in owners{
            self.attempt(Some(server),owner,"Sponge payload",|exec|{
                let channel=exec.field(exec.vm.plugins[owner].context,&format!("channel.{name}"));
                let handlers=exec.field(exec.field(channel,"play"),"handlers");
                if handlers==Value::Null{return Ok(());}
                let player=crate::sponge::player(exec,id,false)?;
                let connection=crate::sponge::connection(exec,player)?;
                for handler in exec.iterable_items(handlers)?{
                    let buffer=exec.allocate(BUFFER,Data::Bytes(bytes.to_vec()))?;
                    exec.virtual_call(handler,"handlePayload","(Lorg/spongepowered/api/network/channel/ChannelBuf;Lorg/spongepowered/api/network/EngineConnection;)V",&[buffer,connection])?;
                }
                Ok(())
            });
        }
    }
}

impl Execution<'_>{
    pub(crate) fn sponge_channels(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (KEY,"of"|"resolve"|"minecraft"|"sponge")=>{
                let key=match m.name{
                    "of"=>format!("{}:{}",self.text(first()?)?,self.text(arg(args,1)?)?),
                    "resolve"=>self.text(first()?)?.to_owned(),
                    _=>format!("{}:{}",m.name,self.text(first()?)?)
                };
                self.key_class(&key,KEY)?
            }
            (KEY,"asString"|"formatted"|"namespace"|"value")=>{
                let text=self.text(this)?;
                let (ns,key)=text.split_once(':').ok_or_else(||Fault::invalid("unqualified resource key"))?;
                self.string(match m.name{"namespace"=>ns,"value"=>key,_=>text}.to_owned())?
            }
            (MANAGER,"ofType"|"get")=>{
                let name=self.text(first()?)?.to_owned();
                let container=self.vm.plugins[self.owner].context;
                let key=format!("channel.{name}");
                let cached=self.field(container,&key);
                if m.name=="get"{self.boxed("java/util/Optional",cached)?}else{
                    if !valid_channel(&name)||self.text(arg(args,1)?)?!=RAW{return Err(Fault::new("java/lang/IllegalArgumentException","invalid raw channel"));}
                    if cached!=Null{return Ok(Some(cached));}
                    let raw=self.allocate(RAW,Data::Text(name.clone()))?;
                    let play=self.allocate(PLAY,Data::Text(name.clone()))?;
                    let handlers=self.list(Vec::new())?;
                    self.put(play,"handlers",handlers)?;
                    self.put(raw,"play",play)?;
                    self.put(container,&key,raw)?;
                    self.vm.bindings.messaging.proxy.insert((self.owner,name));
                    raw
                }
            }
            (RAW,"play")=>self.field(this,"play"),
            (PLAY,"addHandler"|"removeHandler")=>{
                let operation=if m.name=="addHandler"{"add"}else{"remove"};
                self.virtual_call(self.field(this,"handlers"),operation,"(Ljava/lang/Object;)Z",&[first()?])?;
                Null
            }
            (PLAY,"sendTo")=>{
                let buffer=self.allocate(BUFFER,Data::Bytes(Vec::new()))?;
                self.virtual_call(arg(args,1)?,"accept","(Ljava/lang/Object;)V",&[buffer])?;
                let data=self.bytes(buffer)?.to_vec();
                let id=self.id(first()?)?;
                let name=self.text(this)?.to_owned();
                self.server_mut()?.plugin_message(id,&name,&data);
                self.completed_future(Null)?
            }
            (BUFFER,"capacity")=>Value::Int(self.bytes(this)?.len() as i32),
            (BUFFER,"readBytes")=>{
                let offset=self.field(this,"offset").int().unwrap_or_default() as usize;
                let end=offset.saturating_add(first()?.int()? as usize);
                let data=self.bytes(this)?.get(offset..end).ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException","channel underflow"))?.to_vec();
                self.put(this,"offset",Value::Int(end as i32))?;
                self.allocate("[B",Data::Bytes(data))?
            }
            (BUFFER,"writeBytes")=>{
                let bytes=self.bytes(first()?)?;
                if self.bytes(this)?.len()+bytes.len()>MAX_PAYLOAD{return Err(Fault::invalid("plugin message exceeds 1 MiB"));}
                let data=bytes.to_vec();
                self.vm.heap.reserve(data.len())?;
                let Data::Bytes(target)=&mut self.object_mut(this)?.data else{return Err(Fault::invalid("invalid channel buffer"))};
                target.extend(data);
                this
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
