use std::fs::{self, File};
use std::path::Path;
use std::rc::Rc;

use calcite_gamefiles::{GAME_SHA256, VERSION, game_jar};
use calcite_http::artifacts::CENTRAL;
use sha2::{Digest, Sha256};

use super::{Server, corpus, exercise, raknet, server::BenchDirectory, setup, suite};

const INPUTS: &[&str] = &[
    "geyser",
    "floodgate",
    "floodgatedb",
    "viaversion",
    "viabackwards",
    "hurricane",
    "worldedit",
    "veinminer",
    "emoteoffhand",
    "thirdpartycosmetics",
    "geyseroptionalpack",
    "geyserintegratedpack",
];

fn initialize(world: &BenchDirectory) -> Result<(), String> {
    let binary = Server::executable().map_err(|e| e.to_string())?;
    fs::copy(&binary, world.0.join(binary.file_name().ok_or("missing server name")?))
        .map_err(|e| format!("copy {}: {e}", binary.display()))?;
    let output = Server::clean_command(world).output().map_err(|e| e.to_string())?;
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if !output.status.success() || log.contains("/ERROR]") || !log.contains("agree to the EULA") {
        return Err(format!("first launch {}: {log}", output.status));
    }
    let read = |name| fs::read_to_string(world.0.join(name)).map_err(|e| format!("{name}: {e}"));
    if !read("eula.txt")?.lines().any(|s| s == "eula=false")
        || !read("server.properties")?.contains("server-port=")
        || game_jar(&world.0).exists()
    {
        return Err("expected fresh settings and no game jar before consent".into());
    }
    println!("First launch exited with eula=false and server.properties");
    Ok(())
}

fn verify_install(world: &BenchDirectory) -> Result<(), String> {
    let path = game_jar(&world.0);
    let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let digest: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    if digest != GAME_SHA256 {
        return Err(format!("unexpected game jar SHA-256 {digest}"));
    }
    if !world.0.join("plugins").is_dir() {
        return Err("server did not create plugins/".into());
    }
    println!("Mojang bundle verified by server, extracted {VERSION} SHA-256 {digest}");
    Ok(())
}

pub(super) fn run(dir: &Path) -> Result<(), String> {
    let world = Rc::new(BenchDirectory::temporary().map_err(|e| e.to_string())?);
    initialize(&world)?;
    let address = Server::local_address()?;
    world.configure(address.port()).map_err(|e| e.to_string())?;
    let mut vanilla = Server::boot(world.clone(), 0, address, true)?;
    vanilla.stop()?;
    vanilla.validate()?;
    if !vanilla.has(&format!("Downloading the official {VERSION} server from Mojang")) {
        return Err("missing official server download".into());
    }
    drop(vanilla);
    verify_install(&world)?;
    let manifest = corpus::manifest();
    let mut jars = Vec::new();
    let mut extras = Vec::new();
    let mut libraries = Vec::new();
    for name in suite::dependencies(&manifest, INPUTS)? {
        let plugin = &manifest[name];
        match plugin.destination {
            None => jars.push(plugin.verified(dir)?),
            Some(path) if path.starts_with(".libraries/") => libraries.push(plugin),
            Some(path) => extras.push((plugin.verified(dir)?, path)),
        }
    }
    world.install(&jars, &extras).map_err(|e| e.to_string())?;
    let plugins = world.0.join("plugins");
    let (port, config) = raknet::configuration().map_err(|e| e.to_string())?;
    setup::prepare(
        &plugins,
        &[
            &format!("configure Geyser-Spigot {config}"),
            "configure Geyser-Spigot debug-mode: true",
            "configure Geyser-Spigot advanced:",
            "configure Geyser-Spigot   bedrock:",
            "configure Geyser-Spigot     validate-bedrock-login: false",
            "setting floodgate.jar floodgate/config.yml player-link.enable-own-linking: true",
            "setting floodgate.jar floodgate/config.yml player-link.enable-global-linking: false",
        ],
    )
    .map_err(|e| e.to_string())?;
    let cache = plugins.join("Veinminer/.libraries");
    for file in [
        plugins.join("network.yml"),
        plugins.join(".libraries"),
        world.0.join(".vanilla"),
        cache.clone(),
    ] {
        if file.try_exists().map_err(|e| e.to_string())? {
            return Err(format!("unexpected seed {}", file.display()));
        }
    }
    let server = Server::boot(world, jars.len(), address, true)?;
    server.validate()?;
    if libraries.is_empty() {
        return Err("missing Maven dependencies".into());
    }
    for library in &libraries {
        let path = cache.join(library.url.strip_prefix(CENTRAL).ok_or("expected Maven Central URL")?);
        library.verify(File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?)?;
    }
    println!("Verified {} live Maven Central downloads with SHA-512", libraries.len());
    exercise(
        server,
        Some(port),
        &[
            "expect console Local injection succeeded!",
            "expect console Loaded EmoteOffhand!",
            "expect console Enabled extension EmoteOffhand",
            "expect console Enabled extension ThirdPartyCosmetics",
            "expect console Loaded 2 extension(s)",
            "expect console Bamboo collision hack enabled.",
            "await console Finished mapping loading",
            "raknet 2259 0",
            "join Sam",
            "expect Sam veinminer:join",
            "console op Sam",
            "Sam //pos1 10,-60,10",
            "expect Sam First position set",
            "Sam //pos2 11,-60,10",
            "expect Sam Second position set",
            "Sam //set stone",
            "expect Sam Operation completed (2 blocks affected)",
            "console execute if block 10 -60 10 minecraft:stone if block 11 -60 10 minecraft:stone run say verified-edit",
            "expect Sam verified-edit",
            "Sam /veinminer toggle",
            "expect Sam Veinminer functions disabled",
            "bedrock-join 2259 BedrockUser",
            "expect Sam .BedrockUser joined the game",
            "BedrockUser /list",
            "expect BedrockUser There are 2 of a max of 20 players online",
            "expect BedrockUser Sam",
            "expect BedrockUser .BedrockUser",
            "Sam /list",
            "expect Sam There are 2 of a max of 20 players online",
            "expect Sam .BedrockUser",
            "Sam hello from Java",
            "expect BedrockUser hello from Java",
            "BedrockUser hello from Bedrock",
            "expect Sam hello from Bedrock",
            "quit BedrockUser",
            "await Sam .BedrockUser left the game",
            "quit Sam",
        ],
    )?;
    println!("Mojang discovery and encrypted Bedrock login succeeded");
    println!("standalone passed, clean shutdown");
    Ok(())
}
