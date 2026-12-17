use crate::outbox::Outbox;
use calcite_protocol::play::{self, Position};


use super::super::relative::Relatives;
use super::{CLIENT_LOAD_TICKS, Movement, Situation};
use crate::game::send;

const TELEPORT_RESEND_TICKS: i32 = 20;

impl Movement {
    pub fn teleport_after_respawn(&mut self, commands: &Outbox) {
        let (position, rotation, head) = (self.body.position, self.body.rotation, self.body.head);
        self.teleport(commands, position, rotation, Relatives::NONE);
        self.body.head = head;
        self.reset_position();
        self.waiting_for_respawn = false;
        self.load_timeout = CLIENT_LOAD_TICKS;
    }

    pub(in crate::game::play) fn update_awaiting_teleport(&mut self, situation: &Situation) -> bool {
        let Some(position) = self.awaiting_position else {
            self.awaiting_teleport_time = self.tick_count;
            return false;
        };
        if self.tick_count - self.awaiting_teleport_time > TELEPORT_RESEND_TICKS {
            self.awaiting_teleport_time = self.tick_count;
            let rotation = self.body.rotation;
            self.teleport(situation.commands, position, rotation, Relatives::NONE);
        }
        true
    }

    pub fn resend_position(&mut self, commands: &Outbox) {
        let (position, rotation) = (self.body.position, self.body.rotation);
        self.teleport(commands, position, rotation, Relatives::NONE);
    }

    pub fn teleport_to(
        &mut self,
        commands: &Outbox,
        change: [f64; 3],
        rotation: [f32; 2],
        relatives: Relatives,
    ) {
        self.relocate(commands, change, rotation, relatives);
        self.reset_flying_ticks();
    }

    pub fn relocate(&mut self, commands: &Outbox, change: [f64; 3], rotation: [f32; 2], relatives: Relatives) {
        self.teleport(commands, change, rotation, relatives);
        self.reset_position();
    }

    pub(in crate::game::play) fn teleport(
        &mut self,
        commands: &Outbox,
        [x, y, z]: [f64; 3],
        [yaw, pitch]: [f32; 2],
        relatives: Relatives,
    ) {
        self.plugin_teleport=false;
        self.teleport_with_motion(commands,[x,y,z],[0.0;3],[yaw,pitch],relatives);
    }

    pub(in crate::game::play) fn teleport_with_motion(
        &mut self,
        commands:&Outbox,
        [x,y,z]:[f64;3],
        motion:[f64;3],
        [yaw,pitch]:[f32;2],
        relatives:Relatives,
    ){
        self.awaiting_teleport_time = self.tick_count;
        self.awaiting_teleport = self.awaiting_teleport.wrapping_add(1);
        if self.awaiting_teleport == i32::MAX {
            self.awaiting_teleport = 0;
        }
        self.body.teleport_from(self.known_movement(), [x, y, z], [yaw, pitch], relatives);
        for (delta,value) in self.body.delta.iter_mut().zip(motion) {
            *delta+=value;
        }
        self.awaiting_position = Some(self.body.position);
        send(
            commands,
            play::player_position_with_motion(
                self.awaiting_teleport,
                &Position {
                    x,
                    y,
                    z,
                    yaw,
                    pitch,
                    relatives: relatives.bits(),
                },
                motion,
            ),
        );
    }
}
