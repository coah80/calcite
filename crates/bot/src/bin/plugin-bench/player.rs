use std::net::SocketAddr;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use calcite_bot::session::{Session, teleported};
use calcite_data::packets::play::{clientbound, serverbound};
use calcite_protocol::PacketWriter;
use calcite_nbt::{Accounter, Tag, read_any_prefix};
use calcite_protocol::Reader;
use calcite_protocol::play::{self, ChatMessage, LastSeenUpdate, Position};

pub struct Player {
    session: Session,
    position: Option<Position>,
    messages: Vec<String>,
    entities: std::collections::HashMap<i32, (u128, &'static str)>,
    hands: std::collections::HashMap<i32, [String; 2]>,
    name: String,
    sequence: i32,
    entity_id:i32,
    loading:bool,
    sneaking: bool,
    pub(super) voice:Option<std::net::UdpSocket>,
    menu: i32,
    state: i32,
}

impl Player {
    pub fn login(address: SocketAddr, name: &str,protocol:i32,host:String) -> Result<Self, String> {
        let mut player = Self {
            session: Session::login_host(address,name,2,25.0,protocol,host)?,
            position: None,
            messages: Vec::new(),
            entities: Default::default(),
            hands: Default::default(),
            name: name.into(),
            sequence: 0,
            entity_id:0,
            loading:true,
            sneaking: false,
            voice:None,
            menu: 0,
            state: 0,
        };
        let deadline = Instant::now() + Duration::from_secs(25);
        while player.position.is_none() {
            if Instant::now() > deadline { return Err(format!("{name} login timed out")); }
            player.poll(Duration::from_millis(50))?;
        }
        let (uuid,assigned)=player.session.profile.as_ref().ok_or("missing login profile")?;
        player.name=assigned.clone();
        player.record(format!("logged in as {assigned} {uuid:032x}"));
        Ok(player)
    }

    pub fn name(&self)->&str{&self.name}

    pub fn quit(self)->Result<(),String>{
        self.session.client.disconnect(Duration::from_secs(3)).map_err(|error|error.to_string())
    }

    pub fn wait_kick(mut self)->Result<String,String>{
        let end=Instant::now()+Duration::from_secs(6);
        while Instant::now()<end{
            if let Err(reason)=self.poll(Duration::from_millis(40)){
                if reason.starts_with("kicked "){return Ok(reason);}
                return Err(reason);
            }
        }
        Err(format!("{} stayed connected",self.name))
    }

    pub fn clear(&mut self) {
        self.messages.clear();
    }

    pub fn token_after(&self, prefix: &str) -> Option<&str> {
        self.messages.iter().find_map(|line| line.split_once(prefix)?.1.split_whitespace().next())
    }

    pub fn has(&self, text: &str) -> bool {
        self.messages.iter().any(|m| m.contains(text))
    }

    fn record(&mut self, message: String) {
        println!("[{}] {message}", self.name);
        self.messages.push(message);
    }

    pub fn entity_id(&self)->i32{self.entity_id}

    pub fn interact(&mut self,op:&str,target:&str,player:Option<i32>)->Result<(),String>{
        let selected=player.or_else(||self.entities.iter().filter_map(|(&id,(_,kind))|(*kind==target).then_some(id)).min())
            .filter(|id|self.entities.contains_key(id)).ok_or_else(||format!("{} cannot see {target}",self.name))?;
        if op=="attack"{return self.session.send(&play::attack(selected));}
        self.session.send(&play::interact(&play::InteractRequest{
            entity:selected,hand:i32::from(op=="offhand"),location:[0.,0.75,0.],secondary:self.sneaking,
        }))
    }

    pub fn send(&mut self, input: &str) -> Result<(), String> {
        if let Some(command) = input.strip_prefix('/') {
            self.session.send(&play::chat_command(command))
        } else if matches!(input,"sneak"|"stand"){
            self.sneaking=input=="sneak";
            self.session.send(&play::player_input(self.sneaking))
        } else if let Some(slot)=input.strip_prefix("slot "){
            self.session.send(&play::set_carried_item(slot.parse().map_err(|_|"expected a hotbar slot")?))
        } else if matches!(input,"sprint"|"walk"){
            let action=if input=="sprint"{play::PlayerAction::StartSprinting}else{play::PlayerAction::StopSprinting};
            self.session.send(&play::player_command(self.entity_id,action))
        } else if matches!(input,"fly"|"land"){
            self.session.send(&play::player_abilities_request(input=="fly"))
        } else if input=="respawn"{
            self.session.send(&play::client_command(play::PERFORM_RESPAWN))
        } else if let Some(destination)=input.strip_prefix("move "){
            let target=destination.split_whitespace().map(str::parse::<f64>).collect::<Result<Vec<_>,_>>().map_err(|err|err.to_string())?;
            if !matches!(target.len(),3|5){return Err("move needs x y z and optional yaw pitch".into());}
            let movement=play::MovePlayer{
                position:Some([target[0],target[1],target[2]]),
                rotation:(target.len()==5).then(||[target[3] as f32,target[4] as f32]),
                on_ground:true,horizontal_collision:false,
            };
            self.session.send(&play::move_player(&movement))?;
            self.session.send(&play::client_tick_end())
        } else if input=="close"{
            let id=std::mem::take(&mut self.menu);
            self.session.send(&play::container_close(id))
        } else if let Some(input)=input.strip_prefix("click "){
            let mut fields=input.split_whitespace();
            let slot=fields.next().ok_or("expected a slot")?.parse().map_err(|_|"invalid slot")?;
            let (button,input)=match fields.next().unwrap_or("left"){
                "left"=>(0,play::ClickInput::Pickup),
                "right"=>(1,play::ClickInput::Pickup),
                "shift"=>(0,play::ClickInput::QuickMove),
                "drop"=>(0,play::ClickInput::Throw),
                "offhand"=>(40,play::ClickInput::Swap),
                key=>(key.parse::<i8>().map_err(|_|"invalid click")?,play::ClickInput::Swap),
            };
            self.session.send(&play::container_click(&play::ContainerClick{
                container:self.menu,state_id:self.state,slot,button,input,changed:Vec::new(),carried:None
            }))
        } else if matches!(input,"voice"|"plasmo") || input.starts_with("payload ") || input.starts_with("payload64 ") {
            let info;
            let version=20i32.to_be_bytes();
            let (channel, data) = if let Some(payload)=input.strip_prefix("payload "){
                let (channel,data)=payload.split_once(' ').unwrap_or((payload,""));
                (channel,data.as_bytes())
            }else if let Some(payload)=input.strip_prefix("payload64 "){
                let (channel,data)=payload.split_once(' ').ok_or("expected channel and base64 payload")?;
                info=calcite_java_core::base64::decode(data).ok_or("invalid base64 payload")?;
                (channel,info.as_slice())
            }else if input=="plasmo"{
                info=super::voice::player_info()?;
                ("plasmo:voice/v2",info.as_slice())
            }else{("voicechat:request_secret",version.as_slice())};
            let mut packet = PacketWriter::new(serverbound::CUSTOM_PAYLOAD);
            packet.utf(channel, 32767).map_err(|e| format!("{e:?}"))?.bytes(data);
            self.session.send(&packet.finish())
        } else if let Some((action,coords)) = input.split_once(' ').filter(|(a,_)|matches!(*a,"dig"|"finish"|"abort"|"place"|"sign")) {
            let (coords,lines)=if action=="sign"{
                let (pos,lines)=coords.split_once(" |").ok_or("expected x y z |line1|line2|line3|line4")?;
                (pos,Some(lines))
            }else{(coords,None)};
            let position:[i32;3]=coords.split_whitespace().map(str::parse::<i32>)
                .collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?
                .try_into().map_err(|_|"expected block position x y z")?;
            if let Some(lines)=lines{
                let lines:[&str;4]=lines.split('|').collect::<Vec<_>>().try_into().map_err(|_|"expected four sign lines")?;
                if lines.iter().any(|line|line.encode_utf16().count()>384){return Err("sign line too long".into());}
                return self.session.send(&play::sign_update(position,&lines,1));
            }
            self.sequence+=1;
            if action=="place"{
                return self.session.send(&play::use_item_on(&play::UseItemOnRequest{
                    hand:0,sequence:self.sequence,
                    hit:play::BlockHit{
                        pos:position,direction:calcite_data::Direction::Up,
                        cursor:[0.5,1.0,0.5],inside:false,world_border:false,
                    },
                }));
            }
            self.session.send(&play::player_action(&play::ActionRequest{
                action:match action{
                    "finish"=>play::ItemAction::StopDestroyBlock,
                    "abort"=>play::ItemAction::AbortDestroyBlock,
                    _=>play::ItemAction::StartDestroyBlock,
                },
                position:play::pack_position(position),
                direction:1,
                sequence:self.sequence,
            }))
        } else if let Some(input) = input.strip_prefix("suggest ") {
            let input = input.replace("\\s", " ");
            self.session.send(&play::command_suggestion(42, &input))
        } else {
            let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64;
            self.session.send(&play::chat(&ChatMessage {
                message: input.to_owned(),
                timestamp,
                salt: 0,
                signature: None,
                last_seen: LastSeenUpdate { offset: 0, acknowledged: 0, checksum: 0 },
            }))
        }
    }

    pub fn poll(&mut self, timeout: Duration) -> Result<(), String> {
        let Some(packet) = self.session.poll(timeout)? else { return Ok(()) };
        let mut reader = Reader::new(&packet);
        match reader.varint().map_err(|e| format!("{e:?}"))? {
            clientbound::LOGIN=>self.entity_id=reader.i32().map_err(|e|format!("{e:?}"))?,
            clientbound::RESPAWN=>{self.loading=true;self.record("respawn".into());}
            clientbound::BOSS_EVENT=>self.record(boss_event(&mut reader)?),
            clientbound::SET_HELD_SLOT=>{
                let slot=reader.varint().map_err(|e|format!("{e:?}"))?;
                self.record(format!("held slot {slot}"));
            }
            clientbound::PLAYER_COMBAT_KILL=>{
                let entity=reader.varint().map_err(|e|format!("{e:?}"))?;
                let text=read_component(&mut reader)?;
                self.record(format!("death screen {} for {entity}\n{text}",calcite_protocol::plain_text(&text)));
            }
            clientbound::SET_EXPERIENCE=>{
                let progress=reader.f32().map_err(|e|format!("{e:?}"))?;
                let level=reader.varint().map_err(|e|format!("{e:?}"))?;
                let total=reader.varint().map_err(|e|format!("{e:?}"))?;
                self.record(format!("experience level {level} total {total} progress {progress}"));
            }
            clientbound::SET_HEALTH=>{
                let health=reader.f32().map_err(|e|format!("{e:?}"))?;
                self.record(format!("health {health}"));
            }
            clientbound::PLAYER_ABILITIES=>{
                let flags=reader.u8().map_err(|e|format!("{e:?}"))?;
                self.record(format!("flying {} allowed {}",flags&2!=0,flags&4!=0));
            }
            clientbound::OPEN_SCREEN=>{
                self.menu=reader.varint().map_err(|e|format!("{e:?}"))?;
                self.state=0;
                let kind=reader.varint().map_err(|e|format!("{e:?}"))?;
                let title=read_component(&mut reader)?;
                self.record(format!("open {title} menu={kind}"));
            }
            clientbound::CONTAINER_CLOSE=>{
                self.menu=0;
                self.record("inventory closed".into());
            }
            clientbound::CONTAINER_SET_CONTENT=>{
                let menu=reader.varint().map_err(|e|format!("{e:?}"))?;
                if menu==self.menu{
                    self.state=reader.varint().map_err(|e|format!("{e:?}"))?;
                    let count=reader.length(4096).map_err(|e|format!("{e:?}"))?;
                    if menu!=0{self.record(format!("window slots {count}"));}
                    let label=if menu==0{"inventory"}else{"slot"};
                    for i in 0..count{
                        let item=read_slot(&mut reader)?;
                        if item!="empty"{self.record(format!("{label} {i} {item}"));}
                    }
                    if menu!=0{self.record(format!("cursor {}",read_slot(&mut reader)?));}
                }
            }
            clientbound::CONTAINER_SET_SLOT=>{
                let menu=reader.varint().map_err(|e|format!("{e:?}"))?;
                if menu==self.menu{
                    self.state=reader.varint().map_err(|e|format!("{e:?}"))?;
                    let i=reader.u16().map_err(|e|format!("{e:?}"))? as i16;
                    let label=if menu==0{"inventory"}else{"slot"};
                    self.record(format!("{label} {i} {}",read_slot(&mut reader)?));
                }
            }
            clientbound::SET_CURSOR_ITEM=>self.record(format!("cursor {}",read_slot(&mut reader)?)),
            clientbound::PLAYER_POSITION => {
                let (id, position) = teleported(self.position.as_ref(), &mut reader).ok_or("invalid player position")?;
                self.session.send(&play::accept_teleportation(id, &position))?;
                if std::mem::take(&mut self.loading) { self.session.send(&play::player_loaded())?; }
                self.record(format!("position {:.2} {:.2} {:.2}", position.x, position.y, position.z));
                self.position = Some(position);
            }
            clientbound::ADD_ENTITY => {
                let id = reader.varint().map_err(|e| format!("{e:?}"))?;
                let uuid = reader.uuid().map_err(|e| format!("{e:?}"))?;
                let kind = reader.varint().map_err(|e| format!("{e:?}"))?;
                let name = calcite_data::registry("minecraft:entity_type")
                    .and_then(|types| types.entries.get(kind as usize)).copied().ok_or("invalid entity type")?;
                let x = reader.f64().map_err(|e|format!("{e:?}"))?;
                let y = reader.f64().map_err(|e|format!("{e:?}"))?;
                let z = reader.f64().map_err(|e|format!("{e:?}"))?;
                self.entities.insert(id, (uuid, name));
                self.record(format!("entity added {name} {uuid:032x} at {x:.2} {y:.2} {z:.2}"));
            }
            clientbound::UPDATE_ATTRIBUTES=>{
                let id=reader.varint().map_err(|e|format!("{e:?}"))?;
                let attributes=attributes(&mut reader).map_err(|e|format!("bad attributes packet {e:?}"))?;
                if let Some(&(uuid,kind))=self.entities.get(&id){
                    for (key,value) in attributes {
                        self.record(format!("attribute {key} {value} on {kind} {uuid:032x}"));
                    }
                }
            }
            clientbound::ENTITY_EVENT => {
                let id = reader.i32().map_err(|e|format!("{e:?}"))?;
                let event = reader.u8().map_err(|e|format!("{e:?}"))?;
                if event == 55 && let Some(&(uuid,kind)) = self.entities.get(&id)
                    && let Some(hands) = self.hands.get_mut(&id) {
                    hands.swap(0,1);
                    let [main,off] = hands.clone();
                    self.record(format!("swap hands {kind} {uuid:032x}"));
                    self.record(format!("equipment 0 {main} on {kind} {uuid:032x}"));
                    self.record(format!("equipment 1 {off} on {kind} {uuid:032x}"));
                }
            }
            clientbound::SET_EQUIPMENT=>{
                let id=reader.varint().map_err(|e|format!("{e:?}"))?;
                loop{
                    let slot=reader.u8().map_err(|e|format!("{e:?}"))?;
                    let stack=read_slot(&mut reader)?;
                    if let Some(&(uuid,kind))=self.entities.get(&id){
                        if slot&127 < 2 {
                            self.hands.entry(id).or_default()[(slot&127) as usize] = stack.clone();
                        }
                        self.record(format!("equipment {} {stack} on {kind} {uuid:032x}",slot&127));
                    }
                    if slot&128==0{break;}
                }
                if reader.remaining()!=0{return Err("trailing equipment data".into());}
            }
            clientbound::SET_PASSENGERS=>{
                let id=reader.varint().map_err(|e|format!("{e:?}"))?;
                let count=reader.length(65536).map_err(|e|format!("{e:?}"))?;
                let mut riders=Vec::with_capacity(count);
                for _ in 0..count{
                    let rider=reader.varint().map_err(|e|format!("{e:?}"))?;
                    riders.push(self.entities.get(&rider).map_or_else(||format!("#{rider}"),|(uuid,kind)|format!("{kind} {uuid:032x}")));
                }
                if reader.remaining()!=0{return Err("trailing passengers data".into());}
                if let Some((_,kind))=self.entities.get(&id){
                    self.record(format!("passengers {kind} {count} {}",riders.join(", ")));
                }
            }
            clientbound::SET_ENTITY_DATA => {
                let id = reader.varint().map_err(|e|format!("{e:?}"))?;
                if let Some((_,name @ ("minecraft:player"|"minecraft:armor_stand"|"minecraft:shulker"|"minecraft:text_display"|"minecraft:item_display"|"minecraft:block_display")))=self.entities.get(&id).copied() {
                    for field in read_metadata(&mut reader,name).map_err(|e|format!("bad {name} metadata packet {e:?}"))? { self.record(field); }
                }
            }
            clientbound::REMOVE_ENTITIES => {
                let count = reader.length(1 << 18).map_err(|e| format!("{e:?}"))?;
                for _ in 0..count {
                    let id = reader.varint().map_err(|e| format!("{e:?}"))?;
                    self.hands.remove(&id);
                    if let Some((uuid, name)) = self.entities.remove(&id) {
                        self.record(format!("entity removed {name} {uuid:032x}"));
                    }
                }
            }
            clientbound::PLAYER_INFO_REMOVE => {
                let count = reader.length(65536).map_err(|e| format!("{e:?}"))?;
                for _ in 0..count {
                    let id = reader.uuid().map_err(|e| format!("{e:?}"))?;
                    self.record(format!("tab removed {id:032x}"));
                }
            }
            clientbound::PLAYER_INFO_UPDATE => {
                let mask = reader.u8().map_err(|e| format!("{e:?}"))?;
                for name in player_info(&mut reader,mask).map_err(|e|format!("bad player info {e:?}"))?{self.record(name);}
            }
            kind @ (clientbound::SET_OBJECTIVE | clientbound::SET_DISPLAY_OBJECTIVE | clientbound::RESET_SCORE | clientbound::SET_SCORE)=>{
                self.record(scoreboard_data(&mut reader,kind).map_err(|e|format!("bad scoreboard packet {e:?}"))?);
            }
            clientbound::SET_PLAYER_TEAM=>{
                for message in team_data(&mut reader).map_err(|e|format!("bad team packet {e:?}"))?{self.record(message);}
            }
            clientbound::CUSTOM_CHAT_COMPLETIONS=>{
                let action=match reader.varint().map_err(|e|format!("{e:?}"))?{
                    0=>"add",1=>"remove",2=>"set",_=>return Err("invalid chat completion action".into())
                };
                let count=reader.varint().map_err(|e|format!("{e:?}"))?;
                if !(0..=65536).contains(&count){return Err("invalid chat completion count".into());}
                let mut values=Vec::with_capacity(count as usize);
                for _ in 0..count{values.push(reader.utf(32767).map_err(|e|format!("{e:?}"))?);}
                self.record(format!("chat completions {action} {}",values.join(" ")));
            }
            clientbound::TAB_LIST => {
                let header = read_component(&mut reader)?;
                let footer = read_component(&mut reader)?;
                self.record(format!("tab header {header} footer {footer}"));
            }
            clientbound::PLAYER_CHAT=>{
                reader.varint().map_err(|e|format!("{e:?}"))?;
                reader.uuid().map_err(|e|format!("{e:?}"))?;
                reader.varint().map_err(|e|format!("{e:?}"))?;
                if reader.bool().map_err(|e|format!("{e:?}"))?{
                    reader.bytes(play::SIGNATURE_BYTES).map_err(|e|format!("{e:?}"))?;
                }
                let text=reader.utf(32767).map_err(|e|format!("{e:?}"))?;
                self.record(format!("player chat {text}"));
                let (unsigned,raw)=read_chat_metadata(&mut reader)?;
                if let Some(message)=unsigned {
                    let label=if raw{"rendered chat"}else{"unsigned chat"};
                    self.record(format!("{label} {}\n{message}",calcite_protocol::plain_text(&message)));
                }
            }
            packet_id @ (clientbound::DISGUISED_CHAT|clientbound::SYSTEM_CHAT|clientbound::SET_TITLE_TEXT|clientbound::SET_SUBTITLE_TEXT|clientbound::SET_ACTION_BAR_TEXT) => {
                let message=read_component(&mut reader)?;
                let label=match packet_id{
                    clientbound::SET_TITLE_TEXT=>"title ",
                    clientbound::SET_SUBTITLE_TEXT=>"subtitle ",
                    clientbound::SET_ACTION_BAR_TEXT=>"actionbar ",
                    clientbound::SYSTEM_CHAT if reader.bool().map_err(|e|format!("{e:?}"))?=>"actionbar ",
                    _=>""
                };
                self.record(match message {
                    Tag::String(s) => format!("{label}{s}"),
                    tag => format!("{label}{}\n{tag}",calcite_protocol::plain_text(&tag)),
                });
            }
            clientbound::SHOW_DIALOG => {
                let id = reader.varint().map_err(|e| format!("{e:?}"))?;
                if id == 0 {
                    let (tag, _) = read_any_prefix(reader.rest(), &mut Accounter::new(2 << 20)).map_err(|e| format!("{e:?}"))?;
                    match tag {
                        Some(tag) => self.record(format!("dialog {tag}")),
                        None => self.record("dialog empty".into()),
                    }
                } else {
                    self.record(format!("dialog id {}", id - 1));
                }
            }
            clientbound::CLEAR_DIALOG => self.record("dialog cleared".into()),
            clientbound::CUSTOM_PAYLOAD => {
                let channel = reader.identifier().map_err(|e| format!("{e:?}"))?;
                let data = reader.rest();
                if channel=="plasmo:voice/v2"{
                    if let Some((&kind,body))=data.split_first(){
                        if kind==1{
                            self.voice=Some(super::voice::plasmo(body)?);
                            self.record("Plasmo Voice UDP keepalive".into());
                        }else{
                            self.record(format!("Plasmo Voice packet {kind}"));
                        }
                    }
                }else if channel=="voicechat:secret" {
                    let player=self.session.profile.as_ref().ok_or("missing player profile")?.0;
                    self.voice=Some(super::voice::connect(data,player)?);
                    self.record("voice authenticated and connection checked".into());
                }else{
                    self.record(format!("payload {channel} {} bytes {}", data.len(), String::from_utf8_lossy(data).escape_debug()));
                }
            }
            clientbound::BLOCK_UPDATE=>{
                let [x,y,z]=play::unpack_block_position(reader.i64().map_err(|e|format!("{e:?}"))?);
                let id=reader.varint().map_err(|e|format!("{e:?}"))?;
                let block=u16::try_from(id).ok().and_then(calcite_data::BlockState::from_id).ok_or("invalid block state")?;
                self.record(format!("block {} at {x} {y} {z}",block.block().name()));
            }
            clientbound::LEVEL_EVENT => {
                let kind = reader.i32().map_err(|e| format!("{e:?}"))?;
                self.record(format!("effect {kind}"));
            }
            clientbound::SOUND => {
                let id = reader.varint().map_err(|e| format!("{e:?}"))?;
                let name = if id == 0 { reader.identifier().map_err(|e| format!("{e:?}"))? }
                    else { calcite_data::registry("minecraft:sound_event")
                        .and_then(|r| r.name_of(id as usize - 1)).ok_or("unknown sound")?.to_owned() };
                self.record(format!("sound {name}"));
            }
            clientbound::COMMAND_SUGGESTIONS => {
                for _ in 0..3 { reader.varint().map_err(|e| format!("{e:?}"))?; }
                let mut entries = Vec::new();
                for _ in 0..reader.varint().map_err(|e| format!("{e:?}"))? {
                    entries.push(reader.utf(32767).map_err(|e| format!("{e:?}"))?);
                    if reader.bool().map_err(|e| format!("{e:?}"))? {
                        read_component(&mut reader)?;
                    }
                }
                self.record(format!("suggestions {}", entries.join(" ")));
            }
            _ => {}
        }
        Ok(())
    }
}

fn read_slot(reader:&mut Reader<'_>)->Result<String,String>{
    let Some(stack)=calcite_items::ItemStack::read_optional(reader).map_err(|e|format!("bad inventory item {e:?}"))? else{return Ok("empty".into());};
    let id=calcite_data::registry("minecraft:item").and_then(|r|r.name_of(stack.item as usize)).ok_or("unknown inventory item")?;
    Ok(format!("{id} x{} {}",stack.count,stack.encode()))
}

fn read_chat_metadata(reader:&mut Reader<'_>)->Result<(Option<Tag>,bool),String>{
    macro_rules! read { ($method:ident($($arg:expr),*)) => {reader.$method($($arg),*).map_err(|e|format!("{e:?}"))?} }
    read!(i64());
    read!(i64());
    for _ in 0..read!(length(20)){
        if read!(varint())==0{read!(bytes(play::SIGNATURE_BYTES));}
    }
    let unsigned=read!(bool()).then(||read_component(reader)).transpose()?;
    match read!(varint()){
        0|1=>{},
        2=>{let words=read!(length(1024));read!(bytes(words*8));},
        mask=>return Err(format!("unknown filter mask {mask}"))
    }
    let raw=read!(varint())==0;
    if raw{
        for _ in 0..2 {
            if read!(utf(32767))!="%s"||read!(varint())!=1||read!(varint())!=2{
                return Err("unexpected inline chat decoration".into());
            }
            if !matches!(read_component(reader)?,Tag::Compound(_)){
                return Err("invalid chat style".into());
            }
        }
    }
    read_component(reader)?;
    if read!(bool()){read_component(reader)?;}
    if !reader.rest().is_empty(){return Err("trailing player chat data".into());}
    Ok((unsigned,raw))
}

fn boss_event(reader:&mut Reader<'_>)->Result<String,String>{
    let id=reader.uuid().map_err(|e|format!("{e:?}"))?;
    let plain=|reader:&mut Reader<'_>|read_component(reader).map(|tag|calcite_protocol::plain_text(&tag));
    let event=match reader.varint().map_err(|e|format!("{e:?}"))?{
        0=>{
            let title=plain(reader)?;
            let progress=reader.f32().map_err(|e|format!("{e:?}"))?;
            let color=reader.varint().map_err(|e|format!("{e:?}"))?;
            let overlay=reader.varint().map_err(|e|format!("{e:?}"))?;
            let flags=reader.u8().map_err(|e|format!("{e:?}"))?;
            format!("added {title} progress {progress} color {color} overlay {overlay} flags {flags}")
        }
        1=>"removed".to_owned(),
        2=>format!("progress {}",reader.f32().map_err(|e|format!("{e:?}"))?),
        3=>format!("title {}",plain(reader)?),
        4=>format!("style {} {}",reader.varint().map_err(|e|format!("{e:?}"))?,reader.varint().map_err(|e|format!("{e:?}"))?),
        5=>format!("flags {}",reader.u8().map_err(|e|format!("{e:?}"))?),
        _=>return Err("unknown boss event".into()),
    };
    Ok(format!("boss bar {event} {id:032x}"))
}

fn read_component(reader: &mut Reader<'_>) -> Result<Tag, String> {
    let bytes = reader.rest();
    let (tag, len) = read_any_prefix(bytes, &mut Accounter::new(2 << 20)).map_err(|e| format!("{e:?}"))?;
    *reader = Reader::new(&bytes[len..]);
    tag.ok_or_else(|| "empty component".into())
}

fn attributes(reader:&mut Reader<'_>)->Result<Vec<(&'static str,f64)>,calcite_protocol::DecodeError>{
    use calcite_protocol::DecodeError;
    let registry=calcite_data::registry("minecraft:attribute").ok_or(DecodeError::BadIdentifier)?;
    let mut values=Vec::new();
    for _ in 0..reader.length(1024)? {
        let id=reader.varint()?;
        let name=registry.name_of(id as usize).ok_or(DecodeError::BadIdentifier)?;
        let base=reader.f64()?;
        for _ in 0..reader.length(65536)?{
            reader.utf(32767)?;
            reader.f64()?;
            reader.varint()?;
        }
        values.push((name,base));
    }
    if reader.remaining()!=0{return Err(DecodeError::TrailingBytes(reader.remaining()));}
    Ok(values)
}

pub(super) fn texture_hash(value:&str)->String{
    use sha2::{Digest,Sha256};
    Sha256::digest(value.as_bytes()).iter().map(|b|format!("{b:02x}")).collect()
}

fn player_info(reader: &mut Reader<'_>,mask:u8) -> Result<Vec<String>, calcite_protocol::DecodeError> {
    use calcite_protocol::DecodeError;
    let mut players = Vec::new();
    for _ in 0..reader.length(65536)? {
        let id = reader.uuid()?;
        let name=if mask&play::ADD_PLAYER!=0{
            let name = reader.utf(16)?;
            for _ in 0..reader.length(1024)? {
                let property = reader.utf(32767)?;
                let value = reader.utf(32767)?;
                if reader.bool()? { reader.utf(32767)?; }
                if property=="textures" {
                    players.push(format!("textures {name} {}",texture_hash(&value)));
                }
            }
            players.push(format!("profile added {name} {id:032x}"));
            Some(name)
        }else{None};
        if mask&play::INITIALIZE_CHAT!=0 && reader.bool()? {
            reader.uuid()?;
            reader.i64()?;
            for _ in 0..2 {
                let len = reader.length(1 << 20)?;
                reader.bytes(len)?;
            }
        }
        if mask&play::UPDATE_GAME_MODE!=0{reader.varint()?;}
        if mask&play::UPDATE_LISTED!=0{
            let listed=reader.bool()?;
            if let Some(name)=name && listed {players.push(format!("tab added {name} {id:032x}"));}
            players.push(format!("listed {listed} {id:032x}"));
        }
        if mask&play::UPDATE_LATENCY!=0{reader.varint()?;}
        let display=if mask&play::UPDATE_DISPLAY_NAME!=0 && reader.bool()? {
            read_component(reader).map_err(|_|DecodeError::BadNbt)?.to_string()
        }else{String::new()};
        let order=if mask&play::UPDATE_LIST_ORDER!=0{reader.varint()?}else{0};
        if mask&play::UPDATE_DISPLAY_NAME!=0{
            players.push(format!("tab name {display} order {order} for {id:032x}"));
        }
        if mask&play::UPDATE_HAT!=0{reader.bool()?;}
    }
    if reader.remaining()!=0{return Err(DecodeError::TrailingBytes(reader.remaining()));}
    Ok(players)
}

fn scoreboard_data(reader:&mut Reader<'_>,kind:i32)->Result<String,calcite_protocol::DecodeError>{
    use calcite_protocol::DecodeError;
    let mut format=false;
    let mut message=match kind{
        clientbound::SET_OBJECTIVE=>{
            let name=reader.utf(32767)?;
            let action=reader.u8()?;
            match action{
                1=>format!("objective removed {name}"),
                0|2=>{
                    let title=read_component(reader).map_err(|_|DecodeError::BadNbt)?;
                    let render=reader.varint()?;
                    let action=if action==0{"added"}else{"changed"};
                    format=true;
                    format!("objective {action} {name} title {title} render {render}")
                }
                _=>return Err(DecodeError::BadEnum),
            }
        }
        clientbound::SET_DISPLAY_OBJECTIVE=>format!("objective slot {} {}",reader.varint()?,reader.utf(32767)?),
        clientbound::SET_SCORE=>{
            let owner=reader.utf(32767)?;
            let name=reader.utf(32767)?;
            let points=reader.varint()?;
            let mut score=format!("score {name} {points} {owner}");
            if reader.bool()?{
                let label=read_component(reader).map_err(|_|DecodeError::BadNbt)?;
                score.push_str(&format!(" display {label}"));
            }
            format=true;
            score
        }
        clientbound::RESET_SCORE=>{
            let owner=reader.utf(32767)?;
            let name=if reader.bool()?{reader.utf(32767)?}else{"*".to_owned()};
            format!("score reset {name} {owner}")
        }
        _=>return Err(DecodeError::BadEnum),
    };
    if format&&reader.bool()?{
        match reader.varint()?{
            0=>message.push_str(" blank"),
            ty @ (1|2)=>{
                let data=read_component(reader).map_err(|_|DecodeError::BadNbt)?;
                message.push_str(&format!(" format {ty} {data}"));
            }
            _=>return Err(DecodeError::BadEnum),
        }
    }
    if reader.remaining()!=0{return Err(DecodeError::TrailingBytes(reader.remaining()));}
    Ok(message)
}

fn team_data(reader:&mut Reader<'_>)->Result<Vec<String>,calcite_protocol::DecodeError>{
    use calcite_protocol::DecodeError;
    let name=reader.utf(32767)?;
    let action=reader.u8()?;
    if action>4{return Err(DecodeError::BadEnum);}
    let mut messages=Vec::new();
    if matches!(action,0|2){
        let display=read_component(reader).map_err(|_|DecodeError::BadNbt)?;
        let prefix=read_component(reader).map_err(|_|DecodeError::BadNbt)?;
        let suffix=read_component(reader).map_err(|_|DecodeError::BadNbt)?;
        let visibility=reader.varint()?;
        let collision=reader.varint()?;
        let color=if reader.bool()?{Some(reader.varint()?)}else{None};
        let options=reader.u8()?;
        messages.push(format!("team prefix {prefix} suffix {suffix} display {display} visibility {visibility} collision {collision} color {color:?} options {options} for {name}"));
    }
    if matches!(action,0|3|4){
        for _ in 0..reader.length(65536)?{
            let player=reader.utf(32767)?;
            let change=if action==4{"left"}else{"joined"};
            messages.push(format!("team {change} {player} {name}"));
        }
    }
    if action==1{messages.push(format!("team removed {name}"));}
    if reader.remaining()!=0{return Err(DecodeError::TrailingBytes(reader.remaining()));}
    Ok(messages)
}

fn read_metadata(reader:&mut Reader<'_>, kind:&str) -> Result<Vec<String>,calcite_protocol::DecodeError> {
    use calcite_protocol::DecodeError;
    let ty = calcite_data::entry_id("minecraft:entity_type", kind).ok_or(DecodeError::BadIdentifier)?;
    let slots = calcite_data::entity_data_layout(ty as usize);
    let mut output=Vec::new();
    loop {
        let index=reader.u8()?;
        if index==255 {break;}
        let slot=slots.get(index as usize).ok_or(DecodeError::BadEnum)?;
        if reader.varint()?!=i32::from(slot.serializer) {return Err(DecodeError::BadEnum);}
        let value=match slot.serializer_name {
            "BYTE"=>reader.u8()?.to_string(),
            "BOOLEAN"=>reader.bool()?.to_string(),
            "PARTICLES"=>{
                let length=reader.length(1024)?;
                for _ in 0..length{
                    let particle=reader.varint()?;
                    let effect=calcite_data::mob_effects().iter().find(|e|e.particle==particle).ok_or(DecodeError::BadEnum)?;
                    if effect.colored{reader.i32()?;}
                }
                length.to_string()
            }
            "OPTIONAL_BLOCK_POS" if reader.bool()?=>reader.i64()?.to_string(),
            "OPTIONAL_BLOCK_POS"=>"absent".into(),
            "INT"|"DIRECTION"|"POSE"|"HUMANOID_ARM"|"OPTIONAL_UNSIGNED_INT"|"BLOCK_STATE"=>reader.varint()?.to_string(),
            "FLOAT"=>reader.f32()?.to_string(),
            "COMPONENT"=>read_component(reader).map_err(|_|DecodeError::BadNbt)?.to_string(),
            "OPTIONAL_COMPONENT" if reader.bool()?=>read_component(reader).map_err(|_|DecodeError::BadNbt)?.to_string(),
            "OPTIONAL_COMPONENT"=>"absent".into(),
            "VECTOR3"|"ROTATIONS"=>format!("{} {} {}",reader.f32()?,reader.f32()?,reader.f32()?),
            "QUATERNION"=>format!("{} {} {} {}",reader.f32()?,reader.f32()?,reader.f32()?,reader.f32()?),
            "ITEM_STACK"=>read_slot(reader).map_err(|_|DecodeError::BadNbt)?,
            _=>return Err(DecodeError::BadEnum),
        };
        let label=match kind{
            "minecraft:player"=>"player",
            "minecraft:armor_stand"=>"armor_stand",
            "minecraft:shulker"=>"shulker",
            _=>"display",
        };
        output.push(format!("{label} {} {value}",slot.field));
    }
    if reader.remaining()!=0 {return Err(DecodeError::TrailingBytes(reader.remaining()));}
    Ok(output)
}
