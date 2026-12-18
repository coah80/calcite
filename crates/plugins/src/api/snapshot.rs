use std::sync::Arc;

use super::location::illegal;
use crate::java::arg;
use crate::vm::{Data, Execution, Member, Result, Value};
use crate::ChunkSnapshot;

pub(super) const CHUNK_SNAPSHOT: &str = "org/bukkit/ChunkSnapshot";

impl Execution<'_> {
    pub(super) fn snapshot_of(&self, chunk: Value) -> Option<Arc<dyn ChunkSnapshot>> {
        if let Data::Chunk(snap) = &self.object(chunk).ok()?.data {
            Some(snap.clone())
        } else {
            None
        }
    }

    pub(super) fn chunk_snapshot(&mut self, index:usize,x:i32,z:i32,args:&[Value])->Result<Value>{
        use Value::{Int, Long};
        self.charge(8192)?;
        let world=self.server()?.world(index).ok_or_else(||illegal("world unloaded"))?;
        let chunk=self.server_mut()?.snapshot(index,x,z).ok_or_else(||illegal("chunk unavailable"))?;
        let snapshot=self.allocate(CHUNK_SNAPSHOT,Data::Chunk(chunk))?;
        let name=self.string(world.name)?;
        for (key,value) in [
            ("world",name),("x",Int(x)),("z",Int(z)),("time",Long(world.time)),
            ("low",Int(world.min_y)),("high",Int(world.min_y+world.height)),
            ("height",args.first().copied().unwrap_or(Int(1))),
            ("biomes",args.get(1).is_some_and(|v|v.truth()).into()),
            ("light",args.get(3).copied().unwrap_or(Int(1))),
        ]{ self.put(snapshot,key,value)?; }
        Ok(snapshot)
    }

    pub(super) fn chunk_snapshot_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Int;
        self.yield_chunk_work()?;
        let Some(chunk)=self.snapshot_of(this) else{return Ok(None)};
        let low=self.field(this,"low").int()?;
        let high=self.field(this,"high").int()?;
        let coord=|i|->Result<i32>{
            let n=arg(args,i)?.int()?;
            if (0..16).contains(&n){Ok(n)}else{Err(illegal("coordinate outside chunk"))}
        };
        let require=|field|{
            if self.field(this,field).truth(){Ok(())}else{Err(illegal("data omitted when taking snapshot"))}
        };
        let result=match m.name{
            "getWorldName"=>self.field(this,"world"),
            "getX"=>self.field(this,"x"),
            "getZ"=>self.field(this,"z"),
            "getCaptureFullTime"=>self.field(this,"time"),
            "isSectionEmpty"=>chunk.empty(arg(args,0)?.int()?).into(),
            "getHighestBlockYAt"=>{
                require("height")?;
                Int(chunk.highest_y(coord(0)? as usize,coord(1)? as usize))
            }
            "getBlockType"|"getBlockData"|"getBlockSkyLight"|"getBlockEmittedLight"|"getBiome"=>{
                let pos=if m.name=="getBiome"&&args.len()==2{
                    [coord(0)?,0,coord(1)?]
                }else{
                    [coord(0)?,arg(args,1)?.int()?,coord(2)?]
                };
                if !(low..high).contains(&pos[1]){return Err(illegal("height outside world"));}
                match m.name {
                    "getBlockType"=>self.material(chunk.material(pos))?,
                    "getBlockData"=>self.block_data(chunk.state(pos))?,
                    "getBiome"=>{
                        require("biomes")?;
                        self.registry_entry("org/bukkit/block/Biome",chunk.biome(pos).ok_or_else(||illegal("unknown biome"))?)?
                    }
                    _=>{
                        require("light")?;
                        Int(chunk.light(pos,m.name=="getBlockSkyLight"))
                    }
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
