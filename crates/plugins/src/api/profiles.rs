mod identity;
mod textures;
mod skull;
pub(super) use textures::{TEXTURES,MODEL};
pub(super) mod auth;
pub(super) mod storage;
pub(super) use identity::{PROFILE,PROPERTY,API_PROFILE};
pub(super) use skull::{PROFILE_COMPONENT,RESOLVABLE,RESOLVABLE_BUILDER};

use super::PLAYER;
use crate::{Sender,Plugins,Server};
const GAME_MODE:&str="org/bukkit/GameMode";
const MODE_CHANGE:&str="org/bukkit/event/player/PlayerGameModeChangeEvent";

impl Plugins {
    pub fn cancel_mode_change(&mut self,server:&mut dyn Server,id:u128,mode:&str)->bool{
        self.event(server,MODE_CHANGE,|exec,event|{
            let player=exec.sender(Sender::Player(id))?;
            let mode=exec.enum_value(GAME_MODE,&mode.to_ascii_uppercase())?;
            exec.mode_change(event,player,mode)
        })
    }
}
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const OFFLINE:&str="org/bukkit/craftbukkit/CraftOfflinePlayer";
pub(super) const OFFLINE_API:&str="org/bukkit/OfflinePlayer";
const PERMISSION_LEVEL: &str = "net/minecraft/server/permissions/PermissionLevel";
const PERMISSION_SET: &str = "net/minecraft/server/permissions/LevelBasedPermissionSet";
const IDENTITY:&str="net/minecraft/server/players/NameAndId";

impl Execution<'_>{
    fn mode_change(&mut self,event:Value,player:Value,mode:Value)->Result<bool>{
        self.put(event,"player",player)?;
        self.put(event,"newMode",mode)?;
        self.fire(event)?;
        Ok(self.cancelled(event))
    }

    pub(super) fn offline_profile(&mut self,id:u128,name:Option<String>)->Result<Value>{
        if self.server()?.player_name(id).is_some(){return self.sender(Sender::Player(id));}
        let player=self.allocate(OFFLINE,Data::Id(id))?;
        if let Some(name)=name{
            let name=self.string(name)?;
            self.put(player,"profileName",name)?;
        }
        Ok(player)
    }

    pub(super) fn name_and_id(&mut self,id:Value,name:Value)->Result<Value>{
        let identity=self.new_object(IDENTITY)?;
        self.put(identity,"id",id)?;
        self.put(identity,"name",name)?;
        Ok(identity)
    }

    pub(super) fn profiles(&mut self,m:Member<'_>,this:Value,args:&[Value],server:bool)->Result<Option<Value>>{
        use Value::Null;
        if m.class==TEXTURES||self.vm.heap.class(this).ok()==Some(TEXTURES){return self.texture_api(m,this,args);}
        if matches!(m.class,PROPERTY|PROFILE|API_PROFILE)||matches!(self.vm.heap.class(this).ok(),Some(PROFILE|PROPERTY))
            ||server&&matches!(m.name,"createProfile"|"createProfileExact"|"createPlayerProfile")||m.name=="getPlayerProfile"&&self.vm.heap.class(this).is_ok_and(|s|matches!(s,PLAYER|OFFLINE)){
            return self.profile_identity(m,this,args);
        }
        let value=match m.name{
            "nameAndId" if matches!(m.class, super::inventory::NMS_PLAYER | "net/minecraft/world/entity/player/Player") => {
                let profile = self.game_profile(this)?;
                self.name_and_id(self.field(profile, "id"), self.field(profile, "name"))?
            }
            "getProfilePermissions" if m.class == super::MINECRAFT_SERVER => {
                let id = self.id(self.field(arg(args, 0)?, "id"))?;
                let level = self.server()?.op_level(id);
                let permissions = self.new_object(PERMISSION_SET)?;
                let value = self.enum_at(PERMISSION_LEVEL, i32::from(level))?;
                self.put(permissions, "level", value)?;
                permissions
            }
            "level" if m.class == PERMISSION_SET => self.field(this, "level"),
            "isEqualOrHigherThan" if m.class == PERMISSION_LEVEL => {
                (self.field(this, "ordinal").int()? >= self.field(arg(args, 0)?, "ordinal").int()?).into()
            }
            "<init>" if m.class==IDENTITY=>{
                let (id,name)=match args{
                    [id,name]=>(*id,*name),
                    [profile]=>(self.field(*profile,"id"),self.field(*profile,"name")),
                    _=>return Ok(None),
                };
                self.put(this,"id",id)?;
                self.put(this,"name",name)?;
                Null
            }
            "id"|"name" if m.class==IDENTITY=>self.field(this,m.name),
            "<init>" if m.class==OFFLINE=>{
                let identity=arg(args,1)?;
                self.object_mut(this)?.data=Data::Id(self.id(self.field(identity,"id"))?);
                self.put(this,"profileName",self.field(identity,"name"))?;
                Null
            }
            "setPlayerProfile"|"refreshPlayer" if self.vm.heap.class(this).ok()==Some(PLAYER)=>{
                let id=self.id(this)?;
                let properties=if m.name=="refreshPlayer"{
                    self.server_mut()?.profile_properties(id)
                }else{
                    let profile=arg(args,0)?;
                    self.object(profile)?;
                    self.profile_values(profile)?
                };
                if !self.server_mut()?.set_profile_properties(id,properties){
                    return Err(Fault::new("java/lang/IllegalArgumentException","unavailable player or invalid profile properties"));
                }
                self.put(this,"gameProfile",Null)?;
                Null
            }
            "getProfile" if m.class==PLAYER=>self.game_profile(this)?,
            "getOfflinePlayer"|"getOfflinePlayerIfCached" if server=>{
                let lookup=arg(args,0)?;
                if let Ok(id)=self.id(lookup){
                    self.offline_profile(id,None)?
                }else{
                    let name=self.text(lookup)?.to_owned();
                    if name.trim().is_empty(){return Err(Fault::new("java/lang/IllegalArgumentException","empty player name"));}
                    let Some(id)=self.server_mut()?.profile_id(&name,m.name.ends_with("IfCached")) else{return Ok(Some(Null))};
                    let name=self.server_mut()?.profile_name(id).or(Some(name));
                    self.offline_profile(id,name)?
                }
            }
            "matchPlayer" if server=>{
                let text=self.text(arg(args,0)?)?.to_ascii_lowercase();
                let game=self.server()?;
                let mut matches=Vec::new();
                for id in game.online(){
                    let Some(name)=game.player_name(id) else{continue;};
                    if name.eq_ignore_ascii_case(&text){matches.clear();matches.push(id);break;}
                    if name.to_ascii_lowercase().contains(&text){matches.push(id);}
                }
                let players=matches.into_iter().map(|id|self.sender(Sender::Player(id))).collect::<Result<_>>()?;
                self.list(players)?
            }
            "getPlayer" | "getPlayerExact" if server=>{
                let input=arg(args,0)?;
                let game=self.server()?;
                let found=if let Ok(id)=self.id(input){
                    game.player_name(id).map(|_|id)
                }else{
                    let name=self.text(input)?.to_lowercase();
                    game.online().into_iter().filter_map(|id|{
                        let candidate=game.player_name(id)?.to_lowercase();
                        (candidate==name||m.name=="getPlayer"&&candidate.starts_with(&name)).then_some((candidate.len(),id))
                    }).min().map(|item|item.1)
                };
                match found{Some(id)=>self.sender(Sender::Player(id))?,None=>Null}
            }
            "getOfflinePlayers" if server=>{
                let mut ids=self.server()?.saved_players();
                ids.extend(self.server()?.online());
                ids.sort_unstable();
                ids.dedup();
                self.charge(128+ids.len())?;
                let players=ids.into_iter().map(|id|self.offline_profile(id,None)).collect::<Result<_>>()?;
                self.allocate("[Lorg/bukkit/OfflinePlayer;",Data::Values(players))?
            }
            "getNewGameMode" if m.class==MODE_CHANGE=>self.field(this,"newMode"),
            _ if !matches!(self.vm.heap.class(this).ok(),Some(OFFLINE|PLAYER))=>return Ok(None),
            "canSee" => self.server()?.can_see(self.id(this)?, self.id(arg(args, 0)?)?).into(),
            "hideEntity" | "hidePlayer" | "showEntity" | "showPlayer" => {
                let (owner, entity) = match args {
                    [entity] => (self.principal, *entity),
                    [plugin, entity] if self.is_plugin(*plugin) => (self.module(*plugin), *entity),
                    _ => return Err(Fault::new("java/lang/IllegalArgumentException","expected plugin and entity")),
                };
                let viewer = self.id(this)?;
                let subject = self.id(entity)?;
                let hidden = m.name.starts_with("hide");
                if self.server_mut()?.set_hidden(viewer, subject, owner, hidden) {
                    let class = if hidden { "org/bukkit/event/player/PlayerHideEntityEvent" }
                        else { "org/bukkit/event/player/PlayerShowEntityEvent" };
                    if self.vm.listens(class) {
                        let event = self.new_object(class)?;
                        self.put(event, "player", this)?;
                        self.put(event, "entity", entity)?;
                        self.fire(event)?;
                    }
                }
                Null
            }
            "getGameMode"|"getPreviousGameMode"=>{
                match self.server()?.game_mode(self.id(this)?,m.name=="getPreviousGameMode"){
                    Some(mode)=>self.enum_value(GAME_MODE,&mode.to_ascii_uppercase())?,
                    None=>Null,
                }
            }
            "setGameMode"=>{
                let id=self.id(this)?;
                let mode=arg(args,0)?;
                let name=self.text(mode)?.to_owned();
                if self.vm.listens(MODE_CHANGE) && !self.server()?.game_mode(id,false).is_some_and(|n|n.eq_ignore_ascii_case(&name)) {
                    let event=self.new_object(MODE_CHANGE)?;
                    if self.mode_change(event,this,mode)? {return Ok(Some(Null));}
                }
                self.server_mut()?.set_mode(id,&name);
                Null
            }
            "getAffectsSpawning"=>self.server()?.affects_spawning(self.id(this)?).into(),
            "setAffectsSpawning"=>{
                let id=self.id(this)?;
                self.server_mut()?.set_affects_spawning(id,arg(args,0)?.truth());
                Null
            }
            "getUniqueId"=>self.uuid(self.id(this)?)?,
            "getName" if self.vm.heap.class(this)?==OFFLINE=>{
                let id=self.id(this)?;
                if let Some(name)=self.server_mut()?.profile_name(id){self.string(name)?}else{self.field(this,"profileName")}
            }
            "getPlayer"=>{
                let id=self.id(this)?;
                if self.server()?.player_name(id).is_some(){self.sender(Sender::Player(id))?}else{Null}
            }
            "isOnline" | "isConnected"=>(!self.field(this,"disconnected").truth()&&self.server()?.player_name(self.id(this)?).is_some()).into(),
            "hasPlayedBefore"=>self.server()?.has_played_before(self.id(this)?).into(),
            "isBanned"=>self.server()?.is_banned(self.id(this)?).into(),
            "setWhitelisted"|"setOp"=>{
                let id=self.id(this)?;
                let name=self.server_mut()?.profile_name(id)
                    .or_else(||self.text(self.field(this,"profileName")).ok().map(str::to_owned)).unwrap_or_default();
                let enabled=arg(args,0)?.truth();
                if m.name=="setOp"{self.server_mut()?.set_op(id,name,enabled);}
                else{self.server_mut()?.set_whitelisted(id,name,enabled);}
                Null
            }
            "isWhitelisted"=>self.server()?.is_whitelisted(self.id(this)?).into(),
            "isOp"=>self.server()?.is_op(self.id(this)?).into(),
            "getLastPlayed"|"getLastSeen"|"getFirstPlayed"=>{
                self.charge(128)?;
                Value::Long(self.server()?.played_time(self.id(this)?,m.name=="getFirstPlayed").unwrap_or_default())
            }
            "getLocation" if self.vm.heap.class(this)?==OFFLINE=>{
                self.charge(8192)?;
                if let Some(location)=self.server()?.saved_location(self.id(this)?){self.location_object(location,None)?}else{Null}
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
