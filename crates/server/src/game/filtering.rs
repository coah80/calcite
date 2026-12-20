use std::collections::{HashMap, VecDeque};

use calcite_protocol::play::FilterMask;

use super::chat::{CHAT, ChatTypeBinding, PlayerChatMessage};
use super::commands::{Delivery, Source};
use super::play::{Followup, Spam};
use super::{Game, Listener, Peer, send};
use crate::messages::ConnectionId;
use crate::text_filter::{FilteredText, PlayerFilter};
use crate::world::blocks::Pos;

pub enum Awaited {
    Link(u64),
    Sign { pos: Pos, slot: i32, now: u64 },
    Book { slot: usize, titled: bool },
    Nothing,
}

pub enum Chained {
    Chat(PlayerChatMessage),
    Deliver { source: Source, message: PlayerChatMessage, delivery: Delivery },
    InitializeChat(calcite_protocol::play::ChatSession),
}

struct Link {
    id: u64,
    mask: Option<FilterMask>,
    task: Chained,
}

#[derive(Default)]
struct Chain {
    links: VecDeque<Link>,
    running: bool,
}

#[derive(Default)]
pub struct Filtering {
    next: u64,
    contexts: HashMap<ConnectionId, PlayerFilter>,
    awaited: HashMap<u64, (ConnectionId, Awaited)>,
    chains: HashMap<ConnectionId, Chain>,
}

impl Filtering {
    fn ticket(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
}

impl Game {
    pub(super) fn filter_joined(&mut self, id: ConnectionId) {
        let Some(filter) = &self.shared.text_filter else {
            return;
        };
        if let Some(player) = self.player(id) {
            let context = filter.context(player.profile.id, &player.profile.name);
            context.join();
            self.filtering.contexts.insert(id, context);
        }
    }

    pub(super) fn filter_left(&mut self, id: ConnectionId) {
        self.filtering.chains.remove(&id);
        if let Some(context) = self.filtering.contexts.remove(&id) {
            context.leave();
        }
    }

    pub(super) fn filter_texts(&mut self, id: ConnectionId, texts: Vec<String>, awaited: Awaited) {
        let ticket = self.filtering.ticket();
        let ready = match self.filtering.contexts.get(&id) {
            Some(context) => context.process(ticket, texts),
            None => Some(texts.into_iter().map(FilteredText::pass_through).collect()),
        };
        match ready {
            Some(texts) => self.finish_filter(id, awaited, texts),
            None => {
                self.filtering.awaited.insert(ticket, (id, awaited));
            }
        }
    }

    pub(super) fn text_filtered(&mut self, ticket: u64, texts: Vec<FilteredText>) {
        let Some((id, awaited)) = self.filtering.awaited.remove(&ticket) else {
            return;
        };
        if self.peers.get(&id).is_some_and(|peer| peer.closing.is_none()) {
            self.finish_filter(id, awaited, texts);
        }
    }

    fn finish_filter(&mut self, id: ConnectionId, awaited: Awaited, mut texts: Vec<FilteredText>) {
        match awaited {
            Awaited::Link(link) => {
                let mask = texts.pop().map_or(FilterMask::PassThrough, |text| text.mask);
                if let Some(link) = self.filtering.chains.get_mut(&id).and_then(|chain| chain.links.iter_mut().find(|known| known.id == link)) {
                    link.mask = Some(mask);
                }
                self.advance_chain(id);
            }
            Awaited::Sign { pos, slot, now } => {
                let Some(Peer { listener: Listener::Play(player), .. }) = self.peers.get_mut(&id) else {
                    return;
                };
                let level = player.level_index();
                let uuid=player.uuid();
                let slot=crate::world::block_entities::sign::TextSlot::from_id(slot);
                let Some(mut edited)=player.sign_edit(pos,&texts,slot,now,&self.shared) else{return;};
                let change=self.with_plugins(|plugins,game|{
                    let lines=edited.messages.iter().map(super::plugins::message).collect();
                    plugins.change_sign(game,uuid,level,pos,slot.id()==1,lines)
                });
                let world=&mut self.shared.world.levels[level];
                let Some(sign)=world.sign_mut(pos)else{return;};
                if sign.editor!=Some(uuid)||sign.waxed{return;}
                sign.editor=None;
                if !matches!(change,calcite_plugins::Change::Cancel){
                    if let calcite_plugins::Change::Replace(lines)=change{
                        for (i,line) in lines.into_iter().enumerate(){
                            if let Some(component)=line.as_ref().and_then(super::plugins::rich){
                                edited.messages[i]=component.clone();
                                edited.filtered[i]=component;
                            }
                        }
                    }
                    world.update_sign_text(pos,slot,edited);
                }
                world.send_block_updated(pos);
                self.send_level_events(level);
            }
            Awaited::Book { slot, titled } => {
                let title = titled.then(|| texts.remove(0));
                self.submit_task(id, Followup::EditBook { slot, pages: texts, title });
            }
            Awaited::Nothing => {}
        }
    }

    pub(super) fn chain_chat(&mut self, id: ConnectionId, task: Chained, text: Option<String>) {
        let link = self.filtering.ticket();
        self.filtering.chains.entry(id).or_default().links.push_back(Link { id: link, mask: None, task });
        self.filter_texts(id, text.into_iter().collect(), Awaited::Link(link));
    }

    pub(super) fn chain_task(&mut self, id: ConnectionId, task: Chained) {
        let link = self.filtering.ticket();
        self.filtering.chains.entry(id).or_default().links.push_back(Link { id: link, mask: Some(FilterMask::PassThrough), task });
        self.advance_chain(id);
    }

    fn advance_chain(&mut self, id: ConnectionId) {
        let Some(chain) = self.filtering.chains.get_mut(&id) else {
            return;
        };
        if !chain.running && chain.links.front().is_some_and(|link| link.mask.is_some()) {
            chain.running = true;
            self.submit_task(id, Followup::Chained);
        }
    }

    pub(super) fn run_chained(&mut self, id: ConnectionId) {
        if self.peers.get(&id).is_none_or(|peer| peer.closing.is_some()) {
            self.filtering.chains.remove(&id);
            return;
        }
        let Some(chain) = self.filtering.chains.get_mut(&id) else {
            return;
        };
        chain.running = false;
        let Some(Link { mask: Some(mask), task, .. }) = chain.links.pop_front() else {
            return;
        };
        match task {
            Chained::Chat(message) => {
                let display = self.plugins.as_ref().and_then(|vm| vm.chat_display_name(message.sender))
                    .map(super::plugins::component)
                    .or_else(|| self.player(id).map(|player| player.display_name(&self.scoreboard)));
                if let Some(name) = display {
                    let change = self.with_plugins(|plugins, game| plugins.chat(game, calcite_plugins::ChatInput {
                        sender: message.sender,
                        display: &name,
                        content: &message.content,
                        timestamp: message.timestamp,
                        salt: message.salt,
                        signature: message.signature.as_deref().map(|s| s.as_slice()),
                    }));
                    let binding = ChatTypeBinding::bind(CHAT, name);
                    let mut message = message.filter(mask);
                    match change {
                        calcite_plugins::Change::Keep => self.broadcast_chat_message(&message, &binding, Some(id)),
                        calcite_plugins::Change::Cancel => {}
                        calcite_plugins::Change::Replace(mut output) => {
                            if let Some(text) = output.body.take() {
                                message = message.with_unsigned_content(super::plugins::component(&text));
                            }
                            self.broadcast_custom(&message, &binding, Some(id), Some(&output));
                        }
                    }
                    self.detect_spam(id, Spam::Chat);
                }
            }
            Chained::Deliver { source, message, delivery } => self.deliver_chat(&source, &message.filter(mask), &delivery),
            Chained::InitializeChat(session) => {
                if let Some(packet) = self.player_mut(id).map(|player| player.show_chat_session(session)) {
                    for (other, _) in self.in_game() {
                        send(&self.peers[&other].commands, packet.clone());
                    }
                }
            }
        }
        self.advance_chain(id);
    }
}
