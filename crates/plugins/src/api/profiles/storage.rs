use super::super::{CRAFT_SERVER,MINECRAFT_SERVER};
use crate::{Sender,java::arg};
use crate::vm::{Execution,Data,Member,Result,Value};

pub(in crate::api) const LIST:&str="net/minecraft/server/players/PlayerList";
pub(in crate::api) const DEDICATED:&str="net/minecraft/server/dedicated/DedicatedPlayerList";
pub(in crate::api) const STORAGE:&str="net/minecraft/world/level/storage/PlayerDataStorage";

impl Execution<'_>{
    fn native_user(&mut self,id:u128)->Result<Value>{
        if self.server()?.player_name(id).is_none(){return Ok(Value::Null);}
        let player=self.sender(Sender::Player(id))?;
        self.native_player(player)
    }

    pub(in crate::api) fn native_users(&mut self)->Result<Value>{
        let entries=self.server()?.online().into_iter().map(|id|self.native_user(id)).collect::<Result<Vec<_>>>()?;
        self.list(entries)
    }

    pub(in crate::api) fn player_storage(&mut self,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        let value=match (m.class,m.name){
            (CRAFT_SERVER,"getHandle")|(MINECRAFT_SERVER,"getPlayerList")=>self.named(DEDICATED,"players")?,
            (LIST|DEDICATED,"getServer")=>self.named(MINECRAFT_SERVER,"Calcite")?,
            (LIST|DEDICATED,"getPlayerCount")=>Value::Int(self.server()?.online().len() as i32),
            (LIST|DEDICATED,"getMaxPlayers")=>Value::Int(self.server()?.max_players()),
            (LIST|DEDICATED,"getPlayers")=>self.native_users()?,
            (LIST|DEDICATED,"isOp")=>self.server()?.is_op(self.id(self.field(arg(args,0)?,"id"))?).into(),
            (LIST|DEDICATED,"getPlayer")=>self.native_user(self.id(arg(args,0)?)?)?,
            (LIST|DEDICATED,"getPlayerByName")=>{
                let name=self.text(arg(args,0)?)?.to_owned();
                if let Some(id)=self.server_mut()?.profile_id(&name,true){self.native_user(id)?}else{Value::Null}
            }
            (LIST|DEDICATED,"getPlayerNames")=>{
                let server=self.server()?;
                let names=server.online().into_iter().filter_map(|id|server.player_name(id)).collect::<Vec<_>>();
                self.strings_array(names)?
            }
            (STORAGE,"getPlayerDir")=>{
                let dir=self.server()?.player_directory();
                self.allocate("java/io/File",Data::Text(dir.to_string_lossy().into_owned()))?
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
