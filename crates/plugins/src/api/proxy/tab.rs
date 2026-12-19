use super::players::V_PLAYER;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use crate::{EntityPacket,ProfileEntry};

const TAB:&str="com/velocitypowered/api/proxy/player/TabList";
const INTERNAL:&str="com/velocitypowered/proxy/tablist/InternalTabList";
const KEYED:&str="com/velocitypowered/proxy/tablist/KeyedVelocityTabList";
const MODERN:&str="com/velocitypowered/proxy/tablist/VelocityTabList";
const ENTRY:&str="com/velocitypowered/api/proxy/player/TabListEntry";
const BUILDER:&str="com/velocitypowered/api/proxy/player/TabListEntry$Builder";

pub(super) fn native(class:&str)->bool{matches!(class,TAB|INTERNAL|KEYED|MODERN|ENTRY|BUILDER)}
pub(super) fn assignable(name:&str,target:&str)->bool{
    matches!((name,target),(KEYED|MODERN,INTERNAL|TAB)|(INTERNAL,TAB))
}

impl Execution<'_>{
    fn tab_packet(&mut self,tab:Value,packet:EntityPacket)->Result<()>{
        let viewer=self.id(self.field(tab,"player"))?;
        if !self.server_mut()?.entity_packets(viewer,vec![packet],false){
            return Err(Fault::invalid("cannot update tab list"));
        }
        Ok(())
    }

    fn update_tab_entry(&mut self,entry:Value,actions:u8)->Result<()>{
        let tab=self.field(entry,"tabList");
        let profile=self.field(entry,"profile");
        let uuid=self.id(self.field(profile,"id"))?;
        let name=self.text(self.field(profile,"name"))?.to_owned();
        if name.encode_utf16().count()>16{return Err(Fault::invalid("invalid profile name"));}
        let display=self.field(entry,"displayName");
        let record=ProfileEntry{uuid,name,properties:self.profile_values(profile)?,
            listed:self.field(entry,"listed").truth(),mode:self.field(entry,"gameMode").int()?,
            latency:self.field(entry,"latency").int()?,order:self.field(entry,"listOrder").int()?,
            hat:self.field(entry,"showHat").truth(),display_name:if display==Value::Null{None}else{Some(self.message(display)?)}};
        self.tab_packet(tab,EntityPacket::PlayerInfo(actions,vec![record]))
    }

    pub(super) fn velocity_tab(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (V_PLAYER,"getTabList")=>{
                let cached=self.field(this,"tabList");
                if cached!=Null{return Ok(Some(cached));}
                let version=self.player_protocol(this)?;
                let protocol=self.virtual_call(version,"getProtocol","()I",&[])?.int()?;
                let tab=self.new_object(if protocol>=761{MODERN}else{KEYED})?;
                let entries=self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?;
                self.put(this,"tabList",tab)?;
                self.put(tab,"player",this)?;
                self.put(tab,"entries",entries)?;
                tab
            }
            (TAB|INTERNAL|KEYED|MODERN|V_PLAYER,"setHeaderAndFooter"|"clearHeaderAndFooter"|"sendPlayerListHeaderAndFooter"|"sendPlayerListHeader"|"sendPlayerListFooter"|"getHeader"|"getFooter")=>{
                let player=if m.class==V_PLAYER{this}else{self.field(this,"player")};
                let name=match m.name{
                    "getHeader"=>"playerListHeader","getFooter"=>"playerListFooter",
                    "setHeaderAndFooter"|"clearHeaderAndFooter"=>"sendPlayerListHeaderAndFooter",
                    other=>other
                };
                let input=if m.name=="clearHeaderAndFooter"{&[Null,Null][..]}else{args};
                return self.player_list(Member::new(m.class,name,m.descriptor),self.field(player,"sender"),input);
            }
            (TAB|INTERNAL|KEYED|MODERN,name)=>{
                let entries=self.field(this,"entries");
                match name{
                    "addEntry"=>{
                        let entry=first()?;
                        let key=self.field(self.field(entry,"profile"),"id");
                        if self.field(entry,"tabList")!=this||self.virtual_call(entries,"containsKey","(Ljava/lang/Object;)Z",&[key])?.truth(){
                            return Err(Fault::new("java/lang/IllegalArgumentException","invalid or duplicate tab entry"));
                        }
                        self.update_tab_entry(entry,0xfd)?;
                        self.map_put(entries,key,entry)?;
                        self.put(entry,"active",true.into())?;
                        Null
                    }
                    "containsEntry"=>self.virtual_call(entries,"containsKey","(Ljava/lang/Object;)Z",&[first()?])?,
                    "getEntry"|"removeEntry"=>{
                        let entry=self.virtual_call(entries,"get","(Ljava/lang/Object;)Ljava/lang/Object;",&[first()?])?;
                        if name=="removeEntry"&&entry!=Null{
                            self.tab_packet(this,EntityPacket::PlayerRemove(vec![self.id(first()?)?]))?;
                            self.virtual_call(entries,"remove","(Ljava/lang/Object;)Ljava/lang/Object;",&[first()?])?;
                            self.put(entry,"active",false.into())?;
                        }
                        self.boxed("java/util/Optional",entry)?
                    }
                    "getEntries"=>self.virtual_call(entries,"values","()Ljava/util/Collection;",&[])?,
                    "clearAll"=>{
                        let items=self.map_items(entries)?;
                        let ids=items.iter().map(|&(key,_)|self.id(key)).collect::<Result<_>>()?;
                        self.tab_packet(this,EntityPacket::PlayerRemove(ids))?;
                        for (_,entry) in items{self.put(entry,"active",false.into())?;}
                        self.virtual_call(entries,"clear","()V",&[])?
                    }
                    _=>return Ok(None)
                }
            }
            (ENTRY,"builder")=>{
                let builder=self.new_object(BUILDER)?;
                for key in ["gameMode","latency","listOrder","listed","showHat"]{
                    self.put(builder,key,Int(i32::from(matches!(key,"listed"|"showHat"))))?;
                }
                builder
            }
            (BUILDER,"build")=>{
                self.object(self.field(this,"tabList"))?;
                self.object(self.field(this,"profile"))?;
                self.copy_object(this,ENTRY)?
            }
            (BUILDER,key @ ("profile"|"tabList"|"chatSession"|"displayName"|"gameMode"|"latency"|"listOrder"|"listed"|"showHat"))=>{
                self.put(this,key,first()?)?;
                this
            }
            (ENTRY,"getDisplayNameComponent")=>self.boxed("java/util/Optional",self.field(this,"displayName"))?,
            (ENTRY,name)=>{
                let (key,mask)=match name.trim_start_matches("get").trim_start_matches("set").trim_start_matches("is"){
                    "Profile"=>("profile",1),"TabList"=>("tabList",0),"ChatSession"=>("chatSession",2),
                    "GameMode"=>("gameMode",4),"Listed"=>("listed",8),"Latency"=>("latency",16),
                    "DisplayName"=>("displayName",32),"ListOrder"=>("listOrder",64),"ShowHat"=>("showHat",128),
                    _=>return Ok(None)
                };
                if name.starts_with("set"){
                    self.put(this,key,first()?)?;
                    if self.field(this,"active").truth(){self.update_tab_entry(this,mask)?;}
                    this
                }else{self.field(this,key)}
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
