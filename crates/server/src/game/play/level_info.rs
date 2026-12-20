use crate::outbox::Outbox;
use calcite_protocol::play::{self, Border, SpawnInfo};
use calcite_protocol::EncodeError;


use super::combat::DeathPlace;
use super::join::{pack_block_position, spawn_position};
use crate::game::clocks::{clock_updates,adjust_clocks};
use calcite_plugins::PlayerTime;
use crate::game::{Shared, send};
use crate::messages::{Command, internal_exception};
use crate::world::World;

const LEVEL_CHUNKS_LOAD_START: u8 = 13;
const ENCODER_EXCEPTION: &str = "io.netty.handler.codec.EncoderException";

pub fn send_spawn_packet(commands: &Outbox, packet: Result<Vec<u8>, EncodeError>, name: &str) {
    match packet {
        Ok(packet) => send(commands, packet),
        Err(EncodeError::UnregisteredHolder) => {
            let reason = internal_exception(&format!("{ENCODER_EXCEPTION}: Failed to encode packet 'clientbound/minecraft:{name}'"));
            let _ = commands.send(Command::Disconnect(reason));
        }
        Err(error) => panic!("level names fit a packet, but it failed with {error:?}"),
    }
}

pub fn common_spawn_info<'a>(
    world: &'a World,
    level: usize,
    (game_mode, previous_game_mode): (u8, Option<i32>),
    last_death: Option<&'a DeathPlace>,
    portal_cooldown: i32,
) -> SpawnInfo<'a> {
    let entered = &world.levels[level];
    SpawnInfo {
        dimension_type: entered.type_id,
        dimension: &entered.name,
        game_type: i32::from(game_mode),
        previous_game_type: previous_game_mode,
        is_flat: world.is_flat,
        last_death: last_death.map(|place| {
            let [x, y, z] = place.position;
            (place.dimension.as_str(), pack_block_position(x, y, z))
        }),
        portal_cooldown,
        sea_level: entered.sea_level,
    }
}

pub(super) fn send_time(commands:&Outbox, shared:&Shared, level:usize, time:PlayerTime){
    let world=&shared.world;
    let mut updates=clock_updates(world);
    adjust_clocks(world,level,time,&mut updates);
    send(commands,play::set_time(world.data.game_time,&updates));
}

pub(super) fn target_spawn(world:&World,loc:calcite_plugins::Location)->Option<calcite_world::Spawn>{
    let dimension=world.levels.get(loc.world)?.name.clone();
    Some(super::respawn_data(dimension,loc.position.map(|v|v.floor() as i32),loc.rotation))
}

pub(super) fn compass_packet(world:&World,target:Option<calcite_plugins::Location>)->Vec<u8>{
    let target=target.and_then(|loc|target_spawn(world,loc));
    spawn_position(target.as_ref().unwrap_or(&world.respawn_data))
}

pub(in crate::game) fn border_packet(border: &calcite_world::WorldBorder) -> Vec<u8> {
    let (center_x, center_z) = border.center();
    play::initialize_border(&Border {
        center_x,
        center_z,
        size: border.size(),
        lerp_target: border.lerp_target(),
        lerp_time: border.lerp_time(),
        absolute_max_size: border.absolute_max_size(),
        warning_blocks: border.warning_blocks(),
        warning_time: border.warning_time(),
    })
}

pub fn send_level_info(
    commands: &Outbox, shared: &Shared, level: usize, time: PlayerTime, rain: Option<bool>,
    compass: Option<calcite_plugins::Location>, personal_border: Option<&calcite_world::WorldBorder>,
) {
    let world = &shared.world;
    send(commands, border_packet(personal_border.unwrap_or(&world.levels[level].border)));
    send_time(commands,shared,level,time);
    send(commands, compass_packet(world,compass));
    super::super::weather::send_weather(commands,world,level,rain,true);
    send(commands, play::game_event(LEVEL_CHUNKS_LOAD_START, 0.0));
    send(commands, shared.tick_rate.state_packet());
    send(commands, shared.tick_rate.step_packet());
}
