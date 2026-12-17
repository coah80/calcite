use calcite_data::game_rule_ids::ADVANCE_TIME;
use calcite_data::{TimelineData, timelines};
use calcite_protocol::play::{self, ClockUpdate};
use calcite_world::{ClockState, Clocks};

use super::{Game,send};
use calcite_plugins::PlayerTime;
use crate::world::World;

fn clock_update(world: &World, id: usize, state: ClockState) -> ClockUpdate {
    let stopped = state.paused || !world.rules.boolean(ADVANCE_TIME);
    ClockUpdate {
        id: id as i32,
        total_ticks: state.total_ticks,
        partial_tick: state.partial_tick,
        rate: if stopped { 0.0 } else { state.rate },
    }
}

pub fn clock_updates(world: &World) -> Vec<ClockUpdate> {
    world
        .clocks
        .states()
        .iter()
        .enumerate()
        .map(|(id, state)| clock_update(world, id, *state))
        .collect()
}

pub(super) fn default_clock(world:&World,level:usize)->Option<usize>{
    world.levels.get(level)?.dimension_type.default_clock.and_then(|key|world.clocks.id_of(key))
}

pub(super) fn adjust_clocks(world:&World,level:usize,time:PlayerTime,updates:&mut [ClockUpdate]){
    if time==PlayerTime::default(){return;}
    let Some(clock)=default_clock(world,level) else{return;};
    if let Some(update)=updates.iter_mut().find(|c|c.id as usize==clock){
        update.total_ticks=time.resolve(update.total_ticks);
        if !time.relative{update.partial_tick=0.0;update.rate=0.0;}
    }
}

struct TimeMarker {
    ticks: i32,
    period_ticks: Option<i32>,
}

impl TimeMarker {
    fn occurs_at(&self, total_ticks: i64) -> bool {
        match self.period_ticks {
            None => i64::from(self.ticks) == total_ticks,
            Some(period) => i64::from(self.ticks) == total_ticks % i64::from(period),
        }
    }

    fn resolve_time_to_move_to(&self, total_ticks: i64) -> i64 {
        let Some(period) = self.period_ticks.map(i64::from) else {
            return i64::from(self.ticks);
        };
        let duration = i64::from(self.ticks) - total_ticks % period;
        total_ticks + if duration > 0 { duration } else { period + duration }
    }
}

pub enum MoveResult {
    NoTimeMarkerFound,
    NotMoved,
    Moved,
}

pub fn clock_timelines(clock_name: &str) -> impl Iterator<Item = &'static TimelineData> + '_ {
    timelines().iter().filter(move |timeline| timeline.clock == clock_name)
}

fn time_marker(clock_name: &str, id: &str) -> Option<TimeMarker> {
    clock_timelines(clock_name)
        .filter_map(|timeline| {
            timeline
                .time_markers
                .iter()
                .find(|marker| marker.name == id)
                .map(|marker| TimeMarker {
                    ticks: marker.ticks,
                    period_ticks: timeline.period_ticks,
                })
        })
        .last()
}

pub(in crate::game) fn is_at_time_marker(clocks: &Clocks, clock: usize, marker_name: &str) -> bool {
    time_marker(clocks.name(clock), marker_name).is_some_and(|marker| marker.occurs_at(clocks.state(clock).total_ticks))
}

impl Game {
    pub(super) fn broadcast_clocks(&self,updates:&[ClockUpdate]){
        let world=&self.shared.world;
        let ordinary=play::set_time(world.data.game_time,updates);
        for (id,player) in self.in_game(){
            let packet=if player.player_time==PlayerTime::default(){ordinary.clone()}else{
                let mut adjusted=updates.to_vec();
                adjust_clocks(world,player.level_index(),player.player_time,&mut adjusted);
                play::set_time(world.data.game_time,&adjusted)
            };
            send(&self.peers[&id].commands,packet);
        }
    }

    pub(super) fn tick_clocks(&mut self) {
        if self.shared.world.rules.boolean(ADVANCE_TIME) {
            self.shared.world.clocks.tick();
        }
    }

    pub(super) fn modify_clock(&mut self, id: usize, change: impl FnOnce(&mut ClockState)) {
        let world = &mut self.shared.world;
        world.clocks.modify(id, change);
        for level in &world.levels {
            level.invalidate_attributes(&world.clocks);
            level.note_hazard(world.difficulty, &world.clocks);
        }
        let update = clock_update(world, id, world.clocks.state(id));
        self.broadcast_clocks(&[update]);
    }

    pub(super) fn move_to_time_marker(&mut self, clock: usize, marker_name: &str) -> MoveResult {
        let marker = time_marker(self.shared.world.clocks.name(clock), marker_name);
        let mut result = MoveResult::NoTimeMarkerFound;
        self.modify_clock(clock, |state| {
            let Some(marker) = marker else {
                return;
            };
            if marker.occurs_at(state.total_ticks) {
                result = MoveResult::NotMoved;
                return;
            }
            state.total_ticks = marker.resolve_time_to_move_to(state.total_ticks);
            state.partial_tick = 0.0;
            result = MoveResult::Moved;
        });
        result
    }
}
