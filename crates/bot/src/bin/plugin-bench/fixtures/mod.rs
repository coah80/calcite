mod actions;
mod bars;
mod class;
mod combat;
mod mobs;
mod messages;
mod wire;

use super::server::BenchDirectory;

pub fn run()->Result<(),String>{
    let directory=BenchDirectory::temporary().map_err(|e|e.to_string())?;
    combat::run(&directory.0).and_then(|_|mobs::run(&directory.0)).and_then(|_|actions::run(&directory.0)).and_then(|_|bars::run(&directory.0)).and_then(|_|messages::run(&directory.0)).and_then(|_|wire::run(&directory.0)).map_err(|e|e.to_string())
}
