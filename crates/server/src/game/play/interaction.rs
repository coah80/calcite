use crate::outbox::Outbox;
use calcite_data::attribute_ids::{BLOCK_INTERACTION_RANGE, ENTITY_INTERACTION_RANGE};
use calcite_items::{EquipmentSlot, ItemStack, Patch};
use calcite_nbt::Tag;
use calcite_protocol::play::{self, ActionRequest, ItemAction, Serverbound, Sound};


use super::adventure::AdventureChecks;
use super::chat::{compound, text};
use super::chatting::Followup;
use super::digging::Digging;
use super::packet_report::{self, ACTION_PACKET};
use super::scores::Scores;
use super::sight::Signal;
use super::swing::{OFF_HAND, animation_of};
use super::{PlayListener, SPECTATOR};
use crate::physics::Aabb;
use crate::game::sounds::range;
use crate::game::blocks::{alternative_particle_packet, particle_packet, trail_packet, vibration_packet};
use crate::game::{Shared, send};
use crate::world::Level;
use crate::world::blocks::Pos;
use crate::world::interaction::{Effect, SOUND_SOURCE_BLOCKS, within_border};

const NO_ACK: i32 = -1;
const SEQUENCE_ERROR: &str = "java.lang.IllegalArgumentException: Expected packet sequence nr >= 0";
const EVENT_RANGE: f64 = 64.0;
const INTERACT_ANIMATION: &str = "minecraft:interact_animation";

pub struct Interaction {
    pub(super) digging: Digging,
    pub(super) adventure: AdventureChecks,
    ack: i32,
    paired_use:Option<(i64,i32,i32,bool)>,
}

impl Default for Interaction {
    fn default() -> Interaction {
        Interaction {
            digging: Digging::default(),
            adventure: AdventureChecks::default(),
            ack: NO_ACK,
            paired_use: None,
        }
    }
}

impl Interaction {
    pub fn reborn(&self) -> Interaction {
        Interaction {
            digging: Digging::default(),
            adventure: self.adventure.carried(),
            ack: self.ack,
            paired_use: None,
        }
    }

    pub fn ack(&mut self, sequence: i32) -> bool {
        if sequence < 0 {
            return false;
        }
        self.ack = self.ack.max(sequence);
        true
    }
}

pub fn digs(action: ItemAction) -> bool {
    matches!(
        action,
        ItemAction::StartDestroyBlock
            | ItemAction::ChangeDestroyDirection
            | ItemAction::AbortDestroyBlock
            | ItemAction::StopDestroyBlock
    )
}

pub fn within(from: [f64; 3], to: [f64; 3], reach: f64) -> bool {
    let distance: f64 = from.iter().zip(to).map(|(from, to)| (from - to) * (from - to)).sum();
    distance < reach * reach
}

impl PlayListener {
    pub(in crate::game) fn record_block_use(&mut self,tick:i64,hand:i32,sequence:i32,denied:bool){
        self.interaction.paired_use=Some((tick,hand,sequence,denied));
    }

    pub(in crate::game) fn paired_block_use(&mut self,tick:i64,hand:i32,sequence:i32)->Option<bool>{
        self.interaction.paired_use.take().and_then(|(when,used,previous,denied)|{
            (when==tick&&hand==used&&previous.checked_add(1)==Some(sequence)).then_some(denied)
        })
    }

    pub(super) fn interact(&mut self, packet: Serverbound, now: u64, followups: &mut Vec<Followup>) {
        match packet {
            Serverbound::UseItemOn(request) if self.movement.client_loaded() => {
                if self.interaction.ack(request.sequence) {
                    followups.push(Followup::UseItemOn { request, now });
                } else {
                    self.fail_use_item_on(request.hand, request.sequence, SEQUENCE_ERROR);
                }
            }
            Serverbound::UseItem(request) if self.movement.client_loaded() => {
                if self.interaction.ack(request.sequence) {
                    followups.push(Followup::UseItem { request, now });
                } else {
                    self.fail_packet(&packet_report::use_item(&request), SEQUENCE_ERROR);
                }
            }
            Serverbound::PickItemFromBlock { pos, include_data } => followups.push(Followup::PickBlock(pos, include_data)),
            Serverbound::Attack(entity) if self.movement.client_loaded() && self.game_mode != SPECTATOR => {
                self.last_action = now;
                followups.push(Followup::Attack(entity));
            }
            Serverbound::Interact(request) if self.movement.client_loaded() => {
                self.last_action = now;
                self.entity_data.set_shift_key_down(request.secondary);
                followups.push(Followup::Interact(request));
            }
            _ => {}
        }
    }

    pub(super) fn player_action(
        &mut self,
        request: &ActionRequest,
        now: u64,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
        followups: &mut Vec<Followup>,
    ) {
        if !self.movement.client_loaded() {
            return;
        }
        self.last_action = now;
        if !self.handle_dig(request, commands, shared, scores, followups) {
            self.ack_action(request.sequence);
        }
    }

    pub(super) fn ack_action(&mut self, sequence: i32) {
        if !self.interaction.ack(sequence) {
            self.fail_packet(ACTION_PACKET, SEQUENCE_ERROR);
        }
    }

    pub(super) fn fail_use_item_on(&mut self, hand: i32, sequence: i32, exception: &str) {
        self.fail_packet(&packet_report::use_item_on(hand, sequence), exception);
    }

    pub fn blocks_building(&self) -> bool {
        self.game_mode != SPECTATOR
    }

    pub(super) fn send_block_ack(&mut self, commands: &Outbox) {
        if self.interaction.ack > NO_ACK {
            send(commands, play::block_changed_ack(self.interaction.ack));
            self.interaction.ack = NO_ACK;
        }
    }

    pub(super) fn apply_effects(&mut self, commands: &Outbox, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Event { kind, pos, data, from_actor } => {
                    let position = pos.map(f64::from);
                    let packet = play::level_event(kind, play::pack_position(pos), data, false);
                    if !from_actor && within(self.position(), position, EVENT_RANGE) {
                        self.send_in_order(commands, packet.clone());
                    }
                    self.signal(Signal::Nearby {
                        position,
                        range: EVENT_RANGE,
                        packet,
                    });
                }
                Effect::Sound { event, position, volume, pitch, seed, from_actor } => {
                    let sound = Sound {
                        source: SOUND_SOURCE_BLOCKS,
                        position,
                        volume,
                        pitch,
                        seed,
                    };
                    self.play_sound_at(event, &sound, from_actor, commands);
                }
                Effect::Beacon(event) => self.signal(Signal::Beacon(event)),
                Effect::Crafted(crafted) => self.signal(Signal::Crafted(crafted)),
                Effect::Fall(fall) => self.signal(Signal::Fall(fall)),
                Effect::Primed(primed) => self.signal(Signal::Primed(primed)),
                Effect::Dispense(request) => self.signal(Signal::Dispense(request)),
                Effect::Shriek(pos, player) => self.signal(Signal::Shriek(pos, player)),
                Effect::Respond(pos, state, warning) => self.signal(Signal::Respond(pos, state, warning)),
                Effect::AvoidVibration(player) => self.signal(Signal::AvoidVibration(player)),
                Effect::Posted(posted) => self.signal(Signal::Posted(posted)),
                Effect::CatalystKill(kill) => self.signal(Signal::CatalystKill(kill)),
                Effect::Geyser(geyser) => self.signal(Signal::Geyser(geyser)),
                Effect::Bell(call) => self.signal(Signal::Bell(call)),
                Effect::PushUp(grown) => self.signal(Signal::PushUp(grown)),
                Effect::Template(template) => self.signal(Signal::Template(template)),
                Effect::Infest(pos) => self.signal(Signal::Infest(pos)),
                Effect::BlockExperience(pos, amount) => self.signal(Signal::BlockExperience(pos, amount)),
                Effect::Hatch(hatchling) => self.signal(Signal::Hatch(hatchling)),
                Effect::PortalSpawn(pos) => self.signal(Signal::PortalSpawn(pos)),
                Effect::Golem(golem) => {
                    self.defer_own_packets();
                    self.signal(Signal::Golem(golem));
                }
                Effect::ReleaseGolem(released) => {
                    self.defer_own_packets();
                    self.signal(Signal::ReleaseGolem(released));
                }
                Effect::ReleaseHive(release) => self.signal(Signal::ReleaseHive(release)),
                Effect::AngerBees(pos) => self.signal(Signal::AngerBees(pos)),
                Effect::Protector(removal) => self.signal(Signal::Protector(removal)),
                Effect::Experience(experience) => {
                    self.defer_own_packets();
                    self.signal(Signal::Experience(experience));
                }
                Effect::Drop(drop) => {
                    self.defer_own_packets();
                    self.signal(Signal::Drop(drop));
                }
                Effect::Global { kind, pos, data } => {
                    self.defer_own_packets();
                    self.signal(Signal::Global { kind, pos, data });
                }
                Effect::Particle(particle) => self.send_particles(commands, particle.position, particle_packet(&particle)),
                Effect::AlternativeParticle(particle) => self.send_particles(commands, particle.position, alternative_particle_packet(&particle)),
                Effect::Vibration(vibration) => self.send_particles(commands, vibration.position, vibration_packet(&vibration)),
                Effect::Trail(trail) => self.send_particles(commands, trail.position, trail_packet(&trail)),
            }
        }
    }

    fn send_particles(&mut self, commands: &Outbox, position: [f64; 3], packet: Vec<u8>) {
        if self.block_center_within(position, super::PARTICLE_RANGE) {
            self.send_in_order(commands, packet.clone());
        }
        self.signal(Signal::Particles { position, packet });
    }

    pub(super) fn play_sound_at(&mut self, event: impl Into<calcite_data::SoundEvent>, sound: &Sound, from_actor: bool, commands: &Outbox) {
        let (packet, fixed) = crate::game::sounds::event_packet(event.into(), sound);
        self.play_packet_at(packet, (sound.position, f64::from(fixed.unwrap_or_else(|| range(sound.volume)))), from_actor, commands);
    }

    pub(super) fn play_packet_at(&mut self, packet: Vec<u8>, (position, range): ([f64; 3], f64), from_actor: bool, commands: &Outbox) {
        if !from_actor && within(self.position(), position, range) {
            self.send_in_order(commands, packet.clone());
        }
        self.signal(Signal::Nearby { position, range, packet });
    }

    pub(in crate::game) fn resend_block(&mut self, commands: &Outbox, level: &Level, pos: Pos) {
        self.send_in_order(commands, play::block_update(play::pack_position(pos), i32::from(level.block(pos).id())));
    }

    pub(super) fn send_overlay(&self, commands: &Outbox, key: &str, argument: Tag) {
        let message = compound(vec![
            ("translate", text(key)),
            ("with", Tag::List(vec![argument])),
            ("color", text("red")),
        ]);
        let _ = commands.send(crate::game::SystemChat::new(&message, true).command(self.accepts_system_chat()));
    }

    pub(super) fn send_build_limit(&self, commands: &Outbox, too_high: bool, limit: i32) {
        let key = if too_high { "build.tooHigh" } else { "build.tooLow" };
        self.send_overlay(commands, key, Tag::Int(limit));
    }

    pub(super) fn send_spawn_protection(&self, commands: &Outbox, [x, y, z]: Pos) {
        self.send_overlay(commands, "build.spawn_protection", text(&format!("{x}, {y}, {z}")));
    }

    pub(super) fn within_block_reach(&self, shared: &Shared, pos: Pos, buffer: f64) -> bool {
        let reach = self.attributes.value(BLOCK_INTERACTION_RANGE) + buffer;
        block_within_reach(self.eye_position(shared, true), reach, pos)
    }

    pub(super) fn under_spawn_protection(&self, shared: &Shared, pos: Pos) -> bool {
        let spawn = &shared.world.respawn_data;
        if shared.world.levels[self.level].name != spawn.dimension
            || shared.players.op_names().is_empty()
            || shared.players.is_op(self.profile.id)
            || shared.properties.spawn_protection <= 0
        {
            return false;
        }
        let distance = (pos[0] - spawn.x).abs().max((pos[2] - spawn.z).abs());
        distance <= shared.properties.spawn_protection
    }

    pub(in crate::game) fn may_build(&self) -> bool {
        self.abilities.may_build()
    }

    pub(in crate::game) fn may_interact(&self, shared: &Shared, pos: Pos) -> bool {
        !self.under_spawn_protection(shared, pos) && within_border(&shared.world.levels[self.level].border, pos)
    }

    pub fn held_in(&self, hand: i32) -> ItemStack {
        let slot = if hand == OFF_HAND { EquipmentSlot::OffHand } else { EquipmentSlot::MainHand };
        self.inventory
            .item_by_slot(slot)
            .cloned()
            .unwrap_or_else(|| ItemStack::new(0, 0, Patch::default()))
    }

    pub fn consume_held(&mut self, hand: i32) {
        let slot = if hand == OFF_HAND { EquipmentSlot::OffHand } else { EquipmentSlot::MainHand };
        let left = self.inventory.item_by_slot(slot).cloned().map(|stack| stack.copy_with_count(stack.count - 1));
        self.inventory.set_item_by_slot(slot, left.filter(|stack| !stack.is_empty()));
    }

    pub fn swing_after_use(&mut self, commands: &Outbox, hand: i32, used: &ItemStack, to_self: bool) {
        self.swing_with(commands, hand, animation_of(used, INTERACT_ANIMATION), to_self);
    }

    pub fn within_interaction_range(&self, target: &Aabb, eye: [f64; 3], buffer: f64) -> bool {
        let reach = self.attributes.value(ENTITY_INTERACTION_RANGE) + buffer;
        target.distance_to_sqr(eye) < reach * reach
    }

    pub(super) fn main_hand(&self) -> Option<&ItemStack> {
        self.inventory
            .item_by_slot(EquipmentSlot::MainHand)
            .filter(|stack| !stack.is_empty())
    }
}

pub(super) fn block_within_reach(eye: [f64; 3], reach: f64, pos: Pos) -> bool {
    let distance: f64 = (0..3)
        .map(|axis| {
            let (min, max) = (f64::from(pos[axis]), f64::from(pos[axis]) + 1.0);
            let outside = (min - eye[axis]).max(eye[axis] - max).max(0.0);
            outside * outside
        })
        .sum();
    distance < reach * reach
}
