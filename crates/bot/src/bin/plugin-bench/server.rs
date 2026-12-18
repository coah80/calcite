use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use calcite_gamefiles::game_jar;

pub(super) struct BenchDirectory(pub(super) PathBuf);

impl BenchDirectory {
    pub(super) fn temporary()->io::Result<Self>{
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let root = env::temp_dir().join(format!("calcite-plugins-{}-{stamp}", std::process::id()));
        fs::create_dir(&root)?;
        Ok(Self(root))
    }

    fn create(plugins: &[PathBuf],extras:&[(PathBuf,&str)],setup:&[&str], port: u16) -> io::Result<Self> {
        let world=Self::temporary()?;
        let target = world.0.join("plugins");
        fs::create_dir(&target)?;
        world.install(plugins,extras)?;
        match env::var_os("CALCITE_BENCH_NETWORK"){
            Some(policy)=>{fs::copy(policy,target.join("network.yml"))?;}
            None=>fs::write(target.join("network.yml"),"{}")?,
        }
        let jar=game_jar(Path::new(""));
        let bundle = Path::new(".vanilla").join(calcite_data::VERSION_NAME).join("bundle/META-INF").join(&jar);
        if let Some(cached) = [&jar, &bundle].into_iter().find(|file| file.is_file()) {
            let file = world.0.join(&jar);
            fs::create_dir_all(file.parent().expect("version directory"))?;
            fs::copy(cached, file)?;
        }
        let http_port=port.checked_add(1).ok_or_else(||io::Error::other("HTTP port overflow"))?.to_string();
        let options:Vec<_>=setup.iter().map(|line|line.replace("{http-port}",&http_port)).collect();
        super::setup::prepare(&target,&options.iter().map(String::as_str).collect::<Vec<_>>())?;
        world.configure(port)?;
        Ok(world)
    }

    pub(super) fn install(&self, plugins: &[PathBuf], extras: &[(PathBuf,&str)]) -> io::Result<()> {
        let target = self.0.join("plugins");
        for plugin in plugins {
            let name = plugin.file_name().ok_or(io::ErrorKind::InvalidInput)?;
            fs::copy(plugin,target.join(name))?;
        }
        for (source,relative) in extras {
            let file=target.join(relative);
            fs::create_dir_all(file.parent().expect("plugin data directory"))?;
            fs::copy(source,file)?;
        }
        Ok(())
    }

    pub(super) fn configure(&self, port: u16) -> io::Result<()> {
        fs::write(self.0.join("eula.txt"), "eula=true\n")?;
        let settings = format!("server-ip=127.0.0.1\nserver-port={port}
online-mode=false
white-list=false
enforce-secure-profile=false
level-type=minecraft:flat
generator-settings={{\"layers\":[{{\"block\":\"minecraft:bedrock\",\"height\":1}},{{\"block\":\"minecraft:dirt\",\"height\":2}},{{\"block\":\"minecraft:grass_block\",\"height\":1}}],\"biome\":\"minecraft:plains\"}}
generate-structures=false
level-seed=1
pause-when-empty-seconds=0
sync-chunk-writes=false
view-distance=2
simulation-distance=2
spawn-protection=0
function-permission-level=3
");
        fs::write(self.0.join("server.properties"), settings)
    }
}

impl Drop for BenchDirectory {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!("Could not clean up {} ({error})", self.0.display());
        }
    }
}

pub struct Server {
    pub address: SocketAddr,
    count: usize,
    enabled: usize,
    failures: Vec<String>,
    warnings: Vec<String>,
    child: Child,
    readers: Vec<thread::JoinHandle<()>>,
    output: Receiver<String>,
    messages: Vec<String>,
    world: Rc<BenchDirectory>,
}

fn forward(pipe: impl io::Read + Send + 'static, sender: mpsc::SyncSender<String>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        for line in BufReader::new(pipe).lines().map_while(Result::ok) {
            if sender.send(line).is_err() { break; }
        }
    })
}

pub(super) fn assert_http(mut address: SocketAddr, input: &str) -> Result<SocketAddr,String> {
    let mut fields=input.splitn(4,' ');
    let port=fields.next().ok_or("expected HTTP port")?;
    let status=fields.next().ok_or("expected HTTP status")?.parse::<u16>().map_err(|_|"invalid HTTP status")?;
    let path=fields.next().filter(|s|s.starts_with('/')&&!s.contains(['\r','\n'])).ok_or("invalid HTTP path")?;
    let port=if let Some(offset)=port.strip_prefix('+') {
        address.port().checked_add(offset.parse().map_err(|_|"invalid port offset")?).ok_or("HTTP port overflow")?
    }else{port.parse().map_err(|_|"invalid HTTP port")?};
    address.set_port(port);
    let url=format!("http://{address}{path}");
    let mut response=calcite_http::direct(Duration::from_secs(5)).get(&url).call().map_err(|e|e.to_string())?;
    if response.status().as_u16()!=status{return Err(format!("{url} returned {}, expected {status}",response.status()));}
    let bytes=response.body_mut().read_to_vec().map_err(|e|e.to_string())?;
    if let Some(text)=fields.next().filter(|s|!s.is_empty()) && !bytes.windows(text.len()).any(|w|w==text.as_bytes()){
        return Err(format!("{url} did not contain {text:?}"));
    }
    println!("{url} returned {status}, {} bytes",bytes.len());
    Ok(address)
}

fn exact_error(failures:&[String],message:&str)->Result<usize,String>{
    let mut matches=failures.iter().enumerate().filter(|(_,line)|line.split_once("/ERROR]: ").is_some_and(|(_,text)|text==message));
    let Some((index,_))=matches.next()else{return Err(format!("missing expected error {message}"));};
    if matches.next().is_some(){return Err(format!("duplicate error {message}"));}
    Ok(index)
}

impl Server {
    pub(super) fn local_address() -> Result<SocketAddr, String> {
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).and_then(|s| s.local_addr()).map_err(|e| e.to_string())
    }

    pub fn start(plugins: &[PathBuf],extras:&[(PathBuf,&str)],setup:&[&str]) -> Result<Self, String> {
        let address = Self::local_address()?;
        let world = BenchDirectory::create(plugins,extras,setup, address.port()).map_err(|e| e.to_string())?;
        Self::boot(Rc::new(world), plugins.len(), address, false)
    }

    pub fn restart(&mut self, setup:&str) -> Result<(), String> {
        self.stop()?;
        self.validate()?;
        if !setup.is_empty(){
            super::setup::prepare(&self.world.0.join("plugins"),&[setup]).map_err(|e|e.to_string())?;
        }
        *self = Self::boot(Rc::clone(&self.world), self.count, self.address, false)?;
        Ok(())
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.enabled != self.count || !self.failures.is_empty() || !self.warnings.is_empty() {
            let first = self.failures.first().or_else(||self.warnings.first()).map(|s| format!(" ({s})")).unwrap_or_default();
            return Err(format!("{} of {} enabled, {} server errors{first}", self.enabled, self.count, self.failures.len()));
        }
        Ok(())
    }

    pub(super) fn executable() -> io::Result<PathBuf> {
        Ok(env::current_exe()?.with_file_name(format!("calcite-server{}", env::consts::EXE_SUFFIX)))
    }

    pub(super) fn clean_command(world: &BenchDirectory) -> Command {
        let mut command = Command::new(world.0.join(format!("calcite-server{}", env::consts::EXE_SUFFIX)));
        command.current_dir(&world.0).arg("--nogui").env_clear()
            .env("PATH","/usr/bin:/bin").env("HOME",&world.0);
        command
    }

    pub(super) fn boot(world: Rc<BenchDirectory>, count: usize, address: SocketAddr, clean: bool) -> Result<Self, String> {
        let mut command = if clean {
            Self::clean_command(&world)
        } else {
            let mut command = Command::new(Self::executable().map_err(|e|e.to_string())?);
            command.current_dir(&world.0).arg("nogui");
            command
        };
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().map_err(|e| format!("starting server ({e})"))?;
        let (sender, output) = mpsc::sync_channel(1024);
        let stdout = forward(child.stdout.take().expect("piped output"),sender.clone());
        let stderr = forward(child.stderr.take().expect("piped errors"),sender);
        let mut server = Server {
            address, count, enabled: 0, failures: Vec::new(),warnings:Vec::new(), child, readers: vec![stdout,stderr], output, messages: Vec::new(), world,
        };
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(300) {
            match server.output.recv_timeout(Duration::from_millis(250)) {
                Ok(line) => {
                    let ready = line.contains("]: Done (");
                    server.record(line);
                    if ready {
                        println!("Ready in {:.2}s, {} of {count} enabled", start.elapsed().as_secs_f64(), server.enabled);
                        static TRANSLATIONS:std::sync::OnceLock<()>=std::sync::OnceLock::new();
                        if TRANSLATIONS.get().is_none(){
                            let (file,bytes)=calcite_gamefiles::cached(&game_jar(&server.world.0)).ok_or("server has no verified game data")?;
                            calcite_data::install_game_files(calcite_gamefiles::read(file,bytes)?);
                            let _=TRANSLATIONS.set(());
                        }
                        return Ok(server);
                    }
                }
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Err(format!("server stopped before startup completed: {}",server.messages.last().map_or("no output",String::as_str))),
            }
        }
        Err("server startup timed out".into())
    }

    fn record(&mut self, line: String) {
        if line.contains("]: Enabled ") {
            self.enabled += 1;
        }
        if line.contains("/ERROR]") || line.contains("panicked at") || line.contains("fatal runtime error") {
            self.failures.push(line.clone());
        }
        if line.contains(" is not supported.") || line.contains("Unknown server version (") || line.contains("Unsupported Minecraft version") || line.contains("seems to be broken with your Spigot version") {
            self.warnings.push(line.clone());
        }
        if line.contains("/ERROR]") || line.contains("]: Enabled ") || line.contains("System chat:")
            || line.contains("joined the game") || line.contains("left the game") || line.contains("]: [")
            || env::var_os("CALCITE_BENCH_VERBOSE").is_some()
        {
            println!("{line}");
        }
        self.messages.push(line);
    }

    pub fn wait(&mut self, timeout: Duration) -> Result<(), String> {
        match self.output.recv_timeout(timeout) {
            Ok(line) => self.record(line),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err("server closed unexpectedly".into()),
        }
        Ok(())
    }

    pub fn with_connection<T:Send>(&mut self,connect:impl FnOnce(std::net::SocketAddr)->Result<T,String>+Send)->Result<T,String>{
        self.connect_while(connect,||Ok(()))
    }

    pub fn connect_while<T:Send>(&mut self,connect:impl FnOnce(std::net::SocketAddr)->Result<T,String>+Send,mut poll:impl FnMut()->Result<(),String>)->Result<T,String>{
        let address=self.address;
        thread::scope(|scope|{
            let connection=scope.spawn(move||connect(address));
            while !connection.is_finished(){
                poll()?;
                self.wait(Duration::from_millis(10))?;
            }
            connection.join().map_err(|_|"client connection panicked")?
        })
    }

    pub fn drain(&mut self) {
        while let Ok(line) = self.output.try_recv() {
            self.record(line);
        }
    }

    pub fn clear(&mut self) {
        self.messages.clear();
    }

    pub fn message_suffix(&self,text:&str)->Option<&str>{
        self.messages.iter().find_map(|line|line.split_once(text).map(|(_,value)|value))
    }

    pub fn expect_error(&mut self,message:&str)->Result<(),String>{
        let index=exact_error(&self.failures,message)?;
        self.failures.remove(index);
        Ok(())
    }

    pub fn expect_failure(&mut self,header:&str,causes:&[&str])->Result<(),String>{
        let mut matches=self.messages.iter().enumerate().filter(|(_,line)|line.contains("/ERROR]")&&line.contains(header));
        let Some((index,line))=matches.next()else{return Err(format!("missing expected server rejection {header}"));};
        if matches.next().is_some()||self.failures.as_slice()!=[line.as_str()]{return Err(format!("unexpected server failures {:?}",self.failures));}
        for (offset,cause) in causes.iter().enumerate(){
            if !self.messages.get(index+offset+1).is_some_and(|s|s.ends_with(cause)){
                return Err(format!("missing rejection cause {cause}"));
            }
        }
        println!("Observed expected rejection {header} ({})",causes.join(", "));
        self.failures.remove(0);
        Ok(())
    }

    pub fn has(&self, text: &str) -> bool {
        self.messages.iter().any(|line| line.contains(text))
    }

    pub fn send(&mut self, command: &str) -> Result<(), String> {
        let console = self.child.stdin.as_mut().ok_or("server stdin closed")?;
        writeln!(console, "{command}").and_then(|_| console.flush()).map_err(|e| e.to_string())
    }

    pub fn assert_file(&self,input:&str)->Result<(),String>{
        let (file,content)=input.split_once(' ').ok_or("expected a plugin data path and text")?;
        let data=self.plugin_file(file)?;
        if !String::from_utf8(data).map_err(|e|e.to_string())?.contains(content){return Err(format!("{file} is missing {content:?}"));}
        Ok(())
    }

    pub fn plugin_file(&self,file:&str)->Result<Vec<u8>,String>{
        let root=self.world.0.join("plugins").canonicalize().map_err(|e|e.to_string())?;
        let path=root.join(file).canonicalize().map_err(|e|e.to_string())?;
        if !path.starts_with(root)||!path.is_file()||fs::metadata(&path).map_err(|e|e.to_string())?.len()>1<<20{return Err("expected a small file under plugins/".into());}
        fs::read(path).map_err(|e|format!("{file}: {e}"))
    }

    pub fn assert_chunks(&self, request: &str) -> Result<(), String> {
        let mut args = request.split_whitespace();
        let key = args.next().ok_or("expected dimension key")?;
        if !key.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c,b'_' | b'-' | b':')) {
            return Err(format!("invalid dimension {key}"));
        }
        let mut coordinate = || args.next().ok_or("expected chunk coordinate")?.parse::<i32>().map_err(|_| "invalid chunk coordinate");
        let (x0,z0,x1,z1) = (coordinate()?,coordinate()?,coordinate()?,coordinate()?);
        if x0 > x1 || z0 > z1 || x1.abs_diff(x0) > 255 || z1.abs_diff(z0) > 255 { return Err("invalid chunk range".into()); }
        let dir = calcite_world::dimension_folder(&self.world.0.join("world"),key).join("region");
        let mut storage = calcite_world::ChunkStorage::new(dir);
        let mut count = 0;
        for z in z0..=z1 {
            for x in x0..=x1 {
                let chunk = storage.read(x,z)?.ok_or_else(|| format!("{key} chunk {x},{z} was never saved"))?;
                let status = chunk.string("status").or_else(|| chunk.string("Status"));
                if status != Some("minecraft:full") {
                    return Err(format!("{key} chunk {x},{z} only reached {status:?}"));
                }
                count += 1;
            }
        }
        println!("Verified {count} saved chunks at full status in {key}");
        Ok(())
    }

    pub fn memory(&self) {
        if let Ok(status) = fs::read_to_string(format!("/proc/{}/status", self.child.id())) {
            for line in status.lines().filter(|s| s.starts_with("VmRSS:") || s.starts_with("VmHWM:")) {
                println!("{line}");
            }
        }
    }

    pub fn stop(&mut self) -> Result<(), String> {
        self.send("stop")?;
        let deadline = Instant::now() + Duration::from_secs(45);
        while Instant::now() < deadline {
            if let Some(status) = self.child.try_wait().map_err(|e| e.to_string())? {
                while let Ok(line) = self.output.recv() {
                    self.record(line);
                }
                for reader in self.readers.drain(..) {
                    reader.join().map_err(|_|"log reader panicked")?;
                }
                return if status.success() { Ok(()) } else { Err(format!("server ended with {status}")) };
            }
            if let Ok(line) = self.output.recv_timeout(Duration::from_millis(100)) {
                self.record(line);
            }
        }
        Err("server shutdown timed out".into())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[cfg(test)]
mod tests{
    use super::exact_error;

    #[test]
    fn requires_one_exact_diagnostic(){
        let expected="[Proxy] login rejected";
        let mut failures=vec!["panicked at login".to_string(),format!("[Server thread/ERROR]: {expected}")];
        assert_eq!(exact_error(&failures,expected),Ok(1));
        assert!(exact_error(&failures,"login rejected").is_err());
        assert!(exact_error(&failures,"[Proxy] login").is_err());
        assert!(exact_error(&failures,"panicked at login").is_err());
        failures.push(failures[1].clone());
        assert!(exact_error(&failures,expected).is_err());
    }
}
