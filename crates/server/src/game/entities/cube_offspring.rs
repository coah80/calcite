use calcite_java::uuid::uuid_to_string;

use super::create_entity;
use super::mob;
use crate::game::Game;

impl Game {
    pub(super) fn split_dying_cube(&mut self, level: usize, id: i32) {
        let Some(mut parent) = self.entities[level].take(id) else {
            return;
        };
        let Some(split) = mob::split_cube(&mut parent) else {
            self.entities[level].restore(parent);
            return;
        };
        let parent_holder = uuid_to_string(parent.uuid);
        let team = self.scoreboard.team_of(&parent_holder).map(|team| team.name.clone());
        let mut packets = Vec::new();
        let mut children = Vec::new();
        let mut after = Vec::new();
        for offset in split.offsets {
            let Some(mut child) = create_entity(parent.kind, self.shared.next_entity_id()) else {
                continue;
            };
            after.extend(mob::convert_common(&parent, &mut child));
            if let Some(team) = &team {
                self.pass_team(team, &parent_holder, child.uuid, &mut packets);
            }
            mob::place_split(&mut parent, &mut child, split.half, offset, &mut after);
            children.push(child);
        }
        let position = parent.body.position;
        self.entities[level].restore(parent);
        self.scoreboard_packets(packets);
        self.apply_entity_effects(level, id, position, after);
        for child in children {
            self.spawn_with_reason(level, child, "SLIME_SPLIT");
        }
    }
}
