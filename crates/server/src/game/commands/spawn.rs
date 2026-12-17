use calcite_nbt::Tag;
use calcite_world::Spawn;

use super::super::play::{self, spawn_position};
use super::super::{Game, Listener};
use super::super::text::Text;
use super::arguments::{entity, position};
use super::coordinates::{block_containing, in_spawnable_bounds};
use super::message::{CommandError, failure, string};
use super::{Ctx, Executor};
use crate::messages::ConnectionId;

const TARGETS: &str = "targets";
const POSITION: &str = "pos";
const ROTATION: &str = "rotation";
const NO_ROTATION: [f32; 2] = [0.0, 0.0];

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("setworldspawn", set_world_spawn_here),
    ("setworldspawn pos", set_world_spawn),
    ("setworldspawn pos rotation", set_world_spawn_facing),
    ("spawnpoint", set_own_spawn_point),
    ("spawnpoint targets", set_spawn_points_here),
    ("spawnpoint targets pos", set_spawn_points_at),
    ("spawnpoint targets pos rotation", set_spawn_points_facing),
];

fn set_world_spawn_here(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let block = block_containing(context.source.position);
    Ok(set_spawn(game, context, block, NO_ROTATION))
}

fn set_world_spawn(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let block = spawnable(context)?;
    Ok(set_spawn(game, context, block, NO_ROTATION))
}

fn set_world_spawn_facing(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let block = spawnable(context)?;
    let rotation = position(context, ROTATION).rotation(&context.source);
    Ok(set_spawn(game, context, block, rotation))
}

fn set_own_spawn_point(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let target = game.player_or_error(&context.source)?;
    let block = block_containing(context.source.position);
    Ok(set_spawn_points(game, context, &[target], block, NO_ROTATION))
}

fn set_spawn_points_here(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.get_players(entity(context, TARGETS), &context.source)?;
    let block = block_containing(context.source.position);
    Ok(set_spawn_points(game, context, &targets, block, NO_ROTATION))
}

fn set_spawn_points_at(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.get_players(entity(context, TARGETS), &context.source)?;
    let block = spawnable(context)?;
    Ok(set_spawn_points(game, context, &targets, block, NO_ROTATION))
}

fn set_spawn_points_facing(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.get_players(entity(context, TARGETS), &context.source)?;
    let block = spawnable(context)?;
    let rotation = position(context, ROTATION).rotation(&context.source);
    Ok(set_spawn_points(game, context, &targets, block, rotation))
}

fn spawnable(context: &Ctx) -> Result<[i32; 3], CommandError> {
    let block = position(context, POSITION).block_pos(&context.source);
    if !in_spawnable_bounds(block) {
        return Err(failure("argument.pos.outofbounds", Vec::new()));
    }
    Ok(block)
}

fn respawn_data(game: &Game, context: &Ctx, block: [i32; 3], rotation: [f32; 2]) -> Spawn {
    play::respawn_data(game.shared.world.levels[context.source.level].name.clone(), block, rotation)
}

fn spawn_arguments(spawn: &Spawn) -> Vec<Tag> {
    vec![
        Tag::Int(spawn.x),
        Tag::Int(spawn.y),
        Tag::Int(spawn.z),
        Tag::Float(spawn.yaw),
        Tag::Float(spawn.pitch),
        string(&spawn.dimension),
    ]
}

impl Game {
    pub(in crate::game) fn set_respawn_data(&mut self, spawn: Spawn) {
        let old = &self.shared.world.data.spawn;
        let changed = old.dimension != spawn.dimension
            || [old.x, old.y, old.z] != [spawn.x, spawn.y, spawn.z]
            || old.yaw.to_bits() != spawn.yaw.to_bits()
            || old.pitch.to_bits() != spawn.pitch.to_bits();
        if changed {
            let packet=spawn_position(&spawn);
            for (id,player) in self.in_game(){
                if player.compass_target.is_none(){super::super::send(&self.peers[&id].commands,packet.clone());}
            }
            self.shared.world.data.spawn = spawn;
            self.shared.world.update_respawn_data();
        }
    }
}

fn set_spawn_points(game: &mut Game, context: &Ctx, targets: &[ConnectionId], block: [i32; 3], rotation: [f32; 2]) -> i32 {
    let spawn = respawn_data(game, context, block, rotation);
    for &target in targets {
        if let Some(Listener::Play(player)) = game.peers.get_mut(&target).map(|peer| &mut peer.listener) {
            player.set_respawn(&spawn, true);
        }
    }
    let spawn_point = |form: &str, subject: Tag| {
        let mut arguments = spawn_arguments(&spawn);
        arguments.push(subject);
        Text::translatable(&format!("commands.spawnpoint.success.{form}"), arguments).into_tag()
    };
    game.send_tracked(
        &context.source,
        targets,
        |name| spawn_point("single", name),
        |count| spawn_point("multiple", Tag::Int(count)),
    )
}

fn set_spawn(game: &mut Game, context: &Ctx, block: [i32; 3], rotation: [f32; 2]) -> i32 {
    let spawn = respawn_data(game, context, block, rotation);
    let arguments = spawn_arguments(&spawn);
    game.set_respawn_data(spawn);
    game.send_success(
        &context.source,
        || Text::translatable("commands.setworldspawn.success", arguments).into_tag(),
        true,
    );
    1
}
