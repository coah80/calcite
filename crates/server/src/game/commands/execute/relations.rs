use super::super::message::CommandError;
use super::super::{Ctx, Modifier, Sources, Target};
use crate::game::Game;
use crate::game::entities::controlling::controlling_passenger;
use crate::game::entities::{interaction, mob, ownable_owner, traceable_owner};

pub const RELATIONS: [(&str, Modifier); 8] = [
    ("owner", owner),
    ("leasher", leasher),
    ("target", target),
    ("attacker", attacker),
    ("vehicle", vehicle),
    ("controller", controller),
    ("origin", origin),
    ("passengers", passengers),
];

fn owner(game: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    Ok(related(game, context, of_entity(|game, level, id| {
        let owner = game.entities[level].get(id).and_then(ownable_owner);
        owner.map(|owner| by_uuid(game, owner, true)).unwrap_or_default()
    })))
}

fn attacker(game: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    Ok(related(game, context, |game, target| {
        let attacker = match target {
            Target::Entity(level, id) => {
                let entity = game.entities[level].get(id);
                if let Some(clicked) = entity.and_then(interaction::state) {
                    return clicked.attack.and_then(|attack| game.interaction_player(level, attack.player)).into_iter().collect();
                }
                entity.and_then(mob::state).and_then(|mob| mob.combat.hurt_by_mob).map(|hurt| hurt.uuid)
            }
            Target::Player(id) => game.player(id).and_then(|player| player.last_hurt_by_mob()),
        };
        attacker.map(|attacker| by_uuid(game, attacker, true)).unwrap_or_default()
    }))
}

fn leasher(game: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    Ok(related(game, context, of_entity(|game, level, id| {
        let holder = game.entities[level].get(id).and_then(|entity| entity.leash).and_then(|leash| leash.holder());
        holder.map(|holder| member(game, level, holder)).unwrap_or_default()
    })))
}

fn target(game: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    let mob_target = match context.source.entity {
        Some(Target::Entity(level, id)) if game.entities[level].get(id).and_then(mob::state).is_some() => game.valid_mob_target(level, id),
        _ => None,
    };
    Ok(related(game, context, of_entity(|game, level, id| {
        let entity = game.entities[level].get(id);
        if let Some(clicked) = entity.and_then(interaction::state) {
            return clicked.interaction.and_then(|used| game.interaction_player(level, used.player)).into_iter().collect();
        }
        mob_target.map(|target| member(game, level, target)).unwrap_or_default()
    })))
}

fn vehicle(game: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    Ok(related(game, context, |game, target| {
        super::super::vehicle_of(game, target).into_iter().collect()
    }))
}

fn passengers(game: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    Ok(related(game, context, of_entity(|game, level, id| {
        let riders = game.entities[level].get(id).map(|entity| entity.passengers.clone()).unwrap_or_default();
        riders.into_iter().flat_map(|rider| member(game, level, rider)).collect()
    })))
}

fn controller(game: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    Ok(related(game, context, of_entity(|game, level, id| {
        let store = &game.entities[level];
        let Some(entity) = store.get(id) else {
            return Vec::new();
        };
        let player_of = |id: i32| store.player_connection(id).and_then(|connection| game.player(connection).map(|player| (connection, player)));
        let Some(controller) = controlling_passenger(entity, store, |id| player_of(id).map(|(_, player)| player.hand_items())) else {
            return Vec::new();
        };
        match player_of(controller) {
            Some((connection, _)) => vec![Target::Player(connection)],
            None => vec![Target::Entity(level, controller)],
        }
    })))
}

fn origin(game: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    Ok(related(game, context, of_entity(|game, level, id| {
        let owner = game.entities[level].get(id).and_then(traceable_owner);
        owner.map(|(owner, living)| by_uuid(game, owner, living)).unwrap_or_default()
    })))
}

fn member(game: &Game, level: usize, id: i32) -> Vec<Target> {
    if game.entities[level].get(id).is_some() {
        return vec![Target::Entity(level, id)];
    }
    game.in_game().filter(|(_, player)| player.entity_id() == id).map(|(connection, _)| Target::Player(connection)).collect()
}

fn by_uuid(game: &Game, uuid: u128, living: bool) -> Vec<Target> {
    let found = game.target_by_uuid(uuid);
    found.filter(|&target| !living || game.view(target).is_some_and(|view| view.is_living())).into_iter().collect()
}

fn of_entity(find: impl Fn(&Game, usize, i32) -> Vec<Target>) -> impl Fn(&Game, Target) -> Vec<Target> {
    move |game, target| match target {
        Target::Entity(level, id) => find(game, level, id),
        Target::Player(_) => Vec::new(),
    }
}

fn related(game: &Game, context: &Ctx, find: impl Fn(&Game, Target) -> Vec<Target>) -> Sources {
    let source = &context.source;
    let Some(entity) = source.entity else {
        return Sources::new();
    };
    find(game, entity)
        .into_iter()
        .filter_map(|target| {
            game.view(target)
                .filter(|view| !view.is_removed())
                .map(|view| source.with_entity(target, view, &game.shared))
        })
        .collect()
}
