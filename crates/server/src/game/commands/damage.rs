use calcite_data::damage_type_ids::{GENERIC, GENERIC_KILL};
use calcite_data::{damage_types, entity_is};
use calcite_nbt::Tag;

use super::super::play::{Culprit, DamageSource};
use super::super::text::Text;
use super::super::Game;
use super::super::entities::{Member, mob};
use super::arguments::{entity, float, identifier, position};
use super::message::{CommandError, escaped, failure};
use super::{Ctx, Executor, Target, View};

const TARGET: &str = "target";
const TARGETS: &str = "targets";
const AMOUNT: &str = "amount";
const DAMAGE_TYPE: &str = "damageType";
const LOCATION: &str = "location";
const ENTITY: &str = "entity";
const CAUSE: &str = "cause";
const PROJECTILE: &str = "Projectile";
const POSITIONED_PROJECTILES: [&str; 2] = ["FireworkRocketEntity", "AbstractThrownPotion"];

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("damage target amount", damage_generic),
    ("damage target amount damageType", damage_typed),
    ("damage target amount damageType at location", damage_at),
    ("damage target amount damageType by entity", damage_by),
    ("damage target amount damageType by entity from cause", damage_by_from),
    ("kill", kill_self),
    ("kill targets", kill_targets),
];

fn damage_type(context: &Ctx) -> usize {
    let key = identifier(context, DAMAGE_TYPE);
    damage_types()
        .iter()
        .position(|damage_type| damage_type.name == key)
        .unwrap_or_else(|| panic!("{key} is a vanilla damage type"))
}

fn culprit(game: &Game, context: &Ctx, name: &str) -> Result<(Target, Culprit), CommandError> {
    let target = game.get_entity(entity(context, name), &context.source)?;
    let view = game.view(target).ok_or_else(|| failure("argument.entity.notfound.entity", Vec::new()))?;
    let mut culprit = view.culprit(game).aimed(view.aim(&game.shared));
    if let View::Entity(_, entity) = view {
        culprit.tamer = game.tamer_of(entity);
    }
    Ok((target, culprit))
}

fn damage_generic(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let target = game.get_entity(entity(context, TARGET), &context.source)?;
    damage(game, context, target, DamageSource::of(GENERIC.get()))
}

fn damage_typed(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let target = game.get_entity(entity(context, TARGET), &context.source)?;
    damage(game, context, target, DamageSource::of(damage_type(context)))
}

fn damage_at(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let target = game.get_entity(entity(context, TARGET), &context.source)?;
    let mut source = DamageSource::of(damage_type(context));
    source.position = Some(position(context, LOCATION).position(&context.source));
    damage(game, context, target, source)
}

fn damage_by(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let target = game.get_entity(entity(context, TARGET), &context.source)?;
    let mut source = DamageSource::of(damage_type(context));
    let (direct, attacker) = culprit(game, context, ENTITY)?;
    source.direct = Some(attacker.clone());
    source.causing = Some(attacker);
    source.projectile_motion = projectile_knockback(game, direct, target);
    damage(game, context, target, source)
}

fn damage_by_from(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let target = game.get_entity(entity(context, TARGET), &context.source)?;
    let mut source = DamageSource::of(damage_type(context));
    let (direct, attacker) = culprit(game, context, ENTITY)?;
    source.direct = Some(attacker);
    source.causing = Some(culprit(game, context, CAUSE)?.1);
    source.projectile_motion = projectile_knockback(game, direct, target);
    damage(game, context, target, source)
}

fn projectile_knockback(game: &Game, direct: Target, target: Target) -> Option<[f64; 2]> {
    let View::Entity(_, projectile) = game.view(direct)? else {
        return None;
    };
    if !entity_is(projectile.kind, PROJECTILE) {
        return None;
    }
    if POSITIONED_PROJECTILES.iter().any(|class| entity_is(projectile.kind, class)) {
        let [x, _, z] = game.view(target)?.position();
        return Some([x - projectile.body.position[0], z - projectile.body.position[2]]);
    }
    Some([projectile.body.delta[0], projectile.body.delta[2]])
}

fn hurt(game: &mut Game, target: Target, source: &DamageSource, amount: f32) -> Result<bool, CommandError> {
    match target {
        Target::Player(id) => Ok(game.hurt_player(id,source,amount).unwrap_or(false)),
        Target::Entity(level, id) => game.trapping_loot(|game| game.hurt_member(level, Member::Entity(id), source, amount)).map_err(escaped),
    }
}

fn damage(game: &mut Game, context: &Ctx, target: Target, source: DamageSource) -> Result<i32, CommandError> {
    let amount = float(context, AMOUNT);
    let name = game.display_name_of(target);
    if !hurt(game, target, &source, amount)? {
        return Err(failure("commands.damage.invulnerable", Vec::new()));
    }
    game.send_success(
        &context.source,
        || Text::translatable("commands.damage.success", vec![Tag::Float(amount), name]).into_tag(),
        true,
    );
    Ok(1)
}

fn kill_self(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let target = game.entity_or_error(&context.source)?;
    kill(game, context, &[target])
}

fn kill_targets(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.get_entities(entity(context, TARGETS), &context.source)?;
    kill(game, context, &targets)
}

fn kill(game: &mut Game, context: &Ctx, targets: &[Target]) -> Result<i32, CommandError> {
    let named = targets.len() == 1;
    let mut only = None;
    for &target in targets {
        let living = game.view(target).is_some_and(View::is_living);
        match target {
            Target::Entity(level, id) if game.entities[level].get(id).is_some_and(mob::dragon::is_dragon) => {
                if named {
                    only = game.entities[level].get(id).map(|entity| entity.display_name(None));
                }
                game.kill_dragon(level, id);
            }
            Target::Entity(level, id) if game.is_limb(level, id) => {
                if named {
                    only = Some(game.display_name_of(target));
                }
                game.kill_limb(level, id);
            }
            Target::Entity(level, id) if !living => {
                if named {
                    only = game.entities[level].get(id).map(|entity| entity.display_name(None));
                }
                if game.cancel_hanging_break(level, id, "DEFAULT", None) { continue; }
                game.kill_hanging(level, id);
                game.crystal_killed(level, id);
                game.discard_entity(level, id);
            }
            _ => {
                let before = (named && matches!(target, Target::Entity(..))).then(|| game.display_name_of(target));
                hurt(game, target, &DamageSource::of(GENERIC_KILL.get()), f32::MAX)?;
                only = before;
            }
        }
    }
    let single = |name: Tag| Text::translatable("commands.kill.success.single", vec![name]).into_tag();
    let multiple = |count: i32| Text::translatable("commands.kill.success.multiple", vec![Tag::Int(count)]).into_tag();
    match targets {
        [target] => {
            let name = only.unwrap_or_else(|| game.display_name_of(*target));
            game.send_success(&context.source, || single(name), true);
            Ok(1)
        }
        _ => Ok(game.send_tracked(&context.source, targets, single, multiple)),
    }
}
