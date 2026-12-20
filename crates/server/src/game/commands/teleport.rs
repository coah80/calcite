use calcite_java::format_fixed;
use calcite_java::mth::wrap_degrees;
use calcite_nbt::Tag;

use super::super::play::Relatives;
use super::super::text::Text;
use super::super::entities::{Arriving, Crossing};
use super::super::{Game, Listener};
use super::arguments::{anchor, entity, position};
use super::coordinates::{Coordinates, block_containing, in_spawnable_bounds};
use super::message::{CommandError, failure};
use super::source::{Anchor, CommandSource};
use super::{Ctx, Executor, Target};

const TARGETS: &str = "targets";
const LOCATION: &str = "location";
const DESTINATION: &str = "destination";
const ROTATION: &str = "rotation";
const FACING_LOCATION: &str = "facingLocation";
const FACING_ENTITY: &str = "facingEntity";
const FACING_ANCHOR: &str = "facingAnchor";
const DECIMALS: usize = 6;

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("teleport location", self_to_location),
    ("teleport destination", self_to_destination),
    ("teleport targets location", targets_to_location),
    ("teleport targets location rotation", targets_to_location_facing),
    ("teleport targets location facing facingLocation", targets_facing_location),
    ("teleport targets location facing entity facingEntity", targets_facing_entity),
    ("teleport targets location facing entity facingEntity facingAnchor", targets_facing_entity),
    ("teleport targets destination", targets_to_destination),
];

pub(super) enum Look {
    Position([f64; 3]),
    Entity(Target, Anchor),
}

fn self_to_location(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let target = game.entity_or_error(&context.source)?;
    to_location(game, context, &[target], position(context, LOCATION), None, None)
}

fn self_to_destination(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let target = game.entity_or_error(&context.source)?;
    let destination = game.get_entity(entity(context, DESTINATION), &context.source)?;
    to_entity(game, context, &[target], destination)
}

fn targets_to_location(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.get_entities(entity(context, TARGETS), &context.source)?;
    to_location(game, context, &targets, position(context, LOCATION), None, None)
}

fn targets_facing_location(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.get_entities(entity(context, TARGETS), &context.source)?;
    let look = Look::Position(position(context, FACING_LOCATION).position(&context.source));
    to_location(game, context, &targets, position(context, LOCATION), None, Some(look))
}

fn targets_facing_entity(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.get_entities(entity(context, TARGETS), &context.source)?;
    let facing = game.get_entity(entity(context, FACING_ENTITY), &context.source)?;
    let to = context.argument(FACING_ANCHOR).map_or(Anchor::Feet, |_| anchor(context, FACING_ANCHOR));
    to_location(game, context, &targets, position(context, LOCATION), None, Some(Look::Entity(facing, to)))
}

fn targets_to_location_facing(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.get_entities(entity(context, TARGETS), &context.source)?;
    let rotation = position(context, ROTATION);
    to_location(game, context, &targets, position(context, LOCATION), Some(rotation), None)
}

fn targets_to_destination(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.get_entities(entity(context, TARGETS), &context.source)?;
    let destination = game.get_entity(entity(context, DESTINATION), &context.source)?;
    to_entity(game, context, &targets, destination)
}

fn to_location(
    game: &mut Game,
    context: &Ctx,
    targets: &[Target],
    destination: &Coordinates,
    rotation: Option<&Coordinates>,
    look: Option<Look>,
) -> Result<i32, CommandError> {
    let source = &context.source;
    let position = destination.position(source);
    let axes = destination.relative_axes();
    let turned = match rotation {
        Some(rotation) => {
            let [x_rot, y_rot, _] = rotation.relative_axes();
            Relatives::rotation(y_rot, x_rot)
        }
        None => Relatives::ROTATION,
    };
    let facing = rotation.map(|rotation| rotation.rotation(source));
    let named = first_name(game, source, targets);
    let mut affected=Vec::with_capacity(targets.len());
    for &target in targets {
        let Some(view) = game.view(target) else {
            continue;
        };
        let current = view.rotation();
        let same_level = view.level() == source.level;
        let moved = Relatives::position(axes.map(|relative| relative && same_level));
        let relatives = Relatives::direction(axes).union(moved).union(turned);
        if !command_teleport(game,target,source.level,position,relatives,facing.unwrap_or(current))?{continue;}
        affected.push(target);
        if let Some(look) = &look {
            look_at(game, target, source.anchor == Anchor::Eyes, look);
        }
    }
    if affected.is_empty(){return Ok(0);}
    let coordinates = || position.map(|value| Tag::String(format_fixed(value, DECIMALS)));
    Ok(game.send_tracked(
        source,
        &affected,
        |name| location_message("single", if targets.len()==1{named.unwrap_or(name)}else{name}, coordinates()),
        |count| location_message("multiple", Tag::Int(count), coordinates()),
    ))
}

fn location_message(form: &str, subject: Tag, coordinates: [Tag; 3]) -> Tag {
    let mut arguments = vec![subject];
    arguments.extend(coordinates);
    Text::translatable(&format!("commands.teleport.success.location.{form}"), arguments).into_tag()
}

fn first_name(game: &Game, source: &CommandSource, targets: &[Target]) -> Option<Tag> {
    targets.first().filter(|_| game.shows_success(source, true)).map(|&first| game.display_name_of(first))
}

fn to_entity(game: &mut Game, context: &Ctx, targets: &[Target], destination: Target) -> Result<i32, CommandError> {
    let named = first_name(game, &context.source, targets);
    let mut affected=Vec::with_capacity(targets.len());
    for &target in targets {
        let Some(view) = game.view(destination) else {
            continue;
        };
        let level = view.level();
        let (position, rotation) = (view.position(), view.rotation());
        if command_teleport(game,target,level,position,Relatives::NONE,rotation)?{affected.push(target);}
    }
    if affected.is_empty(){return Ok(0);}
    Ok(game.send_tracked(
        &context.source,
        &affected,
        |subject| entity_message("single",if targets.len()==1{named.unwrap_or(subject)}else{subject}, &game.display_name_of(destination)),
        |count| entity_message("multiple", Tag::Int(count), &game.display_name_of(destination)),
    ))
}

fn entity_message(form: &str, subject: Tag, destination: &Tag) -> Tag {
    let arguments = vec![subject, destination.clone()];
    Text::translatable(&format!("commands.teleport.success.entity.{form}"), arguments).into_tag()
}

pub(super) fn look_at(game: &mut Game, target: Target, from_eyes: bool, look: &Look) {
    let shared = &game.shared;
    let (point, entity) = match *look {
        Look::Position(point) => (point, None),
        Look::Entity(facing, anchor) => {
            let Some(view) = game.view(facing) else {
                return;
            };
            let eyes = anchor == Anchor::Eyes;
            (view.anchor_position(shared, eyes), Some((view.entity_id(), eyes)))
        }
    };
    match target {
        Target::Player(id) => {
            let Some(peer) = game.peers.get_mut(&id) else {
                return;
            };
            if let Listener::Play(player) = &mut peer.listener {
                player.look_at(shared, &peer.commands, from_eyes, point, entity);
            }
        }
        Target::Entity(level, id) => game.entity_look_at(level, id, from_eyes, point),
    }
}

fn command_teleport(game:&mut Game,target:Target,world:usize,position:[f64;3],flags:Relatives,rotation:[f32;2])->Result<bool,CommandError>{
    let location=calcite_plugins::Location{world,position,rotation};
    let (to,flags)=if let Target::Player(id)=target{
        let Some(destination)=game.plugin_destination(id,location,"COMMAND",flags)else{return Ok(false)};
        destination
    }else if let Target::Entity(level,id)=target && game.plugins.is_some(){
        let Some(entity)=game.entities[level].get(id) else{return Ok(false)};
        let uuid=entity.uuid;
        let origin=calcite_plugins::Location{world:level,position:entity.body.position,rotation:entity.body.rotation};
        match game.with_plugins(|vm,game|vm.entity_teleport(game,uuid,origin,location)){
            calcite_plugins::Motion::Allow=>(location,flags),
            calcite_plugins::Motion::Redirect(to)=>(to,Relatives::NONE),
            calcite_plugins::Motion::Cancel(_)|calcite_plugins::Motion::Handled=>return Ok(false),
        }
    }else{(location,flags)};
    perform(game,(target,to.world),to.position,flags,to.rotation)?;
    Ok(true)
}

pub(in crate::game) fn perform(
    game: &mut Game,
    (target, level): (Target, usize),
    position: [f64; 3],
    relatives: Relatives,
    rotation: [f32; 2],
) -> Result<(), CommandError> {
    if !in_spawnable_bounds(block_containing(position)) {
        return Err(failure("commands.teleport.invalidPosition", Vec::new()));
    }
    match target {
        Target::Player(id) => {
            game.set_camera(id, None);
            if game.player(id).is_some_and(|player| player.is_sleeping()) {
                game.wake_up(id, true);
            }
            if game.player(id).is_some_and(|player| player.is_removed()) {
                return Ok(());
            }
            if game.player(id).is_some_and(|player| player.level_index() != level) {
                game.teleport_player_across(id, level, (position, rotation, relatives));
                return Ok(());
            }
            game.remove_player_vehicle(id);
            let Some(peer) = game.peers.get_mut(&id) else {
                return Ok(());
            };
            if let Listener::Play(player) = &mut peer.listener {
                player.teleport(&game.shared, &peer.commands, position, rotation, relatives);
                let (entity, placed) = (player.entity_id(), player.position());
                game.entities[level].move_player(entity, placed);
            }
            game.flush_signals(id);
        }
        Target::Entity(from, id) => {
            let Some(entity) = game.entities[from].member_or_limb(id) else {
                return Ok(());
            };
            let (current, [current_y_rot, current_x_rot]) = (entity.body.position, entity.body.rotation);
            let change = [0, 1, 2].map(|axis| {
                if relatives.has_position(axis) { position[axis] - current[axis] } else { position[axis] }
            });
            let [y_rot, x_rot] = rotation;
            let y_rot = wrap_degrees(if relatives.has_y_rot() { y_rot - current_y_rot } else { y_rot });
            let x_rot = wrap_degrees(if relatives.has_x_rot() { x_rot - current_x_rot } else { x_rot });
            if from != level {
                game.teleport_entity_across(from, id, &Crossing { level, position: change, rotation: [y_rot, x_rot], relatives, arriving: Arriving::Command });
                return Ok(());
            }
            game.teleport_entity(level, id, change, [y_rot, x_rot], relatives);
            game.settle_teleported(level, id);
        }
    }
    Ok(())
}
