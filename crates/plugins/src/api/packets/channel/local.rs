use super::{Execution,Fault,Member,Result,Value,bootstrap};

pub(super) const CHANNEL:&str="io/netty/channel/local/LocalChannel";
const PAIR:&str="(Lio/netty/channel/local/LocalServerChannel;Lio/netty/channel/local/LocalChannel;)V";

impl Execution<'_>{
    pub(super) fn connect_client(&mut self,bootstrap:Value,args:&[Value])->Result<Value>{
        use Value::Null;
        let (args,bind)=match args{
            [remote,local] if !matches!(local,Value::Int(_))=>(std::slice::from_ref(remote),*local),
            _=>(args,self.field(bootstrap,"localAddress"))
        };
        let remote=if args.is_empty(){self.field(bootstrap,"remoteAddress")}else{self.bootstrap_address(bootstrap,args)?};
        if remote==Null{return Err(Fault::new("java/lang/IllegalStateException","remote address not set"));}
        if self.vm.heap.class(remote)?!=bootstrap::LOCAL{return self.connect_tcp(bootstrap,remote,bind);}
        let (server,pipeline)=self.vm.bindings.channels.active.values().find(|c|
            c.transport.is_some()&&self.equal(self.field(c.socket,"localAddress"),remote)&&self.field(c.socket,"peer")==Null
        ).map(|c|(c.socket,c.pipeline)).ok_or_else(||Fault::new("java/net/ConnectException","local address not bound"))?;
        let acceptor=self.field(pipeline,"bootstrap");
        let registered=self.register_server(bootstrap)?;
        let client=self.field(registered,"channel");
        let client_id=self.id(client)?;
        let local=match bind{
            Null=>self.named(bootstrap::LOCAL,&format!("local:E{client_id:x}"))?,
            value=>value
        };
        let child=if let Some(child)=self.override_call(server,"newLocalChannel",
            "(Lio/netty/channel/local/LocalChannel;)Lio/netty/channel/local/LocalChannel;",&[client])?{child}else{
            let child=self.new_object(CHANNEL)?;
            self.invoke(Member::new(CHANNEL,"<init>",PAIR),Some(child),&[server,client],true)?;
            child
        };
        for (socket,peer,address,destination) in [(client,child,local,remote),(child,client,remote,local)]{
            self.put(socket,"peer",peer)?;
            self.put(socket,"localAddress",address)?;
            self.put(socket,"remoteAddress",destination)?;
        }
        let child_id=self.initialize_bootstrap(acceptor,child,true)?;
        self.put(child,"registered",true.into())?;
        self.transport_event(child_id,"channelRegistered")?;
        self.transport_event(child_id,"channelActive")?;
        self.transport_event(client_id,"channelActive")?;
        Ok(registered)
    }
}
