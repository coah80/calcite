use std::net::{IpAddr,SocketAddr};

use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const SOCKET:&str="java/net/InetSocketAddress";

impl Execution<'_>{
    pub(crate) fn socket_address(&mut self,addr:SocketAddr)->Result<Value>{
        let object=self.new_object(SOCKET)?;
        self.initialize_socket(object,addr)?;
        Ok(object)
    }

    fn initialize_socket(&mut self,object:Value,addr:SocketAddr)->Result<()>{
        self.object_mut(object)?.data=Data::Text(format!("/{addr}"));
        let host=self.ip_address(addr.ip())?;
        self.put(object,"host",host)?;
        self.put(object,"port",Value::Int(addr.port().into()))
    }

    pub(crate) fn unresolved_socket(&mut self,host:Value,port:Value)->Result<Value>{
        let object=self.new_object(SOCKET)?;
        self.initialize_unresolved(object,host,port)?;
        Ok(object)
    }

    fn initialize_unresolved(&mut self,object:Value,host:Value,port:Value)->Result<()>{
        if !(0..=65535).contains(&port.int()?){return Err(Fault::new("java/lang/IllegalArgumentException","invalid port"));}
        let text=format!("{}/<unresolved>:{}",self.text(host)?,port.int()?);
        self.object_mut(object)?.data=Data::Text(text);
        self.put(object,"hostname",host)?;
        self.put(object,"port",port)
    }

    fn ip_address(&mut self,ip:IpAddr)->Result<Value>{
        let address=self.allocate(if ip.is_ipv4(){"java/net/Inet4Address"}else{"java/net/Inet6Address"},Data::Text(format!("/{ip}")))?;
        let host=self.string(ip.to_string())?;
        self.put(address,"ip",host)?;
        Ok(address)
    }

    pub(crate) fn address_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let invalid=||Fault::new("java/net/UnknownHostException","invalid address");
        if m.class==SOCKET{
            return Ok(Some(match m.name{
                "<init>"=>{
                    let port=*args.last().ok_or_else(Fault::null)?;
                    let port_number=u16::try_from(port.int()?).map_err(|_|Fault::new("java/lang/IllegalArgumentException","invalid port"))?;
                    let input=if args.len()==1{Null}else{arg(args,0)?};
                    let ip=if input==Null{
                        if m.descriptor.starts_with("(Ljava/lang/String;"){return Err(Fault::new("java/lang/IllegalArgumentException","missing hostname"));}
                        Some(IpAddr::from([0;4]))
                    }else if self.vm.heap.class(input)?=="java/lang/String"{
                        let name=self.text(input)?;
                        if name.is_empty()||name.eq_ignore_ascii_case("localhost"){Some(IpAddr::from([127,0,0,1]))}
                        else{name.trim_matches(['[',']']).parse().ok()}
                    }else{Some(self.text(self.field(input,"ip"))?.parse().map_err(|_|invalid())?)};
                    if let Some(ip)=ip{
                        self.initialize_socket(this,SocketAddr::new(ip,port_number))?;
                        if self.vm.heap.class(input).ok()==Some("java/lang/String"){self.put(this,"hostname",input)?;}
                    }else{self.initialize_unresolved(this,input,port)?;}
                    Null
                }
                "getPort"=>self.field(this,"port"),
                "getAddress"=>self.field(this,"host"),
                "getHostName"|"getHostString"=>{
                    let host=self.field(this,"hostname");
                    if host!=Null{host}else{self.field(self.field(this,"host"),"ip")}
                }
                "createUnresolved"=>self.unresolved_socket(arg(args,0)?,arg(args,1)?)?,
                "isUnresolved"=>(self.field(this,"host")==Null).into(),
                _=>return Ok(None),
            }));
        }
        let value=match m.name{
            "getHostAddress"|"getHostName"|"getCanonicalHostName"=>self.field(this,"ip"),
            "getLocalHost"|"getLoopbackAddress"=>self.ip_address(IpAddr::from([127,0,0,1]))?,
            "getByName"|"getAllByName"=>{
                let host=arg(args,0)?;
                let name=if host==Null{""}else{self.text(host)?};
                let ip=if name.is_empty()||name.eq_ignore_ascii_case("localhost"){IpAddr::from([127,0,0,1])}else{
                    name.parse().map_err(|_|Fault::new("java/net/UnknownHostException",name))?
                };
                let address=self.ip_address(ip)?;
                if m.name=="getAllByName"{self.allocate("[Ljava/net/InetAddress;",Data::Values(vec![address]))?}else{address}
            }
            "getScopeId"=>Value::Int(self.field(this,"scope").int().unwrap_or(0)),
            "getByAddress"=>{
                let bytes=self.bytes(*args.last().ok_or_else(Fault::null)?)?;
                let ip=match bytes.len(){
                    4=>IpAddr::from(<[u8;4]>::try_from(bytes).map_err(|_|invalid())?),
                    16=>IpAddr::from(<[u8;16]>::try_from(bytes).map_err(|_|invalid())?),
                    _=>return Err(invalid()),
                };
                self.ip_address(ip)?
            }
            "getAddress"|"isLoopbackAddress"|"isAnyLocalAddress"|"isMulticastAddress"=>{
                let ip:IpAddr=self.text(self.field(this,"ip"))?.parse().map_err(|_|invalid())?;
                match m.name{
                    "isLoopbackAddress"=>ip.is_loopback().into(),
                    "isAnyLocalAddress"=>ip.is_unspecified().into(),
                    "isMulticastAddress"=>ip.is_multicast().into(),
                    _=>self.allocate("[B",Data::Bytes(match ip{
                        IpAddr::V4(ip)=>ip.octets().to_vec(),
                        IpAddr::V6(ip)=>ip.octets().to_vec(),
                    }))?,
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
