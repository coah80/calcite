use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use calcite_protocol::connection_details::{KEY_ID, MalformedQuery, query_property};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::TcpListener;

use crate::connection;
use crate::log;
use crate::messages::{EventSender, Link};
use crate::outbox::Outbox;
use crate::registry_sync::RegistrySync;
use crate::services::Services;
use crate::session_keys::ServerKeys;
use crate::status::StatusBoard;
use tokio::io::DuplexStream;
use tokio::sync::mpsc;

pub struct LocalConnection {
    stream: DuplexStream,
    address: SocketAddr,
    link: Arc<Link>,
    outbox: Outbox,
}

pub struct LiveFlags {
    pub local: Option<mpsc::Sender<LocalConnection>>,
    pub channel_listeners: AtomicBool,
    pub replies_to_status: AtomicBool,
    pub accepts_transfers: AtomicBool,
}

impl LiveFlags {
    pub fn accept_local(
        &self,
        token: u128,
        address: SocketAddr,
        stream: DuplexStream,
    ) -> io::Result<Arc<calcite_plugins::PacketChannel>> {
        let sender = self.local.as_ref().ok_or(io::ErrorKind::NotConnected)?;
        let outbox = Outbox::new();
        let local = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
        let link = Arc::new(Link::new(token, local, address, outbox.clone()));
        let endpoint = link.channel.clone();
        sender
            .try_send(LocalConnection {
                stream,
                address,
                link,
                outbox,
            })
            .map_err(|err| match err {
                mpsc::error::TrySendError::Full(_) => io::ErrorKind::WouldBlock,
                mpsc::error::TrySendError::Closed(_) => io::ErrorKind::ConnectionRefused,
            })?;
        Ok(endpoint)
    }

    pub fn replies_to_status(&self) -> bool {
        self.replies_to_status.load(Ordering::Relaxed)
    }

    pub fn accepts_transfers(&self) -> bool {
        self.accepts_transfers.load(Ordering::Relaxed)
    }
}

pub struct NetworkState {
    pub replies: Arc<StatusBoard>,
    pub live: Arc<LiveFlags>,
    pub online_mode: bool,
    pub prevent_proxy_connections: bool,
    pub allowed_connection_ids: Option<Vec<String>>,
    pub legacy_status: bool,
    pub keys: ServerKeys,
    pub services: Arc<Services>,
    pub log_ips: bool,
    pub read_timeout: Duration,
    pub rate_limit: i32,
    pub compression_threshold: Option<usize>,
    pub sync: Arc<RegistrySync>,
    pub events: EventSender,
    pub open: Arc<AtomicUsize>,
    pub notifier: crate::management::Notifier,
}

impl NetworkState {
    pub fn accepts_connection(&self, host: Option<&str>) -> Result<bool, MalformedQuery> {
        let Some(allowed) = &self.allowed_connection_ids else {
            return Ok(true);
        };
        let Some(host) = host else {
            return Ok(false);
        };
        Ok(query_property(host, KEY_ID)?.is_some_and(|id| allowed.contains(&id)))
    }
}

pub async fn accept(
    listener: TcpListener,
    mut local: mpsc::Receiver<LocalConnection>,
    state: Arc<NetworkState>,
) {
    let mut next_id = 0;
    loop {
        tokio::select! {
            Some(client) = local.recv() => {
                state.open.fetch_add(1, Ordering::Relaxed);
                tokio::spawn(connection::run(client.stream, client.link, client.outbox, client.address, next_id, state.clone()));
            }
            result = listener.accept() => {
                let (stream, address) = match result {
                    Ok(pair) => pair,
                    Err(error) => {
                        log::warn(&format!("Failed to accept a connection: {error}"));
                        continue;
                    }
                };
                let _ = stream.set_nodelay(true);
                let address = java_peer(address);
                let outbox = Outbox::new();
                let link = Arc::new(Link::new(u128::from(next_id), stream.local_addr().unwrap_or(address), address, outbox.clone()));
                state.open.fetch_add(1, Ordering::Relaxed);
                tokio::spawn(connection::run(stream, link, outbox, address, next_id, state.clone()));
            }
        }
        next_id += 1;
    }
}

pub fn java_peer(address: SocketAddr) -> SocketAddr {
    match address {
        SocketAddr::V6(v6) => match v6.ip().to_ipv4_mapped() {
            Some(ip) => SocketAddr::new(IpAddr::V4(ip), v6.port()),
            None => address,
        },
        SocketAddr::V4(_) => address,
    }
}

pub fn bind(server_ip: &str, port: i32, backlog: i32) -> io::Result<TcpListener> {
    let port = u16::try_from(port).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("port out of range:{port}"),
        )
    })?;
    if !server_ip.is_empty() {
        let address = (server_ip, port).to_socket_addrs()?.next().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{server_ip}: unknown host"),
            )
        })?;
        return listen(address, backlog);
    }
    listen(SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)), backlog)
        .or_else(|_| listen(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)), backlog))
}

fn listen(address: SocketAddr, backlog: i32) -> io::Result<TcpListener> {
    let socket = Socket::new(
        Domain::for_address(address),
        Type::STREAM,
        Some(Protocol::TCP),
    )?;
    if address.is_ipv6() {
        socket.set_only_v6(false)?;
    }
    if cfg!(unix) {
        socket.set_reuse_address(true)?;
    }
    socket.set_nonblocking(true)?;
    socket.bind(&address.into())?;
    socket.listen(backlog)?;
    TcpListener::from_std(socket.into())
}
