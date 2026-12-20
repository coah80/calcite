use crate::outbox::Outbox;
use calcite_data::game_rule_ids::{PLAYERS_NETHER_PORTAL_CREATIVE_DELAY, PLAYERS_NETHER_PORTAL_DEFAULT_DELAY};
use calcite_data::BlockState;
use calcite_world::GameRules;

use calcite_protocol::play;


use super::PlayListener;
use super::chat::{compound, text};
use crate::game::portal_process::{PortalProcess, PortalUse, advance, set_inside};
use crate::game::{Shared, send};
use crate::world::blocks::Pos;
use crate::world::portal_kind::{END, PortalKind, portal_kind};

const PLAYER_CHANGING_DELAY: i32 = 10;
const WIN_GAME: u8 = 4;
const CANNOT_TELEPORT: &str = "spectator.cannot_teleport";

#[derive(Default)]
pub struct Portaling {
    process: Option<PortalProcess>,
    credits_due: bool,
    entered_gateways: Vec<(Pos, Pos)>,
}

fn transition_time(kind: PortalKind, rules: &GameRules, invulnerable: bool) -> i32 {
    match kind {
        PortalKind::Nether => {
            let rule = if invulnerable { PLAYERS_NETHER_PORTAL_CREATIVE_DELAY } else { PLAYERS_NETHER_PORTAL_DEFAULT_DELAY };
            rules.int(rule).max(0)
        }
        PortalKind::End | PortalKind::Gateway => 0,
    }
}

impl PlayListener {
    pub fn can_use_portal(&self) -> bool {
        self.vehicle.is_none() && self.is_alive() && !self.combat.removed && !self.is_sleeping()
    }

    pub fn set_portal_cooldown(&mut self) {
        self.timers.portal_cooldown = PLAYER_CHANGING_DELAY;
    }

    fn set_as_inside_portal(&mut self, kind: PortalKind, pos: Pos) {
        if self.timers.portal_cooldown > 0 {
            self.set_portal_cooldown();
            return;
        }
        set_inside(&mut self.portaling.process, kind, pos);
    }

    pub(in crate::game) fn handle_portal(&mut self, shared: &Shared) -> Option<PortalUse> {
        if !self.movement.changing_dimension && self.timers.portal_cooldown > 0 {
            self.timers.portal_cooldown -= 1;
        }
        let allowed = self.can_use_portal();
        let invulnerable = self.abilities.invulnerable();
        let used = advance(&mut self.portaling.process, allowed, |kind| transition_time(kind, &shared.world.rules, invulnerable))?;
        self.set_portal_cooldown();
        Some(used)
    }

    pub fn send_cannot_teleport(&self, commands: &Outbox) {
        let message = compound(vec![("translate", text(CANNOT_TELEPORT)), ("color", text("red"))]);
        send(commands, play::system_chat(&message, true));
    }

    pub fn take_credits_due(&mut self) -> bool {
        std::mem::take(&mut self.portaling.credits_due)
    }

    pub(super) fn portal_inside(&mut self, (pos, cursor): (Pos, Pos), state: BlockState, shared: &Shared) {
        if !self.can_use_portal() {
            return;
        }
        if shared.world.levels[self.level].plugin_events.smp.enter && let Some(kind) = portal_kind(state) {
            let uuid = self.uuid();
            self.smp_action(move |game, id, level| {
                if !game.cancel_portal_enter(level, uuid, kind, pos) {
                    game.with_player(id, |p, _, shared| { if p.level_index() == level { p.enter_portal(pos, cursor, state, shared); } });
                }
            });
            return;
        }
        self.enter_portal(pos, cursor, state, shared);
    }

    fn enter_portal(&mut self, pos: Pos, cursor: Pos, state: BlockState, shared: &Shared) {
        let level = &shared.world.levels[self.level];
        match portal_kind(state) {
            Some(kind @ PortalKind::Nether) => self.set_as_inside_portal(kind, pos),
            Some(PortalKind::End) if level.name == END && !self.carried.seen_credits() => self.show_end_credits(),
            Some(kind @ PortalKind::End) => self.set_as_inside_portal(kind, pos),
            Some(kind @ PortalKind::Gateway) if level.gateway_open(pos) => {
                self.set_as_inside_portal(kind, pos);
                self.portaling.entered_gateways.push((pos, cursor));
            }
            Some(PortalKind::Gateway) | None => {}
        }
    }

    pub fn take_entered_gateways(&mut self) -> Vec<(Pos, Pos)> {
        std::mem::take(&mut self.portaling.entered_gateways)
    }

    fn show_end_credits(&mut self) {
        self.combat.removed = true;
        self.portaling.credits_due = true;
    }

    pub fn roll_credits(&mut self, commands: &Outbox) {
        if self.movement.won_game {
            return;
        }
        self.movement.won_game = true;
        send(commands, play::game_event(WIN_GAME, 0.0));
        self.carried.mark_credits_seen();
    }

    pub fn end_credits(&mut self) {
        self.movement.won_game = false;
    }

    pub fn seen_credits(&self) -> bool {
        self.carried.seen_credits()
    }

    pub fn has_won_game(&self) -> bool {
        self.movement.won_game
    }
}
