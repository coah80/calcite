mod nethernet;
mod bedrock;
mod corpus;
mod fixtures;
mod floodgate;
mod player;
mod raknet;
mod suite;
mod server;
mod setup;
mod voice;
mod status;
mod standalone;

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path,PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use player::Player;
use server::Server;

struct Bench {
    server: Server,
    status: String,
    bedrock_port: Option<u16>,
    client: Option<bedrock::Client>,
    players: BTreeMap<String, Player>,
    snapshots: BTreeMap<String,Vec<u8>>,
    http_servers: std::collections::BTreeSet<std::net::SocketAddr>,
    voice_servers: std::collections::BTreeSet<std::net::SocketAddr>,
}

impl Bench {
    fn drive(&mut self, duration: Duration, until: Option<(&str, &str)>) -> Result<(), String> {
        let end = Instant::now() + duration;
        while Instant::now() < end {
            let wait = Duration::from_millis(10).min(end.saturating_duration_since(Instant::now()));
            if let Some(client)=&mut self.client{client.poll(wait).map_err(|e|e.to_string())?;}else if self.players.is_empty() {
                self.server.wait(wait)?;
            }
            for player in self.players.values_mut() {
                player.poll(wait)?;
                if let Some(socket)=&player.voice{
                    self.voice_servers.insert(socket.peer_addr().map_err(|e|e.to_string())?);
                }
            }
            self.server.drain();
            if let Some((name, text)) = until && self.has(name, text)? {
                return Ok(());
            }
        }
        if let Some((name, text)) = until {
            return Err(format!("{name} did not receive {text:?}"));
        }
        Ok(())
    }

    fn has(&self, name: &str, message: &str) -> Result<bool, String> {
        if let Some(client)=&self.client && client.name==name{
            Ok(client.messages.iter().any(|line|line.contains(message)))
        }else if name=="status"{
            Ok(self.status.contains(message))
        }else if name == "console" {
            Ok(self.server.has(message))
        } else {
            Ok(self.players.get(name).ok_or_else(|| format!("no player {name}"))?.has(message))
        }
    }

    fn disconnect_players(&mut self)->Result<(),String>{
        if let Some(client)=self.client.take(){client.quit().map_err(|e|e.to_string())?;}
        std::mem::take(&mut self.players).into_values().try_for_each(Player::quit)
    }

    fn step(&mut self, step: &str) -> Result<(), String> {
        println!("> {step}");
        let (actor, input) = step.split_once(' ').unwrap_or((step, ""));
        match actor {
            "expect" | "await" | "reject" => {
                let (target, message) = input.split_once(' ').ok_or("expected target and message")?;
                if actor != "reject" {
                    let timeout=if actor=="await"{120}else{5};
                    self.drive(Duration::from_secs(timeout), Some((target, message)))?;
                } else {
                    self.drive(Duration::from_millis(300), None)?;
                    if self.has(target, message)? { return Err(format!("{target} unexpectedly received {message:?}")); }
                }
                return Ok(());
            }
            "expect-error" => {
                self.drive(Duration::from_secs(10),Some(("console",input)))?;
                return self.server.expect_error(input);
            }
            "confirm-link" => {
                let prefix = format!("/linkaccount {input} ");
                let code = self.players.get(input).and_then(|p| p.token_after(&prefix))
                    .filter(|code|code.len()==4 && code.bytes().all(|b|b.is_ascii_digit()))
                    .ok_or("missing account confirmation code")?;
                let mut client = self.client.take().ok_or("no Bedrock client")?;
                client.send(&format!("{prefix}{code}")).map_err(|e|e.to_string())?;
                let deadline = Instant::now()+Duration::from_secs(20);
                while Instant::now()<deadline {
                    if let Err(error) = client.poll(Duration::from_millis(25)) {
                        let reason=error.to_string();
                        if reason.starts_with("Bedrock disconnected (") && reason.contains(&format!("successfully linked to {input}!")) {
                            println!("Bedrock confirmed link to {input}");
                            return Ok(());
                        }
                        return Err(reason);
                    }
                    self.drive(Duration::from_millis(10),None)?;
                }
                return Err("no link confirmation disconnect".into());
            }
            "wait" => {
                let millis = input.parse().map_err(|_| "expected milliseconds")?;
                return self.drive(Duration::from_millis(millis), None);
            }
            "restart" => {
                self.disconnect_players()?;
                self.drive(Duration::from_millis(300), None)?;
                return self.server.restart(input);
            }
            "http" => {
                let address=self.server.with_connection(|address|server::assert_http(address,input))?;
                self.http_servers.insert(address);
                return Ok(());
            }
            "file" => return self.server.assert_file(input),
            "snapshot" => {
                let data=self.server.plugin_file(input)?;
                if data.is_empty(){return Err(format!("{input} is empty"));}
                self.snapshots.insert(input.into(),data);
                return Ok(());
            }
            "unchanged" => {
                let original=self.snapshots.get(input).ok_or_else(||format!("no snapshot of {input}"))?;
                if self.server.plugin_file(input)?!=*original{return Err(format!("{input} changed"));}
                return Ok(());
            }
            "sqlite" => {
                if !self.server.plugin_file(input)?.starts_with(b"SQLite format 3\0") {
                    return Err(format!("{input} has no SQLite 3 header"));
                }
                return Ok(());
            }
            "memory" => {
                self.server.memory();
                return Ok(());
            }
            _ => {}
        }
        if let Some(client)=&mut self.client{client.messages.clear();}
        self.server.clear();
        self.status.clear();
        for player in self.players.values_mut() { player.clear(); }
        match actor {
            "nethernet-join"|"bedrock-join"|"bedrock-reject"=>{
                if self.client.is_some(){return Err("Bedrock client already connected".into());}
                let port=self.bedrock_port.ok_or("missing Bedrock configuration")?;
                let (protocol,input)=bedrock::Protocol::selection(input).map_err(|e|e.to_string())?;
                let (name,mode)=input.split_once(' ').unwrap_or((input,""));
                let (rejection,webrtc)=match (actor,mode){
                    ("bedrock-join","")=>(None,None),
                    ("nethernet-join",port)=>(None,Some(port.parse::<u16>().map_err(|_|"missing expected WebRTC UDP port")?)),
                    ("bedrock-reject","authority"|"tamper")=>(Some(mode),None),
                    _=>return Err("invalid Bedrock login mode".into())
                };
                let mut client=self.server.connect_while(
                    |_|bedrock::Client::connect(port,protocol,name,rejection,webrtc).map_err(|e|e.to_string()),
                    ||self.players.values_mut().try_for_each(|player|player.poll(Duration::from_millis(1)))
                )?;
                if let Some(mode)=rejection{
                    let tamper=mode=="tamper";
                    let reason=if tamper{"disconnectionScreen.internalError.cantConnect"}else{"Please log into Xbox to join this server."};
                    let logged=format!("has disconnected for reason §r{reason}");
                    let cause="Client data isn't signed by the given chain data";
                    let deadline=Instant::now()+Duration::from_secs(20);
                    let mut closed=false;
                    loop{
                        if Instant::now()>=deadline{return Err(format!("no confirmed {mode} rejection"));}
                        if !closed{closed=client.poll_rejection(reason).map_err(|e|e.to_string())?;}
                        self.drive(Duration::from_millis(25),None)?;
                        let removed=self.server.has("Received unexpected message in server channel: io.netty.channel.socket.DatagramPacket");
                        if (removed||closed)&&self.server.has(&logged)&&self.server.has("Is player data signed? false")
                            &&(!tamper||self.server.has(cause)){break;}
                    }
                    if tamper{
                        self.server.expect_failure("Exception in child pipeline for /127.0.0.1:",
                            &["Unable to complete login",cause])?;
                    }
                    println!("Rejected Login ({mode}, {reason})");
                }else{self.client=Some(client);}
            }
            "quit" if self.client.as_ref().is_some_and(|c|c.name==input)=>{
                self.client.take().ok_or("no client")?.quit().map_err(|e|e.to_string())?;
            }
            name if let Some(client)=&mut self.client && client.name==name=>client.send(input).map_err(|e|e.to_string())?,
            "raknet"=>{
                let port=self.bedrock_port.ok_or("missing Bedrock configuration")?;
                let (protocol,players)=input.split_once(' ').ok_or("expected protocol and player count")?;
                let protocol=protocol.parse().map_err(|_|"invalid Bedrock protocol")?;
                let players=players.parse().map_err(|_|"invalid player count")?;
                self.status=self.server.with_connection(|_|raknet::ping(port,protocol,players))?;
                println!("{}",self.status);
            }
            "status"=>self.status=self.server.with_connection(|address|status::ping(address,input))?,
            "bedrock" | "forged" => {
                let key=self.server.plugin_file("floodgate/key.pem")?;
                let forged=actor=="forged";
                let host=floodgate::hostname(&key,input,forged)?;
                let result=self.server.with_connection(|address|Player::login(address,input,calcite_data::PROTOCOL_VERSION,host));
                match result{
                    Err(reason) if forged&&reason.starts_with("kicked ")=>self.status=reason,
                    Ok(_) if forged=>return Err("forged login reached Play".into()),
                    result=>{let player=result?;self.players.insert(player.name().to_owned(),player);}
                }
            }
            "join" => {
                let (name,version)=input.split_once(' ').unwrap_or((input,""));
                let protocol=if version.is_empty(){calcite_data::PROTOCOL_VERSION}else{version.parse().map_err(|_|"invalid client protocol")?};
                let player=self.server.with_connection(|address|Player::login(address,name,protocol,"localhost".into()))?;
                self.players.insert(name.into(),player);
            }
            "kick"=>{
                let (name,_)=input.split_once(' ').unwrap_or((input,""));
                let player=self.players.remove(name).ok_or_else(||format!("no player {name}"))?;
                self.server.send(&format!("kick {input}"))?;
                self.status=self.server.with_connection(|_|player.wait_kick())?;
            }
            "quit" => self.players.remove(input).ok_or_else(|| format!("no player {input}"))?.quit()?,
            "console" => self.server.send(input)?,
            name if let Some((op @ ("attack"|"interact"|"offhand"),target))=input.split_once(' ')=>{
                let id=self.players.get(target).map(Player::entity_id);
                self.players.get_mut(name).ok_or_else(||format!("no player {name}"))?.interact(op,target,id)?
            }
            name => self.players.get_mut(name).ok_or_else(|| format!("no player {name}"))?.send(input)?,
        }
        self.drive(Duration::from_millis(250), None)
    }
}

fn play(plugins: &[PathBuf], extras:&[(PathBuf,&str)], steps: &[&str]) -> Result<(), String> {
    let prelude=steps.iter().take_while(|step|setup::is_setup(step)).count();
    let (setup,steps)=steps.split_at(prelude);
    static PORTS:std::sync::Mutex<()>=std::sync::Mutex::new(());
    let _ports=setup.iter().any(|s|s.starts_with("nethernet-config ")).then(||PORTS.lock().unwrap_or_else(|e|e.into_inner()));
    let mut bedrock_port=None;
    let mut prelude=Vec::new();
    for step in setup{
        if let Some(input)=step.strip_prefix("nethernet-config "){
            let (folder,mode)=input.split_once(' ').ok_or("missing NetherNet transport")?;
            let webrtc=match mode{"both"=>19133,"nethernet"=>0,_=>return Err("unknown transport".into())};
            bedrock_port=Some(19132);
            let config=raknet::config(mode,19132,webrtc,19132);
            prelude.push(format!("configure {folder} {config}"));
        }else if let Some(folder)=step.strip_prefix("raknet-config "){
            let (port,config)=raknet::configuration().map_err(|e|e.to_string())?;
            bedrock_port=Some(port);
            prelude.push(format!("configure {folder} {config}"));
        }else{prelude.push(step.to_string());}
    }
    let setup=prelude.iter().map(String::as_str).collect::<Vec<_>>();
    let server=Server::start(plugins,extras,&setup)?;
    exercise(server,bedrock_port,steps)
}

fn exercise(server: Server, bedrock_port: Option<u16>, steps: &[&str]) -> Result<(), String> {
    let mut bench=Bench{server,bedrock_port,client:None,players:BTreeMap::new(),snapshots:BTreeMap::new(),voice_servers:Default::default(),http_servers:Default::default(),status:String::new()};
    let result = steps.iter().filter(|s| !s.starts_with("chunks ")).try_for_each(|step| bench.step(step));
    let disconnected=bench.disconnect_players();
    let drained=bench.drive(Duration::from_millis(300),None);
    bench.server.memory();
    let stopped=bench.server.stop();
    result?;
    disconnected?;
    drained?;
    stopped?;
    for address in bench.http_servers {
        std::net::TcpListener::bind(address).map_err(|error|format!("HTTP socket {address} was not released: {error}"))?;
        println!("Rebound HTTP socket {address} after shutdown");
    }
    for address in bench.voice_servers {
        std::net::UdpSocket::bind(address).map_err(|error|format!("voice UDP socket {address} was not released: {error}"))?;
        println!("Rebound voice UDP socket {address} after shutdown");
    }
    for request in steps.iter().filter_map(|s| s.strip_prefix("chunks ")) {
        bench.server.assert_chunks(request)?;
    }
    bench.server.validate()
}

const USAGE: &str = "usage: plugin-bench <plugin-directory> [steps...] | fixtures [cloudburst-jar] | play <directory> <plugin,...> <steps...> | fetch <directory> [plugins...] | corpus <directory> [plugins...] | suite <directory> [cases...] | standalone <verified-directory>";

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let mode = args.next().ok_or(USAGE)?;
    if mode=="standalone" {
        let dir=args.next().ok_or(USAGE)?;
        if args.next().is_some(){return Err(USAGE.into());}
        return standalone::run(Path::new(&dir));
    }
    if mode=="fixtures"{return fixtures::run(args.next().as_deref().map(Path::new));}
    if matches!(mode.as_str(), "fetch" | "play" | "corpus" | "suite") {
        let dir = args.next().ok_or(USAGE)?;
        return suite::run(&mode,Path::new(&dir),&args.collect::<Vec<_>>());
    }
    let mut plugins = Vec::new();
    for entry in fs::read_dir(&mode).map_err(|e|format!("{mode} ({e})"))? {
        let path = entry.map_err(|e|e.to_string())?.path();
        if path.extension().is_some_and(|s|s.eq_ignore_ascii_case("jar")) && path.is_file() {
            plugins.push(path);
        }
    }
    let mut steps: Vec<_> = args.collect();
    if steps.is_empty() {
        steps = ["join Sam", "console op Sam", "Sam /plugins", "quit Sam"].map(String::from).into();
    }
    play(&plugins,&[],&steps.iter().map(String::as_str).collect::<Vec<_>>())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
