use std::time::{SystemTime, UNIX_EPOCH};

use calcite_data::{ChatParameter, chat_types};
use calcite_nbt::Tag;
use calcite_protocol::play::{BoundChatType, FilterMask};
use calcite_protocol::plain_text;

use super::play::{PlayListener, SignatureBytes};
use super::text::Text;
use super::{Game, Listener};
use crate::log;
use crate::messages::ConnectionId;

pub const CHAT: &str = "minecraft:chat";
pub const SAY_COMMAND: &str = "minecraft:say_command";
pub const EMOTE_COMMAND: &str = "minecraft:emote_command";
pub const MSG_COMMAND_INCOMING: &str = "minecraft:msg_command_incoming";
pub const MSG_COMMAND_OUTGOING: &str = "minecraft:msg_command_outgoing";
pub const TEAM_MSG_COMMAND_INCOMING: &str = "minecraft:team_msg_command_incoming";
pub const TEAM_MSG_COMMAND_OUTGOING: &str = "minecraft:team_msg_command_outgoing";
const SYSTEM_SENDER: u128 = 0;
const MESSAGE_EXPIRES_MILLIS: i64 = 5 * 60 * 1000;
const NOT_SECURE: &str = "Not Secure";
pub const CHAT_FILTERED_FULL: &str = "chat.filtered_full";

#[derive(Debug, Clone)]
pub struct PlayerChatMessage {
    pub sender: u128,
    pub index: i32,
    pub signature: Option<SignatureBytes>,
    pub content: String,
    pub timestamp: i64,
    pub salt: i64,
    pub last_seen: Vec<SignatureBytes>,
    pub unsigned_content: Option<Tag>,
    pub filter_mask: FilterMask,
}

impl PlayerChatMessage {
    pub fn unsigned(sender: u128, content: String) -> PlayerChatMessage {
        PlayerChatMessage {
            sender,
            index: 0,
            signature: None,
            content,
            timestamp: epoch_millis(),
            salt: 0,
            last_seen: Vec::new(),
            unsigned_content: None,
            filter_mask: FilterMask::PassThrough,
        }
    }

    pub fn system(content: String) -> PlayerChatMessage {
        PlayerChatMessage::unsigned(SYSTEM_SENDER, content)
    }

    pub fn with_unsigned_content(self, content: Tag) -> PlayerChatMessage {
        let unsigned_content = (content != Tag::String(self.content.clone())).then_some(content);
        PlayerChatMessage {
            unsigned_content,
            ..self
        }
    }

    pub fn filter(self, filter_mask: FilterMask) -> PlayerChatMessage {
        PlayerChatMessage { filter_mask, ..self }
    }

    pub fn has_signature_from(&self, profile: u128) -> bool {
        self.signature.is_some() && self.sender == profile
    }

    pub fn decorated_content(&self) -> Tag {
        self.unsigned_content
            .clone()
            .unwrap_or_else(|| Tag::String(self.content.clone()))
    }

    pub fn is_system(&self) -> bool {
        self.sender == SYSTEM_SENDER
    }

    pub fn expired(&self, now: i64) -> bool {
        now > self.timestamp.saturating_add(MESSAGE_EXPIRES_MILLIS)
    }

    fn trusted(&self, now: i64) -> bool {
        self.signature.is_some() && !self.expired(now)
    }
}

pub struct ChatTypeBinding {
    chat_type: Option<usize>,
    name: Tag,
    target: Option<Tag>,
}

impl ChatTypeBinding {
    pub fn bind(chat_type: &str, name: Tag) -> ChatTypeBinding {
        let index = chat_types()
            .iter()
            .position(|known| known.name == chat_type)
            .unwrap_or_else(|| panic!("the chat type registry has no {chat_type}"));
        ChatTypeBinding {
            chat_type: Some(index),
            name,
            target: None,
        }
    }

    pub fn with_target(self, target: Tag) -> ChatTypeBinding {
        ChatTypeBinding {
            target: Some(target),
            ..self
        }
    }

    pub fn decorate(&self, content: &Tag) -> Tag {
        let Some(index) = self.chat_type else { return content.clone() };
        let data = &chat_types()[index];
        let args = data
            .parameters
            .iter()
            .map(|parameter| match parameter {
                ChatParameter::Sender => self.name.clone(),
                ChatParameter::Target => self.target.clone().unwrap_or_else(|| Text::empty().into_tag()),
                ChatParameter::Content => content.clone(),
            })
            .collect();
        let mut decorated = Text::translatable(data.translation_key, args).into_tag();
        if let (Tag::Compound(fields), Tag::Compound(style)) = (&mut decorated, &data.style) {
            for (key, value) in style.iter() {
                fields.insert(key.to_owned(), value.clone());
            }
        }
        decorated
    }

    pub fn packet(&self) -> BoundChatType<'_> {
        BoundChatType {
            chat_type: self.chat_type.map(|index| index as i32),
            name: &self.name,
            target_name: self.target.as_ref(),
        }
    }
}

impl Game {
    pub(super) fn broadcast_chat_message(&mut self, message: &PlayerChatMessage, binding: &ChatTypeBinding, sender: Option<ConnectionId>) {
        self.broadcast_custom(message, binding, sender, None);
    }

    pub(super) fn broadcast_custom(&mut self, message: &PlayerChatMessage, binding: &ChatTypeBinding, sender: Option<ConnectionId>, custom: Option<&calcite_plugins::ChatOutput>) {
        use calcite_plugins::Sender;

        let visible = |viewer| custom.is_none_or(|out| out.viewers.contains(&viewer));
        let render = |viewer| custom.and_then(|out| out.rendered.get(&viewer)).map(super::plugins::component);
        if visible(Sender::Console) {
            let decorated = plain_text(&render(Sender::Console).unwrap_or_else(|| binding.decorate(&message.decorated_content())));
            if message.trusted(epoch_millis()) {
                log::info(&decorated);
            } else {
                log::info(&format!("[{NOT_SECURE}] {decorated}"));
            }
        }
        let mut fully_filtered = false;
        for id in self.joined.clone() {
            let Some(player) = self.player(id) else { continue };
            let viewer = Sender::Player(player.uuid());
            if !visible(viewer) { continue; }
            let filtered = self.should_filter_message_to(sender, id);
            if let Some(text) = render(viewer) {
                let raw = ChatTypeBinding { chat_type: None, name: binding.name.clone(), target: None };
                self.send_chat_message(id, &message.clone().with_unsigned_content(text), &raw, filtered);
            } else {
                self.send_chat_message(id, message, binding, filtered);
            }
            fully_filtered |= filtered && message.filter_mask.is_fully_filtered();
        }
        if let Some(sender) = sender.filter(|_| fully_filtered) {
            self.tell_player(sender, &Text::translatable(CHAT_FILTERED_FULL, Vec::new()).into_tag());
        }
    }

    pub(super) fn should_filter_message_to(&self, sender: Option<ConnectionId>, receiver: ConnectionId) -> bool {
        let filtering = |id: ConnectionId| self.player(id).is_some_and(PlayListener::text_filtering);
        sender != Some(receiver) && (sender.is_some_and(filtering) || filtering(receiver))
    }

    pub(super) fn send_chat_message(&mut self, id: ConnectionId, message: &PlayerChatMessage, binding: &ChatTypeBinding, filtered: bool) {
        let Some(peer) = self.peers.get_mut(&id) else {
            return;
        };
        let Listener::Play(player) = &mut peer.listener else {
            return;
        };
        if let Some(reason) = player.receive_chat(message, binding, filtered, &peer.commands) {
            self.disconnect(id, reason);
        }
    }
}

pub fn epoch_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}
