use std::io::ErrorKind;
use std::net::{SocketAddr,UdpSocket};
use socket2::{Domain,Protocol,SockRef,Socket,Type};

use super::{Channel,Data,Execution,Fault,Member,Result,Value,arg,closed,CHANNEL,PIPELINE};
use crate::{Plugins,Server};

pub(super) const NIO:&str="io/netty/channel/socket/nio/NioDatagramChannel";
pub(super) const DATAGRAM:&str="io/netty/channel/socket/DatagramChannel";
pub(super) const DEFAULT_PIPELINE:&str="io/netty/channel/DefaultChannelPipeline";
const PACKET:&str="io/netty/channel/socket/DatagramPacket";
const ENVELOPE:&str="io/netty/channel/AddressedEnvelope";
const DEFAULT_ENVELOPE:&str="io/netty/channel/DefaultAddressedEnvelope";
const DEFAULT_HOLDER:&str="io/netty/buffer/DefaultByteBufHolder";
const HOLDER:&str="io/netty/buffer/ByteBufHolder";
const COUNTED:&str="io/netty/util/ReferenceCounted";

pub(super) fn native(class:&str)->bool{
    matches!(class,NIO|DATAGRAM|DEFAULT_PIPELINE|PACKET|ENVELOPE|DEFAULT_ENVELOPE|HOLDER|DEFAULT_HOLDER)
}

pub(super) fn assignable(class:&str,target:&str)->bool{
    matches!((class,target),(DEFAULT_HOLDER,HOLDER|COUNTED)|(NIO,DATAGRAM)|(NIO|DATAGRAM,CHANNEL)|(DEFAULT_PIPELINE,PIPELINE)|
        (PACKET,HOLDER|DEFAULT_ENVELOPE)|(PACKET|DEFAULT_ENVELOPE,ENVELOPE)|
        (ENVELOPE|DEFAULT_ENVELOPE|PACKET|HOLDER,COUNTED))
}

pub(super) const OPTIONS:&[&str]=&[
    "SO_BROADCAST","SO_REUSEADDR","SO_RCVBUF","SO_SNDBUF",
    #[cfg(any(target_os="linux",target_os="macos",target_os="freebsd"))]
    "SO_REUSEPORT",
];

pub(super) fn apply_option(socket:&Socket,name:&str,value:Value)->std::io::Result<()>{
    let size=||match value{
        Value::Int(n) if n>0=>Ok(n as usize),
        _=>Err(std::io::Error::new(ErrorKind::InvalidInput,"invalid socket buffer size"))
    };
    match name{
        "SO_BROADCAST"=>socket.set_broadcast(value.truth()),
        "SO_REUSEADDR"=>socket.set_reuse_address(value.truth()),
        #[cfg(any(target_os="linux",target_os="macos",target_os="freebsd"))]
        "SO_REUSEPORT"=>socket.set_reuse_port(value.truth()),
        "SO_RCVBUF"=>socket.set_recv_buffer_size(size()?),
        "SO_SNDBUF"=>socket.set_send_buffer_size(size()?),
        _=>Err(std::io::Error::new(ErrorKind::Unsupported,"unsupported socket option"))
    }
}

fn bind_socket<'a>(address:SocketAddr,options:impl Iterator<Item=(&'a str,Value)>)->std::io::Result<UdpSocket>{
    let socket=Socket::new(Domain::for_address(address),Type::DGRAM,Some(Protocol::UDP))?;
    for (name,value) in options{
        if value!=Value::Null{apply_option(&socket,name,value)?;}
    }
    socket.set_nonblocking(true)?;
    socket.bind(&address.into())?;
    Ok(socket.into())
}

pub(super) struct Transport{
    pub(super) owner:usize,
    pub(super) stream:Option<super::tcp::Connection>,
    pub(super) bound:Option<UdpSocket>,
}

impl Plugins{
    pub(in crate::api) fn poll_datagrams(&mut self,server:&mut dyn Server){
        self.expire_reads(server);
        self.poll_streams(server);
        let ids=self.bindings.channels.active.iter().filter_map(|(&id,channel)|{
            let transport=channel.transport.as_ref()?;
            let config=self.heap.field(channel.socket,"config");
            if self.heap.field(config,"AUTO_READ")==Value::Int(0){return None;}
            transport.bound.as_ref().map(|_|(id,transport.owner))
        }).collect::<Vec<_>>();
        if ids.is_empty(){return;}
        let mut bytes=vec![0;65535];
        for (id,owner) in ids{
            for _ in 0..64{
                let Some(channel)=self.bindings.channels.active.get(&id)else{break};
                let Some(udp)=channel.transport.as_ref().and_then(|t|t.bound.as_ref())else{break};
                let (len,remote)=match udp.recv_from(&mut bytes){
                    Ok(pair)=>pair,
                    Err(err) if err.kind()==ErrorKind::WouldBlock=>break,
                    Err(err)=>{
                        self.attempt_once::<()>(Some(server),owner,"UDP receive",|_|Err(err.into()));
                        break;
                    }
                };
                let pipeline=channel.pipeline;
                let local=udp.local_addr();
                self.attempt_once(Some(server),owner,"UDP packet",|exec|{
                    exec.allow_packet_work(len);
                    let content=exec.byte_buf(bytes[..len].to_vec())?;
                    let recipient=exec.socket_address(local?)?;
                    let sender=exec.socket_address(remote)?;
                    let packet=exec.new_object(PACKET)?;
                    exec.envelope(packet,content,recipient,sender)?;
                    exec.forward_message(pipeline,true,packet)?;
                    exec.transport_event(id,"channelReadComplete")
                });
                self.run_ready_tasks(server);
            }
        }
    }
}

impl Execution<'_>{
    pub(super) fn create_transport_pipeline(&mut self,socket:Value)->Result<()>{
        let pipeline=if let Some(pipeline)=self.override_call(socket,"newChannelPipeline","()Lio/netty/channel/DefaultChannelPipeline;",&[])?{
            let id=self.id(pipeline)?;
            let channel=self.vm.bindings.channels.active.get_mut(&id).ok_or_else(closed)?;
            channel.socket=socket;
            let future=channel.close_future;
            self.put(socket,"pipeline",pipeline)?;
            self.put(socket,"closeFuture",future)?;
            let facade=self.field(pipeline,"channel");
            self.object_mut(facade)?.data=Data::Id(id);
            pipeline
        }else{
            let pipeline=self.new_object(DEFAULT_PIPELINE)?;
            self.transport_channel(socket,pipeline)?;
            pipeline
        };
        self.object_mut(socket)?.data=Data::Id(self.id(pipeline)?);
        Ok(())
    }

    pub(super) fn transport_channel(&mut self,socket:Value,pipeline:Value)->Result<()>{
        let mut bytes=[0;16];
        getrandom::fill(&mut bytes).map_err(|e|Fault::invalid(e.to_string()))?;
        let id=u128::from_be_bytes(bytes);
        if self.vm.bindings.channels.active.contains_key(&id){return Err(Fault::invalid("channel id collision"));}
        self.object_mut(pipeline)?.data=Data::Id(id);
        if self.vm.heap.class(socket)?==NIO{self.object_mut(socket)?.data=Data::Id(id);}
        let close_future=self.channel_close_future(id,socket,pipeline)?;
        let transport=Some(Transport{owner:self.principal,bound:None,stream:None});
        let channel=Channel{network:Value::Null,socket,pipeline,entries:Vec::new(),endpoint:None,close_future,transport};
        self.vm.bindings.channels.active.insert(id,channel);
        Ok(())
    }

    pub(super) fn transport_event(&mut self,id:u128,name:&str)->Result<()>{
        let channel=self.vm.bindings.channels.channel(id)?;
        let entries=channel.entries.clone();
        self.in_channel_loop(channel.pipeline,|exec|{
            entries.iter().filter(|e|e.inbound).try_for_each(|entry|exec.handler_event(entry,name))
        })
    }

    fn destroy_pipeline(&mut self,id:u128)->Result<()>{
        let Some(channel)=self.vm.bindings.channels.active.get_mut(&id)else{return Ok(())};
        let handlers=std::mem::take(&mut channel.entries);
        let result=handlers.iter().rev().try_for_each(|entry|self.handler_event(entry,"handlerRemoved"));
        self.vm.bindings.channels.active.remove(&id);
        result
    }

    pub(super) fn detach_peer(&mut self,socket:Value)->Result<Value>{
        let peer=self.field(socket,"peer");
        if peer!=Value::Null{
            self.put(socket,"peer",Value::Null)?;
            self.put(peer,"peer",Value::Null)?;
        }
        Ok(peer)
    }

    pub(super) fn close_transport(&mut self,id:u128)->Result<Value>{
        let channel=self.vm.bindings.channels.active.get_mut(&id).ok_or_else(closed)?;
        let future=channel.close_future;
        if let Some(endpoint)=&channel.endpoint{endpoint.close();}
        let active=channel.transport.as_mut().and_then(|t|t.bound.take()).is_some();
        let socket=channel.socket;
        if self.field(socket,"closing").truth(){return Ok(future);}
        self.put(socket,"closing",true.into())?;
        let custom=self.field(socket,"outboundBuffer")!=Value::Null;
        if custom{self.override_call(socket,"doClose","()V",&[])?;}
        self.fail_stream(id,Value::Null)?;
        let peer=self.detach_peer(socket)?;
        if active||custom||self.field(socket,"localAddress")!=Value::Null{self.transport_event(id,"channelInactive")?;}
        self.put(socket,"registered",false.into())?;
        self.transport_event(id,"channelUnregistered")?;
        self.complete_future(future,Value::Null)?;
        self.vm.untrack_connection(id);
        self.destroy_pipeline(id)?;
        if peer!=Value::Null{
            let id=self.id(peer)?;
            if self.vm.bindings.channels.active.contains_key(&id){self.close_transport(id)?;}
        }
        Ok(future)
    }

    fn envelope(&mut self,this:Value,content:Value,recipient:Value,sender:Value)->Result<()>{
        if content==Value::Null||recipient==Value::Null&&sender==Value::Null{return Err(Fault::null());}
        self.put(this,"content",content)?;
        self.put(this,"sender",sender)?;
        self.put(this,"recipient",recipient)
    }

    pub(super) fn inet_address(&self,address:Value)->Result<SocketAddr>{
        let host=self.field(address,"host");
        if host==Value::Null{return Err(Fault::new("java/nio/channels/UnresolvedAddressException","unresolved socket address"));}
        let ip=self.text(self.field(host,"ip"))?.parse().map_err(|_|Fault::invalid("invalid socket address"))?;
        Ok(SocketAddr::new(ip,self.field(address,"port").int()? as u16))
    }

    pub(super) fn send_datagram(&mut self,id:u128,packet:Value)->Result<()>{
        let target=self.inet_address(self.field(packet,"recipient"))?;
        let content=self.field(packet,"content");
        let bytes=self.packet_contents(content)?;
        let socket=self.vm.bindings.channels.channel(id)?.transport.as_ref()
            .and_then(|t|t.bound.as_ref()).ok_or_else(closed)?;
        let result=socket.send_to(bytes,target);
        self.release_packet(content)?;
        result?;
        Ok(())
    }

    pub(super) fn update_datagram_option(&self,config:Value,name:&str,setting:Value)->Result<()>{
        let id=self.id(self.field(config,"channel"))?;
        if let Some(socket)=self.vm.bindings.channels.channel(id)?.transport.as_ref().and_then(|t|t.bound.as_ref()){
            apply_option(&SockRef::from(socket),name,setting)?;
        }
        Ok(())
    }

    pub(super) fn bind_datagram(&mut self,id:u128,address:Value,promise:Value)->Result<Value>{
        let address=self.inet_address(address)?;
        let config=self.field(self.vm.bindings.channels.channel(id)?.socket,"config");
        let options=OPTIONS.iter().map(|&name|(name,self.vm.heap.field(config,name)));
        let channel=self.vm.bindings.channels.active.get_mut(&id).ok_or_else(closed)?;
        let transport=channel.transport.as_mut().ok_or_else(closed)?;
        if transport.bound.is_some(){return Err(Fault::new("java/nio/channels/AlreadyBoundException","socket already bound"));}
        let result=bind_socket(address,options);
        let cause=match result{
            Ok(socket)=>{
                transport.bound=Some(socket);
                self.transport_event(id,"channelActive")?;
                Value::Null
            }
            Err(error)=>self.exception_object(Fault::new("java/net/BindException",error.to_string()))?
        };
        self.complete_future(promise,cause)?;
        Ok(promise)
    }

    pub(super) fn datagram_method(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let value=match (m.class,m.name){
            (NIO,"<init>")=>{
                let pipeline=self.new_object(DEFAULT_PIPELINE)?;
                self.transport_channel(this,pipeline)?;
                Null
            }
            (DEFAULT_PIPELINE,"<init>")=>{self.transport_channel(arg(args,0)?,this)?;Null}
            (DEFAULT_PIPELINE,"destroy")=>{self.destroy_pipeline(self.id(this)?)?;Null}
            (DEFAULT_HOLDER,"<init>")=>{
                let content=arg(args,0)?;
                if content==Null{return Err(Fault::null());}
                self.put(this,"content",content)?;
                Null
            }
            (PACKET|DEFAULT_ENVELOPE,"<init>")=>{
                self.envelope(this,arg(args,0)?,arg(args,1)?,args.get(2).copied().unwrap_or(Null))?;
                Null
            }
            (PACKET|DEFAULT_ENVELOPE|ENVELOPE|HOLDER|DEFAULT_HOLDER,"content"|"recipient"|"sender")=>self.field(this,m.name),
            (PACKET|DEFAULT_ENVELOPE|ENVELOPE|HOLDER|DEFAULT_HOLDER,"retain"|"release"|"touch"|"refCnt")=>{
                let content=self.field(this,"content");
                let result=self.virtual_call(content,m.name,m.descriptor,args)?;
                if matches!(m.name,"retain"|"touch"){this}else{result}
            }
            (PACKET|HOLDER|DEFAULT_HOLDER,"replace"|"copy"|"duplicate"|"retainedDuplicate")=>{
                let content=if m.name=="replace"{arg(args,0)?}else{
                    self.virtual_call(self.field(this,"content"),m.name,"()Lio/netty/buffer/ByteBuf;",&[])?
                };
                if m.name!="replace"{
                    self.virtual_call(this,"replace","(Lio/netty/buffer/ByteBuf;)Lio/netty/buffer/ByteBufHolder;",&[content])?
                }else if self.is_instance(this,PACKET)?{
                    let packet=self.new_object(PACKET)?;
                    self.envelope(packet,content,self.field(this,"recipient"),self.field(this,"sender"))?;
                    packet
                }else{
                    let holder=self.new_object(DEFAULT_HOLDER)?;
                    self.put(holder,"content",content)?;
                    holder
                }
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}

#[cfg(all(test,any(target_os="linux",target_os="macos",target_os="freebsd")))]
mod tests{
    use super::*;

    #[test]
    fn reuse_port_is_applied_before_binding(){
        let options=[("SO_REUSEPORT",Value::Int(1)),("SO_BROADCAST",Value::Int(1))];
        let first=bind_socket(([127,0,0,1],0).into(),options.into_iter()).unwrap();
        let addr=first.local_addr().unwrap();
        assert!(first.broadcast().unwrap());
        assert!(UdpSocket::bind(addr).is_err());
        let second=bind_socket(addr,options.into_iter()).unwrap();
        assert_eq!(second.local_addr().unwrap(),addr);
        assert!(SockRef::from(&second).reuse_port().unwrap());
    }
}
