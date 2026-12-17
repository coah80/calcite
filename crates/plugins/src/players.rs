use std::net::SocketAddr;

#[derive(Clone,Copy,PartialEq,Eq)]
pub struct PlayerTime {
    pub offset:i64,
    pub relative:bool,
}

impl Default for PlayerTime {
    fn default()->Self {Self{offset:0,relative:true}}
}

impl PlayerTime {
    pub fn resolve(self,world_time:i64)->i64 {
        let base=if self.relative {world_time} else {world_time-world_time%24_000};
        base.wrapping_add(self.offset)
    }
}

#[derive(Clone,Copy)]
pub struct PotionEffect{
    pub id:usize,
    pub duration:i32,
    pub amplifier:i32,
    pub ambient:bool,
    pub particles:bool,
    pub icon:bool,
}

pub struct ClientOptions{
    pub view_distance:i8,
    pub chat_visibility:i32,
    pub chat_colors:bool,
    pub model_customisation:u8,
    pub main_hand:i32,
    pub text_filtering:bool,
    pub allows_listing:bool,
    pub particle_status:i32,
}

impl Default for ClientOptions{
    fn default()->Self{
        Self{view_distance:2,chat_visibility:0,chat_colors:true,model_customisation:0,main_hand:1,text_filtering:false,allows_listing:false,particle_status:0}
    }
}

pub struct PlayerState{
    pub options:ClientOptions,
    pub health_scale:f64,
    pub health_scaled:bool,
    pub max_air:i32,
    pub fall_distance:f32,
    pub sleeping:bool,
    pub sleeping_ignored:bool,
    pub compass:Option<crate::Location>,
    pub time:PlayerTime,
    pub rain:Option<bool>,
    pub food:i32,
    pub saturation:f32,
    pub exhaustion:f32,
    pub air:i32,
    pub fire:i32,
    pub frozen:i32,
    pub portal_cooldown:i32,
    pub invulnerable_time:i32,
    pub age:u32,
    pub exp:f32,
    pub level:i32,
    pub total:i32,
    pub flying:bool,
    pub on_ground:bool,
    pub gliding:bool,
    pub swimming:bool,
    pub in_water:bool,
    pub in_lava:bool,
    pub may_fly:bool,
    pub walk_speed:f32,
    pub fly_speed:f32,
    pub invulnerable:bool,
    pub sprinting:bool,
    pub sneaking:bool,
}

#[derive(Clone,Copy)]
pub enum PlayerUpdate {
    Teleport(crate::PositionMoveRotation),
    ResetPosition,
    IgnoreSleep(bool),
    FallDistance(f32),
    AddEffect(PotionEffect),
    RemoveEffect(usize),
    ClearEffects,
    Compass(crate::Location),
    Spawn(Option<crate::Location>,bool),
    Time(PlayerTime),
    Weather(Option<bool>),
    Health(f32),
    HealthScale(f64,bool),
    ResendHealth,
    Absorption(f32),
    Food(i32),
    Saturation(f32),
    Exhaustion(f32),
    Air(i32),
    MaxAir(i32),
    Fire(i32),
    Frozen(i32),
    PortalCooldown(i32),
    InvulnerabilityTicks(i32),
    Age(u32),
    Progress(f32),
    Level(i32),
    Total(i32),
    GiveLevels(i32),
    GivePoints(i32),
    Flight(bool),
    AllowFlight(bool),
    WalkingSpeed(f32),
    FlyingSpeed(f32),
    Invulnerable(bool),
    Sprinting(bool),
    Gliding(bool),
    Sneaking(bool),
    Swimming(bool),
}

pub trait Players {
    fn language(&self,id:u128)->Option<&str>;
    fn quit_message(&self,id:u128)->Option<crate::Message>;
    fn kick_player(&mut self,id:u128,reason:&crate::Message);
    fn client_address(&self,id:u128)->Option<SocketAddr>;
    fn active_effects(&self,id:u128)->Vec<PotionEffect>;
    fn player_spawn(&mut self,id:u128,validate:bool)->Option<crate::Location>;
    fn state(&self,id:u128)->Option<PlayerState>;
    fn update_player(&mut self,id:u128,update:PlayerUpdate)->bool;
    fn statistic(&mut self,id:u128,group:&str,entry:&str,write:Option<i32>)->Option<i32>;
    fn tick_times(&self)->&[u64];
    fn average_tick_ms(&self)->f64;
}
