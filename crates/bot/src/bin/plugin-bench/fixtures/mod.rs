mod nethernet;
mod tcp;
mod local;
mod primitives;
mod profiles;
mod files;
mod datagram;
mod actions;
mod bars;
mod class;
mod combat;
mod mobs;
mod messages;
mod wire;

use super::server::BenchDirectory;

pub fn run(cloudburst:Option<&std::path::Path>)->Result<(),String>{
    super::nethernet::fixture().map_err(|e|e.to_string())?;
    let directory=BenchDirectory::temporary().map_err(|e|e.to_string())?;
    if let Some(jar)=cloudburst{nethernet::run(&directory.0,jar).map_err(|e|e.to_string())?;}
    if let Some(jar)=cloudburst{datagram::run(&directory.0,Some(jar)).map_err(|e|e.to_string())?;}
    tcp::run(&directory.0).map_err(|e|e.to_string())?;
    profiles::run(&directory.0).map_err(|e|e.to_string())?;
    primitives::run(&directory.0).map_err(|e|e.to_string())?;
    files::run(&directory.0).map_err(|e|e.to_string())?;
    datagram::run(&directory.0,None).and_then(|_|combat::run(&directory.0)).and_then(|_|mobs::run(&directory.0)).and_then(|_|actions::run(&directory.0)).and_then(|_|bars::run(&directory.0)).and_then(|_|messages::run(&directory.0)).and_then(|_|wire::run(&directory.0)).map_err(|e|e.to_string())
}
