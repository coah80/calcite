use crate::outbox::Outbox;
use calcite_items::{EquipmentSlot, ItemStack};

use super::super::advancements::Broadcast;
use super::super::chatting::Followup;
use super::super::scores::Scores;
use crate::game::Shared;
use crate::game::filtering::Awaited;
use crate::messages::Command;
use crate::world::Level;
use crate::world::interaction::Experience;

pub struct Drop {
    pub stack: ItemStack,
    pub delta: [f64; 3],
    pub from_hand: bool,
}

pub enum GearChange {
    Equipped { id: i32, sounded: bool, equipped: bool },
    Set { id: i32, slot: EquipmentSlot, stack: Option<ItemStack> },
}

pub enum Outgoing {
    Command(Command),
    OpenMenu(super::Kind, calcite_nbt::Tag, Option<&'static str>),
    CloseMenu(i32, &'static str),
    Drag(super::Drag),
    SwapHands,
    PrepareAnvil(i32),
    PlayerDrop(super::PlayerDrop),
    Drop(Drop),
    Experience(Experience),
    Extract(Box<crate::game::plugins::smp_events::Extraction>),
}

pub struct Acting<'a, 'b> {
    pub commands: &'a Outbox,
    pub shared: &'a mut Shared,
    pub scores: &'a mut Scores<'b>,
    pub others: Vec<Broadcast>,
    pub level: usize,
    pub gear: Vec<GearChange>,
    pub named: Vec<String>,
    pub(super) anvil: Option<i32>,
    captures: bool,
    outgoing: Vec<Outgoing>,
}

impl<'a, 'b> Acting<'a, 'b> {
    pub fn new(
        commands: &'a Outbox,
        captures: bool,
        shared: &'a mut Shared,
        scores: &'a mut Scores<'b>,
        level: usize,
    ) -> Acting<'a, 'b> {
        Acting {
            commands,
            shared,
            scores,
            others: Vec::new(),
            level,
            gear: Vec::new(),
            named: Vec::new(),
            anvil: None,
            captures,
            outgoing: Vec::new(),
        }
    }

    pub fn world_level(&self) -> &Level {
        &self.shared.world.levels[self.level]
    }

    pub fn world_level_mut(&mut self) -> &mut Level {
        &mut self.shared.world.levels[self.level]
    }

    fn drain(&mut self) {
        if self.captures {
            self.outgoing.extend(self.commands.take().into_iter().map(Outgoing::Command));
        }
    }

    pub(super) fn defer(&mut self, action: Outgoing) {
        self.drain();
        self.outgoing.push(action);
    }

    pub(super) fn pending_click(&self) -> bool {
        matches!(self.outgoing.last(), Some(Outgoing::Drag(_) | Outgoing::PlayerDrop(_)))
    }

    pub fn drop_item(&mut self, drop: Drop) {
        self.defer(Outgoing::Drop(drop));
    }

    pub fn extract(&mut self, extraction: crate::game::plugins::smp_events::Extraction) {
        self.drain();
        self.outgoing.push(Outgoing::Extract(Box::new(extraction)));
    }

    pub fn pop_experience(&mut self, experience: Experience) {
        self.defer(Outgoing::Experience(experience));
    }

    pub fn finish(mut self, followups: &mut Vec<Followup>) {
        self.drain();
        if let Some(id) = self.anvil { self.outgoing.push(Outgoing::PrepareAnvil(id)); }
        if !self.outgoing.is_empty() {
            followups.push(Followup::Replay(self.outgoing));
        }
        if !self.gear.is_empty() {
            followups.push(Followup::MountGear(self.gear));
        }
        if !self.others.is_empty() {
            followups.push(Followup::Announce(self.others));
        }
        for name in self.named {
            followups.push(Followup::Filter { texts: vec![name], awaited: Awaited::Nothing });
        }
    }
}
