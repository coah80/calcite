use calcite_data::game_rule_ids::{COMMAND_BLOCK_OUTPUT, LOG_ADMIN_COMMANDS, SEND_COMMAND_FEEDBACK};
use std::rc::Rc;

use calcite_nbt::Tag;
use calcite_protocol::plain_text;

use super::super::chat::{ChatTypeBinding, PlayerChatMessage};
use super::super::text::Text;
use super::super::{Game, Shared};
use super::super::play::PlayListener;
use super::target::{Target, View};
use super::execution::Callback;
use super::message::{CommandError, failure};
use crate::log;
use crate::messages::ConnectionId;
use crate::world::World;

pub const OWNER_LEVEL: u8 = 4;
pub const SELECTOR_LEVEL: u8 = 2;
pub const FUNCTION_LEVEL: u8 = 2;
const CONSOLE_NAME: &str = "Server";
const RCON_NAME: &str = "Rcon";
const SIGN_NAME: &str = "Sign";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Console,
    Rcon,
    Player(ConnectionId),
    CommandBlock,
    Tracer,
    Null,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Feet,
    Eyes,
}

#[derive(Debug, Clone)]
pub enum Names {
    Entity,
    Fixed(Rc<(String, Tag)>),
}

impl Names {
    pub fn fixed(text: String, display: Tag) -> Names {
        Names::Fixed(Rc::new((text, display)))
    }
}

#[derive(Debug, Clone)]
pub struct CommandSource {
    pub origin: Origin,
    pub entity: Option<Target>,
    pub eye_height: f64,
    pub names: Names,
    pub permission: u8,
    pub command_access: Option<std::sync::Arc<[Option<bool>]>>,
    pub silent: bool,
    pub position: [f64; 3],
    pub rotation: [f32; 2],
    pub level: usize,
    pub anchor: Anchor,
    pub callback: Callback,
    pub signed_arguments: Vec<(String, PlayerChatMessage)>,
    pub validation: Validation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Validation {
    Immediate,
    Deferred { namespaced: bool },
}

pub type Source = Rc<CommandSource>;
pub type Sources = smallvec::SmallVec<[Source; 1]>;

impl CommandSource {
    pub fn console(world: &World) -> CommandSource {
        let spawn = &world.respawn_data;
        CommandSource {
            origin: Origin::Console,
            command_access: None,
            entity: None,
            eye_height: 0.0,
            names: Names::fixed(CONSOLE_NAME.to_owned(), Tag::String(CONSOLE_NAME.to_owned())),
            permission: OWNER_LEVEL,
            silent: false,
            position: [spawn.x, spawn.y, spawn.z].map(f64::from),
            rotation: [0.0, 0.0],
            level: world.level_index(&spawn.dimension).unwrap_or(0),
            anchor: Anchor::Feet,
            callback: Callback::empty(),
            signed_arguments: Vec::new(),
            validation: Validation::Immediate,
        }
    }

    pub fn rcon(world: &World) -> CommandSource {
        CommandSource {
            origin: Origin::Rcon,
            names: Names::fixed(RCON_NAME.to_owned(), Tag::String(RCON_NAME.to_owned())),
            ..CommandSource::console(world)
        }
    }

    pub fn compilation(permission: u8, namespaced: bool) -> CommandSource {
        CommandSource {
            origin: Origin::Console,
            command_access: None,
            entity: None,
            eye_height: 0.0,
            names: Names::fixed(String::new(), Tag::String(String::new())),
            permission,
            silent: false,
            position: [0.0; 3],
            rotation: [0.0, 0.0],
            level: 0,
            anchor: Anchor::Feet,
            callback: Callback::empty(),
            signed_arguments: Vec::new(),
            validation: Validation::Deferred { namespaced },
        }
    }

    pub fn player(id: ConnectionId, player: &PlayListener, shared: &Shared, permission: u8) -> CommandSource {
        CommandSource {
            origin: Origin::Player(id),
            command_access: player.command_access.clone(),
            entity: Some(Target::Player(id)),
            eye_height: player.eye_height(shared),
            names: Names::Entity,
            permission,
            silent: false,
            position: player.position(),
            rotation: player.rotation(),
            level: player.level_index(),
            anchor: Anchor::Feet,
            callback: Callback::empty(),
            signed_arguments: Vec::new(),
            validation: Validation::Immediate,
        }
    }

    pub fn sign(level: usize, position: [f64; 3], entity: Option<(ConnectionId, f64)>) -> CommandSource {
        let (target, eye_height, names) = match entity {
            Some((id, eye_height)) => (Some(Target::Player(id)), eye_height, Names::Entity),
            None => (None, 0.0, Names::fixed(SIGN_NAME.to_owned(), Tag::String(SIGN_NAME.to_owned()))),
        };
        CommandSource {
            origin: Origin::Null,
            entity: target,
            eye_height,
            names,
            permission: SELECTOR_LEVEL,
            command_access: None,
            silent: false,
            position,
            rotation: [0.0, 0.0],
            level,
            anchor: Anchor::Feet,
            callback: Callback::empty(),
            signed_arguments: Vec::new(),
            validation: Validation::Immediate,
        }
    }

    pub fn command_block(level: usize, position: [f64; 3], y_rot: f32, name: (String, Tag), tracked: bool) -> CommandSource {
        CommandSource {
            origin: if tracked { Origin::CommandBlock } else { Origin::Null },
            entity: None,
            eye_height: 0.0,
            names: Names::fixed(name.0, name.1),
            permission: SELECTOR_LEVEL,
            command_access: None,
            silent: false,
            position,
            rotation: [y_rot, 0.0],
            level,
            anchor: Anchor::Feet,
            callback: Callback::empty(),
            signed_arguments: Vec::new(),
            validation: Validation::Immediate,
        }
    }

    pub fn with_entity(&self, target: Target, view: View, shared: &Shared) -> Source {
        Rc::new(CommandSource {
            origin: self.origin,
            entity: Some(target),
            eye_height: view.eye_height(shared),
            names: Names::Entity,
            permission: self.permission,
            command_access: self.command_access.clone(),
            silent: self.silent,
            position: self.position,
            rotation: self.rotation,
            level: self.level,
            anchor: self.anchor,
            callback: self.callback.clone(),
            signed_arguments: self.signed_arguments.clone(),
            validation: self.validation,
        })
    }

    pub fn anchored_position(&self) -> [f64; 3] {
        let [x, y, z] = self.position;
        match (self.anchor, self.entity) {
            (Anchor::Eyes, Some(_)) => [x, y + self.eye_height, z],
            _ => self.position,
        }
    }

    pub fn with_position(&self, position: [f64; 3]) -> CommandSource {
        CommandSource {
            position,
            ..self.clone()
        }
    }

    pub fn with_rotation(&self, rotation: [f32; 2]) -> CommandSource {
        CommandSource {
            rotation,
            ..self.clone()
        }
    }

    pub fn with_callback(&self, callback: Callback) -> Source {
        Rc::new(CommandSource {
            callback,
            ..self.clone()
        })
    }

    pub fn for_functions(self: &Rc<Self>) -> Source {
        let silent = self.silent || self.origin != Origin::Tracer;
        let permission = self.permission.max(FUNCTION_LEVEL);
        if silent == self.silent && permission == self.permission && self.callback.is_empty() {
            return Rc::clone(self);
        }
        Rc::new(CommandSource {
            silent,
            permission,
            callback: Callback::empty(),
            ..(**self).clone()
        })
    }

    pub fn signed_argument(&self, name: &str) -> Option<&PlayerChatMessage> {
        self.signed_arguments
            .iter()
            .find(|(argument, _)| argument == name)
            .map(|(_, message)| message)
    }
}

impl Game {
    pub(in crate::game) fn source_player(&self, source: &CommandSource) -> Option<ConnectionId> {
        source.entity.and_then(Target::player).filter(|&id| self.player(id).is_some())
    }

    pub(in crate::game) fn player_or_error(&self, source: &CommandSource) -> Result<ConnectionId, CommandError> {
        self.source_player(source)
            .ok_or_else(|| failure("permissions.requires.player", Vec::new()))
    }

    pub(in crate::game) fn entity_or_error(&self, source: &CommandSource) -> Result<Target, CommandError> {
        source
            .entity
            .filter(|&target| self.view(target).is_some())
            .ok_or_else(|| failure("permissions.requires.entity", Vec::new()))
    }

    pub(in crate::game) fn source_text_name(&self, source: &CommandSource) -> String {
        match &source.names {
            Names::Fixed(names) => names.0.clone(),
            Names::Entity => source
                .entity
                .and_then(|target| self.view(target))
                .map(View::plain_name)
                .unwrap_or_default(),
        }
    }

    pub(in crate::game) fn source_display_name(&self, source: &CommandSource) -> Tag {
        match &source.names {
            Names::Fixed(names) => names.1.clone(),
            Names::Entity => source
                .entity
                .map_or_else(|| Tag::String(String::new()), |target| self.display_name_of(target)),
        }
    }

    pub(in crate::game) fn send_tracked<T: Copy + Into<Target>>(
        &self,
        source: &CommandSource,
        targets: &[T],
        single: impl FnOnce(Tag) -> Tag,
        multiple: impl FnOnce(i32) -> Tag,
    ) -> i32 {
        let tracked: Vec<(T, i32)> = targets.iter().map(|&target| (target, 1)).collect();
        self.send_tracked_values(source, &tracked, |name, _| single(name), |count, _| multiple(count))
    }

    pub(in crate::game) fn send_tracked_values<T: Copy + Into<Target>>(
        &self,
        source: &CommandSource,
        tracked: &[(T, i32)],
        single: impl FnOnce(Tag, i32) -> Tag,
        multiple: impl FnOnce(i32, i32) -> Tag,
    ) -> i32 {
        let total = tracked.iter().fold(0_i32, |sum, (_, value)| sum.wrapping_add(*value));
        let counted: Vec<Target> = tracked.iter().filter(|(_, value)| *value != 0).map(|(target, _)| (*target).into()).collect();
        match counted.as_slice() {
            [only] => self.send_success(source, || single(self.display_name_of(*only), total), true),
            _ => self.send_success(source, || multiple(counted.len() as i32, total), true),
        }
        total
    }

    fn accepts_success(&self, origin: Origin) -> bool {
        match origin {
            Origin::Console | Origin::Tracer | Origin::Rcon => true,
            Origin::Player(_) | Origin::CommandBlock => self.shared.world.rules.boolean(SEND_COMMAND_FEEDBACK),
            Origin::Null => false,
        }
    }

    fn informs_admins(&self, origin: Origin) -> bool {
        match origin {
            Origin::Console => self.shared.properties.broadcast_console_to_ops,
            Origin::Rcon => self.shared.properties.broadcast_rcon_to_ops,
            Origin::Player(_) => true,
            Origin::CommandBlock => self.shared.world.rules.boolean(COMMAND_BLOCK_OUTPUT),
            Origin::Tracer | Origin::Null => false,
        }
    }

    pub(in crate::game) fn tell(&self, origin: Origin, message: &Tag) {
        match origin {
            Origin::Console => log::info(&format!("System chat: {}", plain_text(message))),
            Origin::Rcon => self.rcon_output.borrow_mut().push_str(&plain_text(message)),
            Origin::Player(id) => self.tell_player(id, message),
            Origin::CommandBlock => self.command_output.record(message),
            Origin::Tracer => self.trace(|tracer| tracer.on_message(&plain_text(message))),
            Origin::Null => {}
        }
    }

    pub(in crate::game) fn tell_player(&self, id: ConnectionId, message: &Tag) {
        if self.player(id).is_some_and(|player| player.accepts_system_chat()) {
            self.send_system_chat(id, &crate::game::SystemChat::new(message, false));
        }
    }

    pub(in crate::game) fn send_success_from(&self, thread: &str, source: &CommandSource, message: &Tag) {
        if !self.accepts_success(source.origin) || source.silent {
            return;
        }
        match source.origin {
            Origin::Console => log::info_from(thread, &format!("System chat: {}", plain_text(message))),
            origin => self.tell(origin, message),
        }
    }

    pub(in crate::game) fn shows_success(&self, source: &CommandSource, broadcast: bool) -> bool {
        !source.silent && (self.accepts_success(source.origin) || broadcast && self.informs_admins(source.origin))
    }

    pub(in crate::game) fn send_success(&self, source: &CommandSource, message: impl FnOnce() -> Tag, broadcast: bool) {
        let to_source = self.accepts_success(source.origin) && !source.silent;
        let to_admins = broadcast && self.informs_admins(source.origin) && !source.silent;
        if !to_source && !to_admins {
            return;
        }
        let message = message();
        if to_source {
            self.tell(source.origin, &message);
        }
        if to_admins {
            self.broadcast_to_admins(source, message);
        }
    }

    fn broadcast_to_admins(&self, source: &CommandSource, message: Tag) {
        let broadcast = Text::translatable("chat.type.admin", vec![self.source_display_name(source), message])
            .color("gray")
            .italic()
            .into_tag();
        if self.shared.world.rules.boolean(SEND_COMMAND_FEEDBACK) {
            for (id, player) in self.in_game() {
                if source.origin != Origin::Player(id) && self.shared.players.is_op(player.profile.id) {
                    self.tell_player(id, &broadcast);
                }
            }
        }
        if source.origin != Origin::Console && self.shared.world.rules.boolean(LOG_ADMIN_COMMANDS) {
            self.tell(Origin::Console, &broadcast);
        }
    }

    pub(in crate::game) fn send_source_message(&self, source: &CommandSource, message: &Tag) {
        if source.silent {
            return;
        }
        match self.source_player(source) {
            Some(id) => self.tell_player(id, message),
            None => self.tell(source.origin, message),
        }
    }

    pub(in crate::game) fn send_source_chat(
        &mut self,
        source: &CommandSource,
        message: &PlayerChatMessage,
        binding: &ChatTypeBinding,
    ) {
        if source.silent {
            return;
        }
        match self.source_player(source) {
            Some(id) => self.send_chat_message(id, message, binding, false),
            None => self.tell(source.origin, &binding.decorate(&message.decorated_content())),
        }
    }

    pub(in crate::game) fn send_failure(&self, source: &CommandSource, message: Tag) {
        if source.silent {
            return;
        }
        let message = Text::empty().append(message).color("red").into_tag();
        self.tell(source.origin, &message);
    }
}
