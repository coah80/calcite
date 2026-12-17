use calcite_data::registry;
use calcite_items::write_particle;
use calcite_protocol::play::{self, Particles};

use super::super::text::Text;
use super::super::play::FORCED_PARTICLE_RANGE;
use super::super::{Game, send};
use super::arguments::{PARTICLE_TYPES, entity, float, integer, particle, position};
use super::message::{CommandError, failure, string};
use super::{Ctx, Executor};
use crate::messages::ConnectionId;

const NAME: &str = "name";
const POS: &str = "pos";
const DELTA: &str = "delta";
const SPEED: &str = "speed";
const COUNT: &str = "count";
const VIEWERS: &str = "viewers";
const RANGE: f64 = 32.0;

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("particle name", |game, context| send_particles(game, context, Mode::Normal, Viewers::Everyone)),
    ("particle name pos", |game, context| send_particles(game, context, Mode::Normal, Viewers::Everyone)),
    ("particle name pos delta speed count", |game, context| {
        send_particles(game, context, Mode::Normal, Viewers::Everyone)
    }),
    ("particle name pos delta speed count force", |game, context| {
        send_particles(game, context, Mode::Force, Viewers::Everyone)
    }),
    ("particle name pos delta speed count force viewers", |game, context| {
        send_particles(game, context, Mode::Force, Viewers::Selected)
    }),
    ("particle name pos delta speed count normal", |game, context| {
        send_particles(game, context, Mode::Normal, Viewers::Everyone)
    }),
    ("particle name pos delta speed count normal viewers", |game, context| {
        send_particles(game, context, Mode::Normal, Viewers::Selected)
    }),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Normal,
    Force,
}

#[derive(Clone, Copy)]
enum Viewers {
    Everyone,
    Selected,
}

fn send_particles(game: &mut Game, context: &Ctx, mode: Mode, viewers: Viewers) -> Result<i32, CommandError> {
    let input = particle(context, NAME);
    let source = &context.source;
    let at = context.argument(POS).map_or(source.position, |_| position(context, POS).position(source));
    let spread = context.argument(DELTA).map_or([0.0; 3], |_| position(context, DELTA).position(source));
    let speed = context.argument(SPEED).map_or(0.0, |_| float(context, SPEED));
    let count = context.argument(COUNT).map_or(0, |_| integer(context, COUNT));
    let players: Vec<ConnectionId> = match viewers {
        Viewers::Everyone => game.in_game().map(|(id, _)| id).collect(),
        Viewers::Selected => game.get_players(entity(context, VIEWERS), source)?,
    };
    let mut encoded = Vec::new();
    write_particle(input.kind, &input.options, &mut encoded);
    let particles = Particles {
        particle: &encoded,
        override_limiter: mode == Mode::Force,
        position: at,
        spread: spread.map(|value| value as f32),
        speed: [speed; 3],
        randomization: 0,
        count,
        always_show: false,
    };
    let reached = game.send_level_particles(source.level, players, &particles);
    if reached == 0 {
        return Err(failure("commands.particle.failed", Vec::new()));
    }
    let name = registry(PARTICLE_TYPES)
        .and_then(|types| types.name_of(input.kind as usize))
        .unwrap_or_default();
    game.send_success(source, || Text::translatable("commands.particle.success", vec![string(name)]).into_tag(), true);
    Ok(reached)
}

impl Game {
    pub(in crate::game) fn send_level_particles(
        &self, level: usize, players: impl IntoIterator<Item = ConnectionId>, particles: &Particles<'_>,
    ) -> i32 {
        let packet = play::level_particles(particles);
        let range = if particles.override_limiter { FORCED_PARTICLE_RANGE } else { RANGE };
        let mut reached = 0;
        for id in players {
            let Some(player) = self.player(id) else { continue };
            if player.level_index() == level && player.block_center_within(particles.position, range)
                && let Some(peer) = self.peers.get(&id)
            {
                send(&peer.commands, packet.clone());
                reached += 1;
            }
        }
        reached
    }
}
