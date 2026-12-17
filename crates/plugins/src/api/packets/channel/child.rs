use super::{CHANNEL, Data, Execution, Fault, Member, Result, Value, arg, datagram};

pub(super) const ABSTRACT: &str = "io/netty/channel/AbstractChannel";
const METADATA: &str = "io/netty/channel/ChannelMetadata";
const BUFFER: &str = "io/netty/channel/ChannelOutboundBuffer";

pub(super) fn native(name: &str) -> bool {
    matches!(name, ABSTRACT | METADATA | BUFFER)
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
            (ABSTRACT, "<init>") => {
                let parent = first()?;
                self.put(this, "parent", parent)?;
                let pipeline = self.new_object(datagram::DEFAULT_PIPELINE)?;
                self.transport_channel(this, pipeline)?;
                self.object_mut(this)?.data = Data::Id(self.id(pipeline)?);
                let buffer = self.allocate(BUFFER, Data::Values(Vec::new()))?;
                self.put(this, "outboundBuffer", buffer)?;
                Null
            }
            (ABSTRACT, "localAddress" | "remoteAddress") => self.virtual_call(
                this,
                &format!("{}0", m.name),
                "()Ljava/net/SocketAddress;",
                &[],
            )?,
            (ABSTRACT, "parent" | "isRegistered") => self.field(
                this,
                if m.name == "parent" {
                    "parent"
                } else {
                    "registered"
                },
            ),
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
