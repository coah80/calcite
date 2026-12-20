use crate::outbox::Outbox;
use calcite_data::command_tree;
use calcite_protocol::play;


use super::PlayListener;
use crate::game::commands::enabled_features;
use crate::game::send;

const PERMISSION_EVENT_BASE: u8 = 24;

pub fn send_permission_level(commands: &Outbox, entity_id: i32, level: u8, labels: &play::CommandChanges) {
    send(commands, play::entity_event(entity_id, PERMISSION_EVENT_BASE + level));
    send_tree(commands, level, labels);
}

fn send_tree(commands:&Outbox, level:u8, labels:&play::CommandChanges) {
    let level = if labels.added.is_empty() && labels.removed.is_empty() {level} else {4};
    send(commands, play::plugin_commands(command_tree(level, enabled_features()), labels));
}

impl PlayListener {
    pub fn send_commands(&self,commands:&Outbox,level:u8) {
        send_tree(commands,level,&self.plugin_commands);
    }

    pub fn send_permission_level(&self, commands: &Outbox, level: u8) {
        send_permission_level(commands, self.entity_id, level, &self.plugin_commands);
    }
}
