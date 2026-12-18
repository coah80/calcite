use super::{CHANNEL, Data, Execution, Fault, Member, Result, Value, arg, datagram};

pub(super) const ABSTRACT: &str = "io/netty/channel/AbstractChannel";
pub(super) const SERVER:&str="io/netty/channel/AbstractServerChannel";
const METADATA: &str = "io/netty/channel/ChannelMetadata";
const ACCESS:&str="io/netty/channel/Channel$Unsafe";
const ABSTRACT_ACCESS:&str="io/netty/channel/AbstractChannel$AbstractUnsafe";
const BUFFER: &str = "io/netty/channel/ChannelOutboundBuffer";

pub(super) fn native(name: &str) -> bool {
    matches!(name, ABSTRACT | SERVER | METADATA | BUFFER | ACCESS | ABSTRACT_ACCESS)
}

impl Execution<'_> {
    pub(super) fn child_method(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args, 0);
        Ok(Some(match (m.class, m.name) {
            (METADATA, "<init>") => {
                let count = args.get(1).copied().unwrap_or(Value::Int(1));
                if count.int()? < 1 {
                    return Err(Fault::new(
                        "java/lang/IllegalArgumentException",
                        "empty receive batch",
                    ));
                }
                self.put(this, "hasDisconnect", first()?)?;
                self.put(this, "defaultMaxMessagesPerRead", count)?;
                Null
            }
            (METADATA, "hasDisconnect" | "defaultMaxMessagesPerRead") => self.field(this, m.name),
            (ABSTRACT | SERVER, "<init>") => {
                let parent = args.first().copied().unwrap_or(Null);
                self.put(this, "parent", parent)?;
                self.create_transport_pipeline(this)?;
                let buffer = self.allocate(BUFFER, Data::Values(Vec::new()))?;
                self.put(this, "outboundBuffer", buffer)?;
                self.put(buffer,"channel",this)?;
                Null
            }
            (ABSTRACT | SERVER, "localAddress" | "remoteAddress") => self.virtual_call(
                this,
                &format!("{}0", m.name),
                "()Ljava/net/SocketAddress;",
                &[],
            )?,
            (ABSTRACT | SERVER, "parent" | "isRegistered") => self.field(
                this,
                if m.name == "parent" {
                    "parent"
                } else {
                    "registered"
                },
            ),
            (ABSTRACT|SERVER,"unsafe")=>{
                let current=self.field(this,"access");
                if current!=Null{current}else{
                    let access=match self.override_call(this,"newUnsafe","()Lio/netty/channel/AbstractChannel$AbstractUnsafe;",&[])?{
                        Some(access)=>access,
                        None=>{
                            let access=self.new_object(ABSTRACT_ACCESS)?;
                            self.put(access,"channel",this)?;
                            access
                        }
                    };
                    self.put(this,"access",access)?;
                    access
                }
            }
            (ABSTRACT_ACCESS,"<init>")=>{self.put(this,"channel",first()?)?;Null}
            (ACCESS|ABSTRACT_ACCESS,"outboundBuffer")=>self.field(self.field(this,"channel"),"outboundBuffer"),
            (BUFFER,"setUserDefinedWritability"|"getUserDefinedWritability")=>{
                let index=first()?.int()?;
                if !(1..=31).contains(&index){return Err(Fault::invalid("writability index out of range"));}
                let flag=1i32<<index;
                let previous=self.field(this,"unwritable").int().unwrap_or_default();
                if m.name=="getUserDefinedWritability"{(previous&flag==0).into()}else{
                    let updated=if arg(args,1)?.truth(){previous&!flag}else{previous|flag};
                    self.put(this,"unwritable",Value::Int(updated))?;
                    if (previous==0)!=(updated==0){
                        self.transport_event(self.id(self.field(this,"channel"))?,"channelWritabilityChanged")?;
                    }
                    Null
                }
            }
            (BUFFER, "current") => self.vm.heap.values(this)?.first().copied().unwrap_or(Null),
            (BUFFER, "size") => Value::Int(self.vm.heap.values(this)?.len() as i32),
            (BUFFER, "isEmpty") => self.vm.heap.values(this)?.is_empty().into(),
            (BUFFER, "remove") => {
                if self.vm.heap.values(this)?.is_empty() {
                    false.into()
                } else {
                    let packet = self.vm.heap.values_mut(this)?.remove(0);
                    self.release_packet(packet)?;
                    true.into()
                }
            }
            _ => return Ok(None),
        }))
    }

    pub(super) fn pipeline_tail(&mut self, id: u128, packet: Value) -> Result<()> {
        let channel = self.vm.bindings.channels.channel(id)?;
        let pipeline = channel.pipeline;
        let bootstrap = self.field(pipeline, "bootstrap");
        if bootstrap != Value::Null
            && self.field(bootstrap, "childHandler") != Value::Null
            && self.is_instance(packet, CHANNEL)?
        {
            let child = self.initialize_bootstrap(bootstrap, packet, true)?;
            self.put(packet, "registered", true.into())?;
            self.override_call(packet, "doRegister", "()V", &[])?;
            self.transport_event(child, "channelRegistered")?;
            if self.virtual_call(packet, "isActive", "()Z", &[])?.truth() {
                self.transport_event(child, "channelActive")?;
            }
            return Ok(());
        }
        if self.vm.heap.class(pipeline)? != datagram::DEFAULT_PIPELINE {
            let context = self.allocate(super::CONTEXT, Data::Id(id))?;
            if self
                .override_call(
                    pipeline,
                    "onUnhandledInboundMessage",
                    "(Lio/netty/channel/ChannelHandlerContext;Ljava/lang/Object;)V",
                    &[context, packet],
                )?
                .is_some()
            {
                return Ok(());
            }
        }
        if self.is_instance(packet, "io/netty/buffer/ByteBufHolder")?
            && self.field(packet, "content") != Value::Null
        {
            self.release_packet(self.field(packet, "content"))
        } else {
            self.release_packet(packet)
        }
    }

    pub(super) fn flush_child(&mut self, socket: Value) -> Result<()> {
        let buffer = self.field(socket, "outboundBuffer");
        if buffer != Value::Null && !self.vm.heap.values(buffer)?.is_empty() {
            self.virtual_call(
                socket,
                "doWrite",
                "(Lio/netty/channel/ChannelOutboundBuffer;)V",
                &[buffer],
            )?;
        }
        Ok(())
    }
}
