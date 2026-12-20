use crate::outbox::Outbox;
use calcite_data::damage_type_ids::BAD_RESPAWN_POINT;
use calcite_protocol::play;
use calcite_world::Spawn;


use super::PlayListener;
use super::block_item::Used;
use super::sight::Signal;
use crate::game::explosion::{Explosion, Interaction};
use crate::game::sounds::sound_id;
use crate::game::text::Text;
use crate::game::{Shared, send};
use crate::world::blocks::Pos;
use crate::world::explosion::Calculator;

const SET_SPAWN_SOUND: &str = "minecraft:block.respawn_anchor.set_spawn";
const SET_SPAWN_MESSAGE: &str = "block.minecraft.set_spawn";
const BLAST_RADIUS: f32 = 5.0;
const CENTER: f64 = 0.5;

impl PlayListener {
    pub(super) fn use_charged_anchor(&mut self, pos: Pos, commands: &Outbox, shared: &mut Shared) -> Used {
        let level = &mut shared.world.levels[self.level];
        if !level.block_flag(calcite_data::env_ids::RESPAWN_ANCHOR_WORKS, pos) {
            let state = level.block(pos);
            let in_water = level.detonate_anchor(pos);
            let mut effects = Vec::new();
            level.drain_events(&mut effects);
            self.apply_effects(commands, effects);
            self.signal(Signal::Explode(state, Box::new(Explosion {
                center: pos.map(|axis| f64::from(axis) + CENTER),
                radius: BLAST_RADIUS,
                fire: true,
                interaction: Interaction::Block,
                calculator: Calculator::Anchor { pos, in_water },
                source: None,
                owner: None,
                silent: false,
                damage: Some(BAD_RESPAWN_POINT.get()),
                wind: None,
                shaped: None,
            })));
            self.defer_own_packets();
            return Used::Success { to_self: true };
        }
        let dimension = level.name.clone();
        if self.respawn_config().is_some_and(|config| config.dimension == dimension && config.position == pos) {
            return Used::Consume;
        }
        let [x, y, z] = pos;
        self.set_respawn(&Spawn { dimension, x, y, z, yaw: 0.0, pitch: 0.0 }, false);
        if self.accepts_system_chat() {
            send(commands, play::system_chat(&Text::translatable(SET_SPAWN_MESSAGE, Vec::new()).into_tag(), false));
        }
        let level = &mut shared.world.levels[self.level];
        level.play_sound(sound_id(SET_SPAWN_SOUND), pos, 1.0, 1.0);
        let mut effects = Vec::new();
        level.drain_events(&mut effects);
        self.apply_effects(commands, effects);
        Used::Success { to_self: true }
    }
}
