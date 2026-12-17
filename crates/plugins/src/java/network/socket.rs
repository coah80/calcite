use std::net::{IpAddr,SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use socket2::{Domain,Protocol,Socket,Type};

use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(in crate::java) const SOCKET:&str="java/net/Socket";
pub(in crate::java) const FACTORY:&str="com/sun/jndi/dns/DnsContextFactory";
pub(in crate::java) const CONTEXT:&str="javax/naming/directory/InitialDirContext";
const ERROR:&str="java/net/SocketException";

impl Execution<'_>{
    pub(crate) fn check_tcp_destination(&self,addr:SocketAddr)->Result<()>{
        if self.vm.network.policy.open{return Ok(());}
        let settings=self.server()?.settings();
        if addr.ip().is_loopback()&&settings.port==i32::from(addr.port())
            && (settings.host.is_empty()||settings.host.eq_ignore_ascii_case("localhost")||
                settings.host.parse::<IpAddr>().is_ok_and(|host|host.is_unspecified()||host==addr.ip())){
            return Ok(());
        }
        Err(Fault::new(ERROR,"raw TCP connections are restricted by plugins/network.yml"))
    }

    fn dns_context(&mut self,context:Value,environment:Value)->Result<()>{
        let environment=self.copy_object(environment,"java/util/Hashtable")?;
        for &(key,value) in self.pairs(environment)?{
            match self.text(key)?{
                "java.naming.factory.initial" if self.text(value)?!="com.sun.jndi.dns.DnsContextFactory"=>
                    return Err(Fault::new("javax/naming/NoInitialContextException",self.text(value)?)),
                "java.naming.provider.url" if !self.text(value)?.starts_with("dns:")=>
                    return Err(Fault::new("javax/naming/ConfigurationException",self.text(value)?)),
                _=>{}
            }
        }
        self.put(context,"environment",environment)
    }

    pub(in crate::java) fn socket_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        match (m.class,m.name){
            (CONTEXT,"<init>")=>{self.dns_context(this,first()?)?;return Ok(Some(Null));}
            (CONTEXT,"getEnvironment")=>return self.copy_object(self.field(this,"environment"),"java/util/Hashtable").map(Some),
            (CONTEXT,"close")=>{self.put(this,"environment",Null)?;return Ok(Some(Null));}
            (FACTORY,"getInitialContext")=>{
                let context=self.new_object(CONTEXT)?;
                self.dns_context(context,first()?)?;
                return Ok(Some(context));
            }
            (SOCKET,"<init>") if matches!(m.descriptor,"()V"|"(Ljava/net/Proxy;)V")=>{
                if !args.is_empty()&&self.text(first()?)?!="DIRECT"{return Err(Fault::new(ERROR,"unsupported socket proxy"));}
                let socket=Socket::new(Domain::IPV6,Type::STREAM,Some(Protocol::TCP))?;
                socket.set_only_v6(false)?;
                self.object_mut(this)?.data=Data::Socket(Arc::new(socket));
                return Ok(Some(Null));
            }
            (SOCKET,"close")=>{self.object_mut(this)?.data=Data::Empty;return Ok(Some(Null));}
            (SOCKET,"isClosed")=>return Ok(Some((!matches!(self.object(this)?.data,Data::Socket(_))).into())),
            (SOCKET,"isConnected")=>return Ok(Some((self.field(this,"remote")!=Null).into())),
            (SOCKET,"getRemoteSocketAddress")=>return Ok(Some(self.field(this,"remote"))),
            (SOCKET,_)=>{}
            _=>return Ok(None)
        }
        let Data::Socket(socket)=&self.object(this)?.data else{return Err(Fault::new(ERROR,"socket closed"))};
        let result=match m.name{
            "setTcpNoDelay"=>{socket.set_tcp_nodelay(first()?.truth())?;Null}
            "getTcpNoDelay"=>socket.tcp_nodelay()?.into(),
            "setReuseAddress"=>{socket.set_reuse_address(first()?.truth())?;Null}
            "getReuseAddress"=>socket.reuse_address()?.into(),
            "setKeepAlive"=>{socket.set_keepalive(first()?.truth())?;Null}
            "getKeepAlive"=>socket.keepalive()?.into(),
            "connect"=>{
                let target=first()?;
                let timeout=args.get(1).copied().unwrap_or_default();
                let millis=if timeout==Null{0}else{timeout.int()?};
                if millis<0{return Err(Fault::new("java/lang/IllegalArgumentException","negative timeout"));}
                let ip=self.field(self.field(target,"host"),"ip");
                if ip==Null{return Err(Fault::new("java/net/UnknownHostException",self.text(self.field(target,"hostname"))?));}
                let ip:IpAddr=self.text(ip)?.parse().map_err(|_|Fault::new(ERROR,"invalid destination"))?;
                self.check_tcp_destination(SocketAddr::new(ip,self.field(target,"port").int()? as u16))?;
                let addr=SocketAddr::new(match ip{IpAddr::V4(v4)=>IpAddr::V6(v4.to_ipv6_mapped()),v6=>v6},self.field(target,"port").int()? as u16);
                let timeout=if millis==0{super::TIMEOUT}else{Duration::from_millis(millis as u64).min(super::TIMEOUT)};
                socket.connect_timeout(&addr.into(),timeout).map_err(|error|Fault::new("java/net/ConnectException",error.to_string()))?;
                self.put(this,"remote",target)?;
                Null
            }
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
