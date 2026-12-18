use crate::{Plugins,Server,PacketChannel,channel::Inbound};
use crate::vm::{Execution,Value,Result,Data,Fault};
use super::{Handler,WRITE,PROMISE,codecs};
use calcite_protocol::MAX_UNCOMPRESSED;

const READ:&str="(Lio/netty/channel/ChannelHandlerContext;Ljava/lang/Object;)V";
const MESSAGE:&str="(Lio/netty/channel/ChannelHandlerContext;Ljava/lang/Object;Ljava/util/List;)V";
const BYTE_DECODE:&str="(Lio/netty/channel/ChannelHandlerContext;Lio/netty/buffer/ByteBuf;Ljava/util/List;)V";
const BYTE_ENCODE:&str="(Lio/netty/channel/ChannelHandlerContext;Ljava/lang/Object;Lio/netty/buffer/ByteBuf;)V";
pub(super) const MAX_OUTPUTS:usize=256;

fn active_queue(inbound:bool)->&'static str{
    if inbound{"readQueue"}else{"writeQueue"}
}

impl Plugins{
    pub(super) fn channel_event(&mut self,server:&mut dyn Server,token:u128,name:&str)->bool{
        let Some(channel)=self.bindings.channels.active.get(&token)else{return true;};
        let entries=channel.entries.clone();
        for entry in entries{
            let Some(owner)=entry.owner else{continue};
            if !entry.inbound{continue;}
            if std::env::var_os("CALCITE_TRACE_JAR").is_some(){eprintln!("TRACE_EVENT {} {name}",entry.name);}
            let result=self.attempt(Some(server),owner,name,|exec|exec.handler_event(&entry,name));
            if result.is_none()&&matches!(name,"channelActive"|"channelRegistered"){return false;}
        }
        true
    }

    pub fn close_channel(&mut self,server:&mut dyn Server,endpoint:&PacketChannel){
        let token=endpoint.token;
        endpoint.close();
        if let Some(channel)=self.bindings.channels.active.get(&token)
            &&let Some(transport)=&channel.transport{
            let owner=transport.owner;
            let socket=channel.socket;
            self.attempt(Some(server),owner,"channel close",|exec|{
                exec.detach_peer(socket)?;
                exec.close_transport(token)
            });
        }else{
            self.close_network_channel(server,token);
        }
        self.bindings.channels.players.retain(|_,e|e.token!=token);
    }

    fn close_network_channel(&mut self,server:&mut dyn Server,token:u128){
        self.channel_event(server,token,"channelInactive");
        self.channel_event(server,token,"channelUnregistered");
        self.untrack_connection(token);
        if let Some(channel)=self.bindings.channels.active.get(&token){
            let future=channel.close_future;
            let entries=channel.entries.clone();
            if let Some(owner)=entries.iter().find_map(|e|e.owner){
                self.attempt(Some(server),owner,"close future",|exec|exec.complete_future(future,Value::Null));
            }
            for entry in entries.into_iter().rev(){
                if let Some(owner)=entry.owner{
                    self.attempt(Some(server),owner,"handlerRemoved",|exec|exec.handler_event(&entry,"handlerRemoved"));
                }
            }
        }
        self.bindings.channels.active.remove(&token);
    }

    pub fn intercept_packets(&mut self,server:&mut dyn Server,endpoint:&PacketChannel,inbound:bool,
        packets:Vec<Vec<u8>>)->Option<Vec<Vec<u8>>>{
        if endpoint.closed(){return None;}
        let Some(channel)=self.bindings.channels.active.get(&endpoint.token)else{return Some(packets)};
        let mut handlers=channel.wire_entries(inbound).cloned().collect::<Vec<_>>();
        if !inbound{handlers.reverse();}
        let phase=endpoint.inbound();
        let decoded=if inbound&&phase!=Inbound::Other{channel.decoded_entries().cloned().collect()}else{Vec::new()};
        let Some(owner)=handlers.iter().chain(&decoded).find_map(|e|e.owner)else{return Some(packets)};
        let mut output=Vec::with_capacity(packets.len());
        let mut remaining=packets.iter().map(Vec::len).sum::<usize>().saturating_add(8<<20);
        for packet in packets{
            let status=self.attempt_once(Some(server),owner,if inbound{"packet decode"}else{"packet encode"},|exec|{
                exec.allow_packet_work(packet.len());
                let buf=exec.byte_buf(packet)?;
                let frames=exec.route_bytes(&handlers,inbound,buf)?;
                for frame in frames{
                    let bytes=exec.packet_contents(frame)?.to_vec();
                    exec.release_packet(frame)?;
                    for bytes in exec.route_decoded(endpoint,phase,&decoded,bytes)?{
                        if bytes.is_empty()||bytes.len()>MAX_UNCOMPRESSED||bytes.len()>remaining||output.len()>=65536{
                            return Err(Fault::invalid("invalid transformed packet size"));
                        }
                        remaining-=bytes.len();
                        output.push(bytes);
                    }
                }
                Ok(())
            });
            if self.heap.pressure(){self.collect();}
            if status.is_none()||endpoint.closed(){return None;}
        }
        Some(output)
    }
}

impl Execution<'_>{
    pub(super) fn forward_message(&mut self,context:Value,inbound:bool,packet:Value)->Result<()>{
        self.forward_with_promise(context,inbound,packet,Value::Null)
    }

    pub(super) fn forward_stream(&mut self,context:Value,packet:Value,promise:Value)->Result<()>{
        self.forward_with_promise(context,false,packet,promise)
    }

    fn forward_with_promise(&mut self,context:Value,inbound:bool,packet:Value,promise:Value)->Result<()>{
        self.in_channel_loop(context,|exec|exec.route_message(context,inbound,packet,promise))
    }

    fn route_message(&mut self,context:Value,inbound:bool,packet:Value,promise:Value)->Result<()>{
        let queue=active_queue(inbound);
        let active=self.field(context,queue);
        if active!=Value::Null{
            let target=if matches!(active,Value::Int(_)){
                let target=self.list(Vec::new())?;
                self.put(context,queue,target)?;
                target
            }else{active};
            if self.vm.heap.values(target)?.len()>=MAX_OUTPUTS{return Err(Fault::invalid("too many writes by packet handler"));}
            self.vm.heap.append_element(target,packet)?;
            return Ok(());
        }
        if let Ok(id)=self.id(context)&&self.vm.bindings.channels.active.get(&id).is_some_and(|c|c.transport.is_some()&&c.endpoint.is_none()){
            let entries=&self.vm.bindings.channels.channel(id)?.entries;
            let at=entries.iter().position(|e|e.context==context);
            let mut handlers=entries.iter().enumerate().filter(|(i,e)|{
                if inbound{e.inbound&&at.is_none_or(|j|*i>j)}else{e.outbound&&at.is_none_or(|j|*i<j)}
            }).map(|(_,e)|e.clone()).collect::<Vec<_>>();
            if !inbound{handlers.reverse();}
            let mut frames=self.route_bytes(&handlers,inbound,packet)?.into_iter().peekable();
            if frames.peek().is_none()&&promise!=Value::Null{self.complete_future(promise,Value::Null)?;}
            while let Some(value)=frames.next(){
                let socket=self.vm.bindings.channels.channel(id)?.socket;
                let peer=self.field(socket,"peer");
                if self.stream_connection(id).is_some(){
                    if inbound{self.release_packet(value)?;}
                    else{self.queue_stream_write(id,value,if frames.peek().is_none(){promise}else{Value::Null})?;}
                }else if inbound{self.pipeline_tail(id,value)?;}
                else if self.field(socket,"outboundBuffer")!=Value::Null{
                    self.vm.heap.append_element(self.field(socket,"outboundBuffer"),value)?;
                }
                else if peer!=Value::Null{
                    let other=self.id(peer)?;
                    let pipeline=self.vm.bindings.channels.channel(other)?.pipeline;
                    self.forward_message(pipeline,true,value)?;
                    self.transport_event(other,"channelReadComplete")?;
                }else{self.send_datagram(id,value)?;}
            }
            return Ok(());
        }
        let packet=if inbound{self.unwrap_proxy_packet(packet)?}else{packet};
        if inbound&&matches!(self.vm.heap.class(packet)?,super::INTENTION|super::HELLO){
            let id=self.id(context)?;
            let channel=self.vm.bindings.channels.channel(id)?;
            let endpoint=channel.endpoint.clone().ok_or_else(super::closed)?;
            let following=channel.decoded_entries().skip_while(|h|h.context!=context).skip(1).cloned().collect::<Vec<_>>();
            for message in self.route_bytes(&following,true,packet)?{
                let bytes=self.initial_bytes(id,message)?.ok_or_else(||Fault::invalid("unexpected initial packet"))?;
                if !endpoint.emit(true,bytes){return Err(super::closed());}
            }
            return Ok(());
        }
        if !matches!(self.object(packet)?.data,Data::Buffer(_))&&self.field(packet,"byteBuf")==Value::Null{
            return self.put(context,"forwarded",packet);
        }
        let id=self.id(context)?;
        let channel=self.vm.bindings.channels.channel(id)?;
        let endpoint=channel.endpoint.clone().ok_or_else(super::closed)?;
        let index=channel.entries.iter().position(|entry|entry.context==context);
        let boundary=if inbound{"decoder"}else{"encoder"};
        let mut remaining=channel.entries.iter().enumerate()
            .take_while(|(_,e)|e.name!=boundary)
            .filter(|(i,e)|e.owner.is_some()&&if inbound{e.inbound&&index.is_none_or(|j|*i>j)}else{e.outbound&&index.is_none_or(|j|*i<j)})
            .map(|(_,e)|e.clone()).collect::<Vec<_>>();
        if !inbound{remaining.reverse();}
        for value in self.route_bytes(&remaining,inbound,packet)?{
            let bytes=self.packet_contents(value)?;
            if bytes.is_empty()||bytes.len()>MAX_UNCOMPRESSED{return Err(Fault::invalid("invalid injected packet size"));}
            let data=bytes.to_vec();
            self.charge(1024+data.len())?;
            self.release_packet(value)?;
            if !endpoint.emit(inbound,data){return Err(super::closed());}
        }
        Ok(())
    }

    fn route_decoded(&mut self,endpoint:&PacketChannel,phase:Inbound,handlers:&[Handler],bytes:Vec<u8>)->Result<Vec<Vec<u8>>>{
        if handlers.is_empty(){return Ok(vec![bytes]);}
        let packet=if phase==Inbound::Play{
            let Ok(packet)=self.serverbound_packet(bytes.clone())else{return Ok(vec![bytes])};
            packet
        }else{
            let Some(packet)=self.initial_packet(endpoint,phase,&bytes)?else{return Ok(vec![bytes])};
            packet
        };
        let mut output=Vec::new();
        for message in self.route_bytes(handlers,true,packet)?{
            if phase==Inbound::Hello&&self.vm.heap.class(message)?==super::HELLO{
                let network=self.vm.bindings.channels.channel(endpoint.token)?.network;
                if self.proxy_login(endpoint,network,message)?{continue;}
            }
            if let Some(bytes)=self.initial_bytes(endpoint.token,message)?{output.push(bytes);continue;}
            if let Some(bytes)=self.serverbound_bytes(message)?{output.push(bytes);continue;}
            output.push(self.packet_contents(message)?.to_vec());
            self.release_packet(message)?;
        }
        Ok(output)
    }

    fn route_bytes(&mut self,handlers:&[Handler],inbound:bool,input:Value)->Result<Vec<Value>>{
        let mut frames=vec![input];
        let mut deadline=i64::MAX;
        for handler in handlers{
            let Some(owner)=handler.owner else{continue;};
            if !inbound&&let Value::Long(limit)=self.field(handler.object,"writeTimeout")&&limit>0{
                deadline=deadline.min(crate::java::monotonic_nanos().saturating_add(limit));
            }
            let mut output=Vec::new();
            for packet in frames{
                let queue=active_queue(inbound);
                let saved=self.field(handler.context,queue);
                let offset=output.len();
                self.put(handler.context,queue,Value::Int(1))?;
                let proxy=inbound&&self.vm.plugins[owner].info.platform.proxy()&&matches!(self.vm.heap.class(packet)?,super::INTENTION|super::HELLO);
                let routed=self.as_plugin(owner,|exec|{
                    if proxy{
                        let network=exec.vm.bindings.channels.channel(exec.id(handler.context)?)?.network;
                        let packet=exec.proxy_packet(network,packet)?;
                        exec.route_frame(handler,inbound,packet,&mut output)
                    }else{exec.route_frame(handler,inbound,packet,&mut output)}
                });
                let writes=self.field(handler.context,queue);
                self.put(handler.context,queue,saved)?;
                routed?;
                if deadline!=i64::MAX&&crate::java::monotonic_nanos()>=deadline{
                    return Err(Fault::new("io/netty/handler/timeout/WriteTimeoutException","write timed out"));
                }
                if let Value::Ref(_)=writes{
                    let frames=std::mem::take(self.vm.heap.values_mut(writes)?);
                    self.vm.heap.retain(&frames);
                    output.splice(offset..offset,frames);
                }
                if proxy{
                    for value in &mut output[offset..]{*value=self.unwrap_proxy_packet(*value)?;}
                }
                if std::env::var_os("CALCITE_TRACE_JAR").is_some()&&output.is_empty(){eprintln!("TRACE_CONSUMED {} {inbound}",handler.name);}
                if output.len()>MAX_OUTPUTS{return Err(Fault::invalid("too many packets from one input"));}
            }
            if output.is_empty(){return Ok(output);}
            frames=output;
        }
        Ok(frames)
    }

    pub(super) fn direct_codec(&mut self,object:Value,context:Value,packet:Value,inbound:bool)->Result<()>{
        let channel=self.vm.bindings.channels.channel(self.id(context)?)?;
        let handler=channel.entries.iter().find(|e|e.object==object&&e.context==context).cloned().ok_or_else(super::missing)?;
        let mut output=Vec::new();
        self.route_frame(&handler,inbound,packet,&mut output)?;
        for message in output{self.forward_message(context,inbound,message)?;}
        Ok(())
    }

    fn route_frame(&mut self,handler:&Handler,inbound:bool,packet:Value,output:&mut Vec<Value>)->Result<()>{
        if inbound&&!self.flow_packet(handler,packet)?{return Ok(());}
        let object=handler.object;
        let context=handler.context;
        let is_bytes=self.is_instance(object,if inbound{codecs::BYTES_IN}else{codecs::BYTES_OUT})?||self.is_instance(object,codecs::BYTE_CODEC)?;
        let is_message=self.is_instance(object,if inbound{codecs::MESSAGE_IN}else{codecs::MESSAGE_OUT})?
            ||self.is_instance(object,codecs::BOTH)?;
        if !is_message&&!is_bytes{
            let id=self.id(context)?;
            let promise=if inbound{Value::Null}else{self.allocate(PROMISE,Data::Id(id))?};
            let next=self.pipeline_forward(handler,inbound,packet,promise)?;
            if next!=Value::Null{output.push(next);}
            if !inbound&&(next!=Value::Null||matches!(self.field(context,"writeQueue"),Value::Ref(_))){
                self.complete_future(promise,Value::Null)?;
            }
            return Ok(());
        }
        let accept=if inbound{"acceptInboundMessage"}else{"acceptOutboundMessage"};
        let accepted=if is_bytes&&inbound{self.is_instance(packet,"io/netty/buffer/ByteBuf")?}
            else{self.virtual_call(object,accept,"(Ljava/lang/Object;)Z",&[packet])?.truth()};
        if !accepted{
            output.push(packet);
            return Ok(());
        }
        if inbound&&is_bytes&&self.stream_connection(self.id(context)?).is_some(){
            return self.decode_stream(handler,packet);
        }
        let to_bytes=is_bytes&&!inbound;
        let target=if to_bytes{self.byte_buf(Vec::new())?}else{self.list(Vec::new())?};
        let method=if inbound{"decode"}else{"encode"};
        let descriptor=if is_bytes{if inbound{BYTE_DECODE}else{BYTE_ENCODE}}else{MESSAGE};
        let result=self.virtual_call(object,method,descriptor,&[context,packet,target]);
        self.release_packet(packet)?;
        if std::env::var_os("CALCITE_TRACE_JAR").is_some(){if let Err(fault)=&result{eprintln!("TRACE_CODEC {} {fault:?}",handler.name);}}
        if let Err(fault)=result{
            if fault.object!=Value::Null&&self.override_call(object,"exceptionCaught",
                "(Lio/netty/channel/ChannelHandlerContext;Ljava/lang/Throwable;)V",&[context,fault.object])?.is_some(){
                return Ok(());
            }
            return Err(fault);
        }
        if to_bytes{
            if !self.packet_contents(target)?.is_empty(){output.push(target);}
        }else{
            output.extend_from_slice(&self.vm.heap.values(target)?);
        }
        Ok(())
    }

    fn decode_stream(&mut self,handler:&Handler,packet:Value)->Result<()>{
        let context=handler.context;
        let previous=self.field(context,"cumulation");
        let buffer=if previous==Value::Null{packet}else{
            let mut bytes=self.packet_contents(previous)?.to_vec();
            let next=self.packet_contents(packet)?;
            if bytes.len()+next.len()>MAX_UNCOMPRESSED+65536{return Err(Fault::invalid("stream decoder cumulation too large"));}
            bytes.extend(next);
            self.release_packet(previous)?;
            self.release_packet(packet)?;
            self.put(context,"cumulation",Value::Null)?;
            self.byte_buf(bytes)?
        };
        let id=self.id(context)?;
        let queue=self.field(context,"readQueue");
        self.put(context,"readQueue",Value::Null)?;
        let result=(||{
            while !self.packet_contents(buffer)?.is_empty(){
                let before=self.packet_contents(buffer)?.len();
                let output=self.list(Vec::new())?;
                self.virtual_call(handler.object,"decode",BYTE_DECODE,&[context,buffer,output])?;
                let frames=self.vm.heap.values(output)?.to_vec();
                if self.packet_contents(buffer)?.len()>=before{
                    if !frames.is_empty(){return Err(Fault::new("io/netty/handler/codec/DecoderException","decoder produced messages without consuming input"));}
                    self.put(context,"cumulation",buffer)?;
                    return Ok(())
                }
                for frame in frames{
                    self.forward_message(context,true,frame)?;
                    if self.stream_connection(id).is_none(){break;}
                }
                if self.stream_connection(id).is_none(){break;}
            }
            self.release_packet(buffer)
        })();
        self.put(context,"readQueue",queue)?;
        result
    }

    pub(super) fn pipeline_forward(&mut self,handler:&Handler,inbound:bool,packet:Value,promise:Value)->Result<Value>{
        let ctx=handler.context;
        let old=self.field(ctx,"forwarded");
        let old_promise=self.field(ctx,"promise");
        self.put(ctx,"forwarded",Value::Null)?;
        self.put(ctx,"promise",promise)?;
        let called=if inbound&&self.is_instance(handler.object,super::SIMPLE)?{
            self.virtual_call(handler.object,"channelRead",READ,&[ctx,packet]).map(Some)
        }else if inbound{
            self.override_call(handler.object,"channelRead",READ,&[ctx,packet])
        }else{
            self.override_call(handler.object,"write",WRITE,&[ctx,packet,promise])
        };
        let next=self.field(ctx,"forwarded");
        self.put(ctx,"forwarded",old)?;
        self.put(ctx,"promise",old_promise)?;
        Ok(if called?.is_some(){next}else{packet})
    }
}
