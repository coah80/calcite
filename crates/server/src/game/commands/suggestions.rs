use std::rc::Rc;

use calcite_brigadier::{Kind, NodeId, StringReader, Suggestions, SuggestionsBuilder};
use calcite_data::{COMMAND_NODES, registry};
use calcite_java::character::utf16_len;
use calcite_nbt::Tag;
use calcite_protocol::play::{self, SuggestionEntry};
use calcite_world::HeightmapKind;

use super::super::component::NAMED_COLORS;
use super::super::gametest::test_instances;
use super::super::scoreboard::{Criteria, SLOT_COUNT, slot_name};
use super::super::text::Text;
use super::super::{Game, send};
use super::arguments::{
    ANCHORS, GAME_MODES, HEX_COLOR_EXAMPLES, OPERATIONS, PARTICLE_TYPES, Parser, SWING_ANIMATIONS, TIME_UNITS, heightmap_name,
    suggest_item, suggest_item_predicate, suggest_item_slot, suggest_resource_or_tag, suggest_slot_source,
};
use super::blocks::suggest_block;
use super::coordinates;
use super::message::Message;
use super::selector::SelectorParser;
use super::source::{CommandSource, SELECTOR_LEVEL, Source, Validation};
use super::{COMMANDS, Ctx, Vanilla, escaped};
use crate::gui::Completion;
use crate::log;
use crate::messages::ConnectionId;

const MAX_SUGGESTIONS: usize = 1000;
const MATCH_SPLITTERS: [char; 3] = ['.', '_', '/'];
const NAMESPACE_SEPARATOR: char = ':';

pub type Builder<'a> = SuggestionsBuilder<'a, Message>;
pub type Suggester = fn(&Game, &Ctx, Builder) -> Suggestions<Message>;

pub fn entity_suggestions(game: &Game, source: &Source, builder: Builder) -> Suggestions<Message> {
    let names: Vec<&str> = game.visible_players(source).map(|player| player.profile.name.as_str()).collect();
    let mut reader = StringReader::new(builder.input());
    reader.set_cursor(builder.start());
    SelectorParser::new(&mut reader, source.permission >= SELECTOR_LEVEL)
        .suggestions(&builder, |names_builder| suggest_matching(names.iter().copied(), names_builder))
}

pub fn tooltip(key: &str) -> Message {
    Message::plain(Text::translatable(key, Vec::new()).into_tag())
}

pub fn matching<'s>(values: impl IntoIterator<Item = &'s str>, mut builder: Builder) -> Suggestions<Message> {
    suggest_matching(values, &mut builder);
    builder.build()
}

pub fn suggest_matching<'s>(values: impl IntoIterator<Item = &'s str>, builder: &mut Builder) {
    let prefix = builder.remaining_lower().to_owned();
    for value in values {
        if matches_sub_str(&prefix, &value.to_lowercase()) {
            builder.suggest(value);
        }
    }
}

pub fn suggest_resources<'s>(ids: impl Iterator<Item = &'s str>, builder: &mut Builder, prefix: &str) {
    let contents = builder.remaining_lower().to_owned();
    let mut accept = |id: &str| builder.suggest(&format!("{prefix}{id}"));
    if prefix.is_empty() || contents.is_empty() {
        filter_resources(ids, &contents, &mut accept);
        return;
    }
    let common: usize = contents
        .chars()
        .zip(prefix.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum();
    if common > 0 {
        filter_resources(ids, &contents[common..], &mut accept);
    }
}

pub fn filter_resources<'s>(ids: impl Iterator<Item = &'s str>, contents: &str, accept: &mut impl FnMut(&str)) {
    let has_namespace = contents.contains(NAMESPACE_SEPARATOR);
    for id in ids {
        let matched = if has_namespace {
            matches_sub_str(contents, id)
        } else {
            let (namespace, path) = id.split_once(NAMESPACE_SEPARATOR).unwrap_or(("", id));
            matches_sub_str(contents, namespace) || matches_sub_str(contents, path)
        };
        if matched {
            accept(id);
        }
    }
}

fn matches_sub_str(pattern: &str, input: &str) -> bool {
    let mut index = 0;
    loop {
        if input[index..].starts_with(pattern) {
            return true;
        }
        match input[index..].find(MATCH_SPLITTERS) {
            Some(offset) => index += offset + 1,
            None => return false,
        }
    }
}

fn plugin_suggestions(items:Suggestions<calcite_plugins::Message>,offset:usize)->Suggestions<Message>{
    let shift=|range:calcite_brigadier::StringRange|calcite_brigadier::StringRange::between(range.start+offset,range.end+offset);
    let list=items.list.into_iter().map(|item|calcite_brigadier::Suggestion{
        range:shift(item.range),
        text:item.text,
        tooltip:item.tooltip.as_ref().map(|tooltip| Message::plain(super::super::plugins::component(tooltip))),
        integer:item.integer,
    }).collect();
    Suggestions{range:shift(items.range),list}
}

impl Game {
    pub(in crate::game) fn answer_suggestions(&mut self, id: ConnectionId, request: i32, command: &str, source: Source) {
        let suggestions = self.command_suggestions(source, command);
        if let Some(thrown) = escaped::take() {
            if let Some(player) = self.player(id) {
                log::error(&format!("Failed to resolve command suggestions for {}
{}", player.profile.name, thrown.line()));
            }
            return;
        }
        let range = suggestions.range;
        let tooltips: Vec<Option<Tag>> = suggestions.list.iter().map(|suggestion| suggestion.tooltip.as_ref().map(Message::text)).collect();
        let entries: Vec<SuggestionEntry> = suggestions
            .list
            .iter()
            .zip(&tooltips)
            .map(|(suggestion, tooltip)| SuggestionEntry {
                text: &suggestion.text,
                tooltip: tooltip.as_ref(),
            })
            .collect();
        let start = utf16_len(&command[..range.start]);
        let length = utf16_len(range.get(command));
        if let Some(peer) = self.peers.get(&id) {
            let packet = play::command_suggestions(request, start as i32, length as i32, &entries);
            send(&peer.commands, packet);
        }
    }

    pub(in crate::game) fn suggest_for_console(&mut self, command: &str) {
        if self.shared.gui.is_none() { return; }
        let suggestions = self.command_suggestions(Rc::new(CommandSource::console(&self.shared.world)), command);
        let Some(link) = &self.shared.gui else { return };
        if let Some(thrown) = escaped::take() {
            log::error(&format!("Failed to resolve command suggestions for the console
{}", thrown.line()));
            return;
        }
        let options = suggestions.list.iter().map(|suggestion| suggestion.text.clone()).collect();
        link.set_completion(Completion { command: command.to_owned(), start: suggestions.range.start, options });
    }

    fn command_suggestions(&mut self, source: Source, command: &str) -> Suggestions<Message> {
        escaped::clear();
        let Some(sender)=self.plugin_sender(source.origin).filter(|_|self.plugins.is_some())else{
            return self.standard_suggestions(source,command);
        };
        let line=command.strip_prefix('/').unwrap_or(command);
        let hidden=|game:&Self,name:&str|game.plugins.as_ref().is_some_and(|vm|vm.hidden_command(sender,name));
        if let Some((label,_))=line.split_once(' ') && hidden(self,label){return Suggestions::empty();}
        let first=self.with_plugins(|vm,game|vm.tab_event(game,sender,command,None));
        let mut result=if let Some(output)=first{plugin_suggestions(output,0)}else{self.standard_suggestions(source,command)};
        let names=result.list.iter().map(|entry|entry.text.as_str()).collect::<Vec<_>>();
        let updated=self.with_plugins(|vm,game|vm.tab_event(game,sender,command,Some((&names,result.range))));
        if let Some(output)=updated{result=plugin_suggestions(output,0);}
        if !line.contains(' '){result.list.retain(|item|!hidden(self,&item.text));}
        result.truncate(MAX_SUGGESTIONS);
        result
    }

    fn standard_suggestions(&mut self, source:Source, command:&str)->Suggestions<Message>{
        let offset = usize::from(command.starts_with('/'));
        let namespaced = self.plugins.is_some();
        let reader = super::command_reader(command, offset, namespaced);
        let line = &command[offset..];
        let plugin = self.with_plugins(|plugins,game|{
            let from = game.plugin_sender(source.origin)?;
            plugins.suggestions(game,from,line)
        })
            .map(|items|plugin_suggestions(items,offset));
        if line.contains(' ') && let Some(mut suggestions)=plugin {
            suggestions.truncate(MAX_SUGGESTIONS);
            return suggestions;
        }
        let source = Rc::new(CommandSource { validation: Validation::Deferred { namespaced }, ..(*source).clone() });
        let parse = calcite_brigadier::parse::<Vanilla>(&COMMANDS.tree, reader, source);
        let cursor = command.len();
        let found = parse.context.find_suggestion_context(cursor);
        let start = found.start.min(cursor);
        let context = found.context.build(&Rc::from(command));
        let mut lists:Vec<_> = COMMANDS
            .tree
            .node(found.parent)
            .children()
            .iter()
            .filter(|&&id| context.source.command_access.as_deref().and_then(|access| access.get(id)).copied().flatten().unwrap_or(true))
            .map(|&child| self.list_suggestions(child, &context, SuggestionsBuilder::new(command, start)))
            .collect();
        if let Some(plugin)=plugin { lists.push(plugin); }
        let mut suggestions = Suggestions::merge(command, lists);
        suggestions.truncate(MAX_SUGGESTIONS);
        suggestions
    }

    fn list_suggestions(&self, node: NodeId, context: &Ctx, mut builder: Builder) -> Suggestions<Message> {
        match &COMMANDS.tree.node(node).kind {
            Kind::Root => Suggestions::empty(),
            Kind::Literal(literal) => {
                if !literal.to_lowercase().starts_with(builder.remaining_lower()) {
                    return Suggestions::empty();
                }
                builder.suggest(literal);
                builder.build()
            }
            Kind::Argument { parser, .. } => match COMMANDS.suggester(node) {
                Some(suggester) => suggester(self, context, builder),
                None if COMMAND_NODES.get(node).is_some_and(|node| node.suggests) => Suggestions::empty(),
                None => self.list_parser_suggestions(parser, &context.source, builder),
            },
        }
    }

    fn list_parser_suggestions(&self, parser: &Parser, source: &Source, mut builder: Builder) -> Suggestions<Message> {
        match parser {
            Parser::Bool => {
                for value in ["true", "false"] {
                    if value.starts_with(builder.remaining_lower()) {
                        builder.suggest(value);
                    }
                }
                builder.build()
            }
            Parser::Entity { .. } | Parser::GameProfile => entity_suggestions(self, source, builder),
            Parser::Objective => {
                suggest_matching(self.scoreboard.objectives().map(|objective| objective.name.as_str()), &mut builder);
                builder.build()
            }
            Parser::Criteria => {
                let names = Criteria::suggestions();
                matching(names.iter().map(String::as_str), builder)
            }
            Parser::ScoreboardSlot => {
                let names: Vec<String> = (0..SLOT_COUNT).map(slot_name).collect();
                matching(names.iter().map(String::as_str), builder)
            }
            Parser::Operation => matching(OPERATIONS.iter().map(|(name, _)| *name), builder),
            Parser::Team => {
                suggest_matching(self.scoreboard.teams().map(|team| team.name.as_str()), &mut builder);
                builder.build()
            }
            Parser::TeamColor => matching(NAMED_COLORS, builder),
            Parser::HexColor => matching(HEX_COLOR_EXAMPLES, builder),
            Parser::ResourceSelector { .. } => {
                let tests = test_instances();
                suggest_resources(tests.iter().map(|test| test.id.as_str()), &mut builder, "");
                builder.build()
            }
            Parser::GameMode => matching(GAME_MODES, builder),
            Parser::Anchor => matching(ANCHORS.iter().map(|(name, _)| *name), builder),
            Parser::SwingAnimation => matching(SWING_ANIMATIONS, builder),
            Parser::Named(names) => matching(names.iter().copied(), builder),
            Parser::BlockState => suggest_block(builder, false),
            Parser::BlockPredicate => suggest_block(builder, true),
            Parser::Heightmap => {
                let names: Vec<String> = HeightmapKind::ALL.into_iter().map(heightmap_name).collect();
                matching(names.iter().map(String::as_str), builder)
            }
            Parser::Dimension => {
                let levels = self.shared.world.levels.iter().map(|level| level.name.as_str());
                suggest_resources(levels, &mut builder, "");
                builder.build()
            }
            Parser::Time { .. } => {
                let mut reader = StringReader::new(builder.remaining());
                if reader.read_float::<Message>().is_err() {
                    return builder.build();
                }
                let units = builder.create_offset(builder.start() + reader.cursor());
                matching(TIME_UNITS.iter().map(|(unit, _)| *unit), units)
            }
            Parser::Resource { entries, .. } => {
                suggest_resources(entries.iter().copied(), &mut builder, "");
                builder.build()
            }
            Parser::ResourceOrId { entries, .. } => {
                suggest_resources(entries.iter().copied(), &mut builder, "");
                builder.build()
            }
            Parser::Feature => {
                suggest_resources(calcite_worldgen::feature::defs::feature_names().iter().copied(), &mut builder, "");
                builder.build()
            }
            Parser::LootTable(_) => {
                let tables = calcite_loot::loot_tables();
                suggest_resources(tables.iter().map(|table| &*table.name), &mut builder, "");
                builder.build()
            }
            Parser::IntProvider(_) | Parser::FloatProvider(_) => {
                let names = calcite_loot::context_provider_names(matches!(parser, Parser::FloatProvider(_)));
                suggest_resources(names.iter().map(|name| &**name), &mut builder, "");
                builder.build()
            }
            Parser::LootPredicate(_) => {
                let predicates = calcite_loot::loot_predicates();
                suggest_resources(predicates.iter().map(|(name, _)| &**name), &mut builder, "");
                builder.build()
            }
            Parser::LootModifier(_) => {
                let modifiers = calcite_loot::item_modifiers();
                suggest_resources(modifiers.iter().map(|(name, _)| &**name), &mut builder, "");
                builder.build()
            }
            Parser::ResourceOrTag { registry, entries } => {
                suggest_resource_or_tag(registry, entries.iter().copied(), &mut builder);
                builder.build()
            }
            Parser::Loaded(loaded) => {
                loaded.suggest(&mut builder);
                builder.build()
            }
            Parser::LoadedOrTag(loaded) => {
                suggest_resource_or_tag(loaded.name(), std::iter::empty(), &mut builder);
                loaded.suggest(&mut builder);
                builder.build()
            }
            Parser::Particle => {
                let types = registry(PARTICLE_TYPES).map_or(&[][..], |types| types.entries);
                suggest_resources(types.iter().copied(), &mut builder, "");
                builder.build()
            }
            Parser::Coordinates(kind) => coordinates::suggest(*kind, builder),
            Parser::ItemStack => suggest_item(builder),
            Parser::ItemPredicate => suggest_item_predicate(builder),
            Parser::SlotSource => suggest_slot_source(builder),
            Parser::ItemSlot => suggest_item_slot(builder),
            Parser::NbtTag | Parser::Component | Parser::Style => {
                let Some((cursor, values)) = calcite_snbt::suggestions(builder.input(), builder.start()) else {
                    return builder.build();
                };
                matching(values.iter().map(String::as_str), builder.create_offset(cursor))
            }
            Parser::Integer { .. }
            | Parser::Long { .. }
            | Parser::Float { .. }
            | Parser::Double { .. }
            | Parser::String(_)
            | Parser::Message
            | Parser::Identifier
            | Parser::IntRange
            | Parser::Uuid
            | Parser::FloatRange
            | Parser::Swizzle
            | Parser::NbtCompound
            | Parser::NbtPath
            | Parser::ScoreHolder { .. }
            | Parser::Function => Suggestions::empty(),
        }
    }
}
