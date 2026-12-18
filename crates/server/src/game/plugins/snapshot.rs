use std::fmt;
use std::sync::Arc;
use calcite_plugins::{BlockState,ChunkSnapshot};
use calcite_world::{Chunk,Container,HeightmapKind,Kept,Palette,biome_registry};

struct Snapshot(Chunk);

pub(super) fn capture(chunk:&Chunk)->Arc<dyn ChunkSnapshot>{
    Arc::new(Snapshot(Chunk{
        x:chunk.x,z:chunk.z,min_y:chunk.min_y,
        sections:chunk.sections.clone(),
        sky_light:chunk.sky_light.clone(),block_light:chunk.block_light.clone(),
        heightmaps:chunk.heightmaps.clone(),
        block_entities:Vec::new(),kept:Kept::default(),
    }))
}

impl fmt::Debug for Snapshot{
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{
        f.debug_tuple("ChunkSnapshot").field(&self.0.x).field(&self.0.z).finish()
    }
}

fn bytes(data:&Container)->usize{
    let palette=if let Palette::Indirect(ids)=&data.palette{ids.capacity()*size_of::<u32>()}else{0};
    data.data.capacity()*size_of::<u64>()+palette
}

impl ChunkSnapshot for Snapshot{
    fn storage_size(&self)->usize{
        let chunk=&self.0;
        let sections=chunk.sections.iter().map(|s|size_of_val(s)+bytes(&s.blocks)+bytes(&s.biomes)).sum::<usize>();
        let heights=chunk.heightmaps.iter().map(|v|v.capacity()*size_of::<u64>()).sum::<usize>();
        let light=chunk.sky_light.iter().chain(&chunk.block_light).flatten().map(|v|v.len()).sum::<usize>();
        size_of::<Self>()+sections+heights+light
    }

    fn min_y(&self)->i32{self.0.min_y}
    fn height(&self)->i32{(self.0.sections.len() as i32)*16}
    fn block_state_id(&self,[x,y,z]:[i32;3])->u16{self.0.block(x as usize,y,z as usize).id()}
    fn state(&self,[x,y,z]:[i32;3])->BlockState{
        super::worlds::describe_block(self.0.block(x as usize,y,z as usize))
    }
    fn material(&self,[x,y,z]:[i32;3])->&'static str{
        self.0.block(x as usize,y,z as usize).block().name()
    }
    fn biome(&self,pos:[i32;3])->Option<&'static str>{
        biome_registry().get(self.0.biome(pos) as usize).copied()
    }
    fn quart_biome(&self,section_index:usize,qx:usize,qy:usize,qz:usize)->Option<&'static str>{
        if section_index>=self.0.sections.len(){return None;}
        let y=self.0.min_y+(section_index as i32)*16+(qy as i32)*4;
        biome_registry().get(self.0.biome([(qx*4) as i32,y,(qz*4) as i32]) as usize).copied()
    }
    fn heightmap_raw(&self,kind:&str)->Option<Vec<i64>>{
        let key=kind.strip_suffix("_WG").unwrap_or(kind);
        let kind=HeightmapKind::ALL.into_iter().find(|k|k.key()==key)?;
        Some(self.0.heightmap(kind).iter().map(|&w|w as i64).collect())
    }
    fn highest_y(&self,x:usize,z:usize)->i32{
        self.0.height(HeightmapKind::MotionBlocking,x,z)
    }
    fn empty(&self,section:i32)->bool{
        super::worlds::section_empty(&self.0,section)
    }
    fn light(&self,[x,y,z]:[i32;3],sky:bool)->i32{
        let layer=if sky{&self.0.sky_light}else{&self.0.block_light};
        let section=((y-self.0.min_y)>>4)+1;
        let Some(Some(bytes))=layer.get(section as usize) else{return 0};
        let index=(((y&15)<<8)|(z<<4)|x) as usize;
        i32::from((bytes[index>>1]>>(4*(index&1)))&15)
    }
}
