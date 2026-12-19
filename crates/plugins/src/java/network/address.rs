use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use super::Policy;

use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const SOCKET:&str="java/net/InetSocketAddress";

fn strip_brackets(text: &str) -> Option<&str> {
    if text.starts_with('[') {
        text.strip_prefix('[').and_then(|s| s.strip_suffix(']'))
    } else {
        Some(text)
    }
}

fn valid_ipv6(text: &str) -> bool {
    let Some(inner) = strip_brackets(text) else {
        return false;
    };
    let addr = inner.split_once('%').map_or(inner, |(addr, _)| addr);
    addr.parse::<Ipv6Addr>().is_ok()
}

fn socket_address_text(host: &str, port: i32) -> String {
    if valid_ipv6(host) && !(host.starts_with('[') && host.ends_with(']')) {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

fn resolve(policy: &Policy, plugin: &str, name: &str) -> Result<Vec<IpAddr>> {
    let permitted = policy.permits_lookup(plugin, name);
    if name.is_empty() || !permitted && name.eq_ignore_ascii_case("localhost") {
        return Ok(vec![IpAddr::from([127, 0, 0, 1])]);
    }
    let literal = name.strip_prefix('[').and_then(|s| s.strip_suffix(']')).unwrap_or(name);
    if let Ok(ip) = literal.parse() {
        return Ok(vec![ip]);
    }
    let unknown = || Fault::new("java/net/UnknownHostException", name);
    if !permitted {
        return Err(unknown());
    }
    let mut ips = Vec::new();
    for address in (name, 0).to_socket_addrs().map_err(|_| unknown())? {
        if !ips.contains(&address.ip()) {
            ips.push(address.ip());
        }
    }
    if ips.is_empty() { Err(unknown()) } else { Ok(ips) }
}

impl Execution<'_>{
    pub(super) fn lookup_addresses(&mut self, host: Value, all: bool) -> Result<Vec<Value>> {
        let name = if host == Value::Null { "" } else { self.text(host)? };
        let plugin = self.vm.plugins.get(self.principal).map_or("", |plugin| plugin.policy_name.as_str());
        let mut ips = resolve(&self.vm.network.policy, plugin, name)?;
        if !all { ips.truncate(1); }
        let hostname = if name.is_empty() || name.trim_matches(['[', ']']).parse::<IpAddr>().is_ok() { Value::Null } else { host };
        ips.into_iter().map(|ip| {
            let address = self.ip_address(ip, hostname)?;
            self.put(address, "resolved", true.into())?;
            Ok(address)
        }).collect()
    }

    pub(crate) fn socket_address(&mut self,addr:SocketAddr)->Result<Value>{
        let object=self.new_object(SOCKET)?;
        self.initialize_socket(object,addr)?;
        Ok(object)
    }

    fn initialize_socket(&mut self,object:Value,addr:SocketAddr)->Result<()>{
        let address=self.ip_address(addr.ip(), Value::Null)?;
        self.resolved_socket(object,address,addr.port())
    }

    pub(super) fn resolved_socket(&mut self, object: Value, address: Value, port: u16) -> Result<()> {
        let ip: IpAddr = self.text(self.field(address, "ip"))?.parse()
            .map_err(|_| Fault::new("java/net/UnknownHostException", "invalid address"))?;
        let hostname = self.field(address, "hostname");
        let name = self.text(hostname).unwrap_or_default();
        let text = format!("{name}/{}", SocketAddr::new(ip, port));
        self.object_mut(object)?.data = Data::Text(text);
        self.put(object, "host", address)?;
        self.put(object, "hostname", hostname)?;
        self.put(object, "port", Value::Int(port.into()))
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

    fn ip_bytes(&mut self,ip:IpAddr)->Result<Value>{
        self.allocate("[B",Data::Bytes(match ip{
            IpAddr::V4(ip)=>ip.octets().to_vec(),
            IpAddr::V6(ip)=>ip.octets().to_vec(),
        }))
    }

    fn ip_address(&mut self,ip:IpAddr,hostname:Value)->Result<Value>{
        let name = self.text(hostname).unwrap_or_default();
        let address=self.allocate(if ip.is_ipv4(){"java/net/Inet4Address"}else{"java/net/Inet6Address"},Data::Text(format!("{name}/{ip}")))?;
        self.put(address,"hostname",hostname)?;
        let host=self.string(ip.to_string())?;
        self.put(address,"ip",host)?;
        Ok(address)
    }

    pub(crate) fn address_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let invalid=||Fault::new("java/net/UnknownHostException","invalid address");
        if m.class=="io/netty/util/NetUtil"{
            let input=arg(args,0)?;
            return Ok(Some(match m.name{
                "createByteArrayFromIpAddressString"|"createInetAddressFromIpAddressString"=>{
                    if input==Null{return Ok(Some(Null));}
                    let ip={
                        let text=self.text(input)?;
                        let Some(inner)=strip_brackets(text) else{return Ok(Some(Null));};
                        let bare=inner.split_once('%').map_or(inner,|(addr,_)|addr);
                        let Ok(ip)=bare.parse::<IpAddr>() else{return Ok(Some(Null));};
                        ip
                    };
                    if m.name.starts_with("createInet"){self.ip_address(ip,Null)?}else{self.ip_bytes(ip)?}
                }
                "isValidIpV4Address"=>{
                    (input!=Null&&self.text(input)?.parse::<Ipv4Addr>().is_ok()).into()
                }
                "isValidIpV6Address"=>{
                    (input!=Null&&valid_ipv6(self.text(input)?)).into()
                }
                "getHostname"=>{
                    let host=self.field(input,"hostname");
                    if host!=Null{host}else{self.field(self.field(input,"host"),"ip")}
                }
                "toAddressString"=>self.field(input,"ip"),
                "toSocketAddressString" if args.len()==2=>{
                    let port=arg(args,1)?.int()?;
                    let formatted=socket_address_text(self.text(input)?,port);
                    self.string(formatted)?
                }
                "toSocketAddressString"=>{
                    let address=self.field(input,"host");
                    let port=self.field(input,"port").int()?;
                    if address==Null{
                        let formatted=socket_address_text(self.text(self.field(input,"hostname"))?,port);
                        self.string(formatted)?
                    }else{
                        let ip=self.text(self.field(address,"ip"))?.parse().map_err(|_|invalid())?;
                        self.string(SocketAddr::new(ip,port as u16).to_string())?
                    }
                }
                _=>return Ok(None)
            }));
        }
        if m.class==SOCKET{
            return Ok(Some(match m.name{
                "<init>"=>{
                    let port=*args.last().ok_or_else(Fault::null)?;
                    let port_number=u16::try_from(port.int()?).map_err(|_|Fault::new("java/lang/IllegalArgumentException","invalid port"))?;
                    let input=if args.len()==1{Null}else{arg(args,0)?};
                    if input==Null {
                        if m.descriptor.starts_with("(Ljava/lang/String;"){return Err(Fault::new("java/lang/IllegalArgumentException","missing hostname"));}
                        self.initialize_socket(this,SocketAddr::new(IpAddr::from([0;4]),port_number))?;
                    } else if self.vm.heap.class(input)?=="java/lang/String" {
                        match self.lookup_addresses(input, false) {
                            Ok(addresses) => self.resolved_socket(this, addresses[0], port_number)?,
                            Err(error) if error.class == "java/net/UnknownHostException" => self.initialize_unresolved(this,input,port)?,
                            Err(error) => return Err(error),
                        }
                    } else {
                        self.resolved_socket(this,input,port_number)?;
                    }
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
            "getNetworkInterfaces"|"networkInterfaces"=>{
                let local=self.named("java/net/NetworkInterface","lo")?;
                if m.name=="networkInterfaces"{self.value_stream(crate::java::streams::STREAM,vec![local])?}
                else{self.enumeration(vec![local])?}
            }
            "getName"|"getDisplayName" if m.class=="java/net/NetworkInterface"=>self.string(self.text(this)?.to_owned())?,
            "isLoopback"|"isUp" if m.class=="java/net/NetworkInterface"=>true.into(),
            "getHardwareAddress" if m.class=="java/net/NetworkInterface"=>Null,
            "getInetAddresses"|"inetAddresses"=>{
                let v4=self.ip_address(IpAddr::from([127,0,0,1]),Null)?;
                let v6=self.ip_address(IpAddr::V6(std::net::Ipv6Addr::LOCALHOST),Null)?;
                if m.name=="inetAddresses"{self.value_stream(crate::java::streams::STREAM,vec![v4,v6])?}
                else{self.enumeration(vec![v4,v6])?}
            }
            "getHostAddress"=>self.field(this,"ip"),
            "getHostName"|"getCanonicalHostName"=>{
                let name=self.field(this,"hostname");
                if name==Null {self.field(this,"ip")} else {name}
            }
            "getLocalHost"|"getLoopbackAddress"=>self.ip_address(IpAddr::from([127,0,0,1]), Null)?,
            "getByName"|"getAllByName"=>{
                let all=m.name=="getAllByName";
                let addresses=self.lookup_addresses(arg(args,0)?,all)?;
                if all {self.allocate("[Ljava/net/InetAddress;",Data::Values(addresses))?} else {addresses[0]}
            }
            "getScopeId"=>Value::Int(self.field(this,"scope").int().unwrap_or(0)),
            "getByAddress"=>{
                let bytes=self.bytes(*args.last().ok_or_else(Fault::null)?)?;
                let ip=match bytes.len(){
                    4=>IpAddr::from(<[u8;4]>::try_from(bytes).map_err(|_|invalid())?),
                    16=>IpAddr::from(<[u8;16]>::try_from(bytes).map_err(|_|invalid())?),
                    _=>return Err(invalid()),
                };
                self.ip_address(ip,if args.len()==2{args[0]}else{Null})?
            }
            "getAddress"|"isSiteLocalAddress"|"isLinkLocalAddress"|"isLoopbackAddress"|"isAnyLocalAddress"|"isMulticastAddress"=>{
                let ip:IpAddr=self.text(self.field(this,"ip"))?.parse().map_err(|_|invalid())?;
                match m.name{
                    "isSiteLocalAddress"=>match ip{IpAddr::V4(v)=>v.is_private(),IpAddr::V6(v)=>v.segments()[0]&0xffc0==0xfec0}.into(),
                    "isLinkLocalAddress"=>match ip{IpAddr::V4(v)=>v.is_link_local(),IpAddr::V6(v)=>v.is_unicast_link_local()}.into(),
                    "isLoopbackAddress"=>ip.is_loopback().into(),
                    "isAnyLocalAddress"=>ip.is_unspecified().into(),
                    "isMulticastAddress"=>ip.is_multicast().into(),
                    _=>self.ip_bytes(ip)?,
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_lookup_allows_local_names_and_literals_only() {
        let policy = Policy::default();
        for name in ["", "LocalHost", "127.0.0.1", "[::1]", "::1"] {
            assert!(resolve(&policy, "Example", name).unwrap()[0].is_loopback());
        }
        let fault = resolve(&policy, "Example", "api.geysermc.org").unwrap_err();
        assert_eq!(fault.class, "java/net/UnknownHostException");
    }

    #[test]
    fn permitted_lookup_returns_unique_addresses_in_resolver_order() {
        let mut policy = Policy::default();
        policy.open = true;
        let name = std::env::var("CALCITE_TEST_DNS_HOST").unwrap_or_else(|_| "localhost".into());
        let addresses = resolve(&policy, "Example", &name).unwrap();
        assert!(!addresses.is_empty());
        if name == "localhost" {
            assert!(addresses.iter().all(IpAddr::is_loopback));
            let mut expected = ("localhost", 0).to_socket_addrs().unwrap().map(|addr| addr.ip());
            assert_eq!(addresses.first().copied(), expected.next());
            assert!(expected.all(|ip| addresses.contains(&ip)));
        }
        for (index, ip) in addresses.iter().enumerate() {
            assert!(!addresses[..index].contains(ip));
        }
    }
}
