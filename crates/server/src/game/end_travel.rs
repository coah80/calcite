use super::{Game, Listener, Peer};
use super::dimensions::{PortalTicket, PortalTravel, portal_transition};
use super::play::{Arrival, Broadcast, PlayListener, PortalUse, Relatives, Transition};
use super::respawning::find_destination;
use crate::messages::ConnectionId;
use crate::world::end_platform::END_SPAWN_POINT;
use crate::world::portal_kind::{END, OVERWORLD};
use crate::world::spawn::SpawnRule;

const WEST: f32 = 90.0;
const PLAYER_DROP: f64 = 1.0;

impl Game {
    pub(super) fn end_portal_destination(&mut self, id: ConnectionId) -> Option<PortalTravel> {
        let from = self.player(id)?.level_index();
        if self.shared.world.levels[from].name == END {
            self.end_exit(id)
        } else {
            self.end_entrance()
        }
    }

    fn end_entrance(&mut self) -> Option<PortalTravel> {
        let to = self.shared.world.level_index(END)?;
        let [x, y, z] = END_SPAWN_POINT;

        let position = [f64::from(x) + 0.5, f64::from(y) - PLAYER_DROP, f64::from(z) + 0.5];
        let mut transition = portal_transition(to, position, 0.0);
        transition.rotation = [WEST, 0.0];
        transition.relatives = Relatives::DELTA.union(Relatives::rotation(false, true));
        Some(PortalTravel { transition, ticket: Some(PortalTicket { level: to, at: None }) })
    }

    fn end_exit(&mut self, id: ConnectionId) -> Option<PortalTravel> {
        let player = self.player(id)?;
        let size = player.standing_size(&self.shared);
        let config = player.respawn_config();
        let rule = SpawnRule::of(self.shared.settings.default_game_mode);
        let destination = find_destination(&mut self.shared.world, config.as_ref(), size, rule, false);
        let rebirth = destination.rebirth;
        let transition = Transition {
            level: rebirth.level,
            position: rebirth.arrival.position,
            rotation: [rebirth.arrival.yaw, rebirth.arrival.pitch],
            relatives: Relatives::NONE,
            missing_respawn_block: rebirth.missing_block,
            arrival: Arrival::Quiet,
        };
        Some(PortalTravel { transition, ticket: None })
    }

    pub(super) fn gateway_destination(&mut self, id: ConnectionId, used: PortalUse) -> Option<PortalTravel> {
        let level = self.player(id).map(PlayListener::level_index)?;
        self.shared.world.search_gateway_exit(level, used.entry);
        let position = self.shared.world.levels[level].gateway_destination(used.entry)?;
        let mut transition = portal_transition(level, position, 0.0);
        transition.arrival = Arrival::Quiet;
        Some(PortalTravel { transition, ticket: Some(PortalTicket { level, at: None }) })
    }

    pub(super) fn trigger_credits_return(&mut self, id: ConnectionId) {
        let mut announcements: Vec<Broadcast> = Vec::new();
        if let Some(Peer { listener: Listener::Play(player), commands, .. }) = self.peers.get_mut(&id) {
            player.trigger_changed_dimension((END, OVERWORLD), commands, &self.shared, &self.scoreboard, &mut announcements);
        }
        self.announce(id, &announcements);
    }

    pub(super) fn show_end_credits(&mut self, id: ConnectionId) {
        if self.player(id).is_some_and(|player| player.vehicle().is_some()) {
            self.stop_player_riding(id);
        }
        let Some(level) = self.player(id).map(PlayListener::level_index) else {
            return;
        };
        self.leave_level(id, level);
        self.with_player(id, |player, commands, _| player.roll_credits(commands));
    }
}
