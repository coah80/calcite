use super::{Execution, Fault, Member, Result, Value, bootstrap};

pub(super) const CHANNEL: &str = "io/netty/channel/local/LocalChannel";
const PAIR: &str =
    "(Lio/netty/channel/local/LocalServerChannel;Lio/netty/channel/local/LocalChannel;)V";

impl Execution<'_> {
    pub(super) fn accept_local_child(
        &mut self,
        id: u128,
        facade: Value,
        network: Value,
    ) -> Result<()> {
        let socket = self.vm.bindings.channels.channel(id)?.socket;
        let peer = self.field(socket, "peer");
        if peer == Value::Null {
            return Ok(());
        }
        let client_id = self.id(peer)?;
        let address =
            self.virtual_call(facade, "remoteAddress", "()Ljava/net/SocketAddress;", &[])?;
        let remote = if self.is_instance(address, "java/net/InetSocketAddress")? {
            self.inet_address(address)?
        } else {
            std::net::SocketAddr::from(([127, 0, 0, 1], 0))
        };
        let (client, server) = tokio::io::duplex(1024 * 1024);
        let endpoint = self.server()?.accept_local(id, remote, server)?;
        let channels = &mut self.vm.bindings.channels.active;
        let transport = channels
            .get_mut(&client_id)
            .and_then(|c| c.transport.as_mut())
            .ok_or_else(super::closed)?;
        transport.stream = Some(super::tcp::Connection::local(client));
        let child = channels.get_mut(&id).ok_or_else(super::closed)?;
        child.endpoint = Some(endpoint);
        child.observe();
        self.track_network(network)?;
        for listener in self.vm.bindings.channels.listeners.clone() {
            self.as_plugin(listener.owner, |exec| {
                exec.notify_initializer(listener, facade)
            })?;
        }
        Ok(())
    }

    pub(super) fn connect_client(&mut self, bootstrap: Value, args: &[Value]) -> Result<Value> {
        use Value::Null;
        let (args, bind) = match args {
            [remote, local] if !matches!(local, Value::Int(_)) => {
                (std::slice::from_ref(remote), *local)
            }
            _ => (args, self.field(bootstrap, "localAddress")),
        };
        let remote = if args.is_empty() {
            self.field(bootstrap, "remoteAddress")
        } else {
            self.bootstrap_address(bootstrap, args)?
        };
        if remote == Null {
            return Err(Fault::new(
                "java/lang/IllegalStateException",
                "remote address not set",
            ));
        }
        if self.vm.heap.class(remote)? != bootstrap::LOCAL {
            return self.connect_tcp(bootstrap, remote, bind);
        }
        let (server, pipeline) = self
            .vm
            .bindings
            .channels
            .active
            .values()
            .find(|c| {
                c.transport.is_some()
                    && self.equal(self.field(c.socket, "localAddress"), remote)
                    && self.field(c.socket, "peer") == Null
            })
            .map(|c| (c.socket, c.pipeline))
            .ok_or_else(|| Fault::new("java/net/ConnectException", "local address not bound"))?;
        let registered = self.register_server(bootstrap)?;
        let client = self.field(registered, "channel");
        let client_id = self.id(client)?;
        let local = match bind {
            Null => self.named(bootstrap::LOCAL, &format!("local:E{client_id:x}"))?,
            value => value,
        };
        let child = if let Some(child) = self.override_call(
            server,
            "newLocalChannel",
            "(Lio/netty/channel/local/LocalChannel;)Lio/netty/channel/local/LocalChannel;",
            &[client],
        )? {
            child
        } else {
            let child = self.new_object(CHANNEL)?;
            self.invoke(
                Member::new(CHANNEL, "<init>", PAIR),
                Some(child),
                &[server, client],
                true,
            )?;
            child
        };
        for (socket, peer, address, destination) in [
            (client, child, local, remote),
            (child, client, remote, local),
        ] {
            self.put(socket, "peer", peer)?;
            self.put(socket, "localAddress", address)?;
            self.put(socket, "remoteAddress", destination)?;
        }
        if let Err(error) = self.forward_message(pipeline, true, child) {
            self.close_transport(client_id)?;
            return Err(error);
        }
        if !self.field(child, "registered").truth() {
            self.close_transport(client_id)?;
            return Err(Fault::new(
                "java/net/ConnectException",
                "local connection rejected",
            ));
        }
        self.transport_event(client_id, "channelActive")?;
        Ok(registered)
    }
}
