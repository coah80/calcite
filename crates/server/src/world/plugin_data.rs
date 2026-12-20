use std::path::Path;
use std::sync::Arc;
use calcite_nbt::{Compound,Tag};
use calcite_world::{read_saved_file,write_named_saved_data,SavedFile};

use super::{Level,Slot};

const NAME:&str="persistent_data";
const NAMESPACE:&str="calcite";

#[derive(Default)]
pub struct WorldData {
    pub values:Compound,
    dirty:bool,
    unreadable:bool,
}

impl WorldData {
    pub(super) fn read(folder:&Path,world:&Path)->Self {
        match read_saved_file(folder,NAMESPACE,NAME) {
            SavedFile::Read(Some(Tag::Compound(values)))=>Self{values,..Self::default()},
            SavedFile::Missing=>{
                let path=world.join("level.dat");
                let Ok(Some(root))=calcite_world::read_nbt_file(&path,calcite_nbt::Accounter::uncompressed_quota())
                    else{return Self::default()};
                let values=root.compound("Data").and_then(|data|data.compound("BukkitValues"))
                    .or_else(||root.compound("BukkitValues"));
                values.map_or_else(Self::default,|values|Self{values:values.clone(),dirty:true,unreadable:false})
            }
            _=>{
                crate::log::warn("Could not read persistent plugin data for this dimension. Writes are disabled to preserve the file.");
                Self{unreadable:true,..Self::default()}
            }
        }
    }

    pub fn set(&mut self,values:Compound)->bool{
        if self.unreadable{return false;}
        self.values=values;
        self.dirty=true;
        true
    }

    pub fn save_if_dirty(&mut self,folder:&Path)->std::io::Result<()>{
        if self.dirty{
            write_named_saved_data(folder,NAMESPACE,NAME,self.values.clone())?;
            self.dirty=false;
        }
        Ok(())
    }
}

impl Level {
    pub fn set_chunk_values(&mut self,pos:(i32,i32),data:Compound)->bool{
        let Some(Slot::Loaded{chunk,..})=self.chunks.get_mut(&pos)else{return false;};
        Arc::make_mut(chunk).kept.plugin_values=(!data.is_empty()).then(||Box::new(data));
        self.mark_unsaved(pos);
        true
    }

    pub fn set_tile_values(&mut self,pos:[i32;3],data:Compound)->bool{
        let Some(tile)=self.block_entity_mut(pos)else{return false;};
        tile.plugin_values=(!data.is_empty()).then(||Box::new(data));
        self.mark_unsaved((pos[0]>>4,pos[2]>>4));
        true
    }
}
