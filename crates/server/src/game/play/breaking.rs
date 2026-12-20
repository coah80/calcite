use crate::outbox::Outbox;
use crate::world::block_entities::ReleaseStatus;
use calcite_data::game_rule_ids::BLOCK_DROPS;
use calcite_data::{BlockState, DestroyRule, PlayerDestroyRule, WillDestroyRule, registry, tagged};
use calcite_items::{EquipmentSlot, ItemStack, Patch, Value, item_tag};


use super::PlayListener;
use super::mining::Tool;
use super::scores::Scores;
use super::sight::Signal;
use super::wear::Wear;
use crate::game::Shared;
use crate::world::block_entities::{BlockEntity, EntityLoot};
use crate::world::blocks::{Pos, UPDATE_ALL};
use crate::world::drops::LootBreaker;
use crate::world::interaction::{Breaker, has_tag, will_destroy};

const ITEMS: &str = "minecraft:item";
const MINED: &str = "minecraft:mined";
const SHEARS: &str = "minecraft:shears";
const DEBUG_STICK: &str = "minecraft:debug_stick";
const FIRE: &str = "minecraft:fire";
const GUARDED_BY_PIGLINS: &str = "minecraft:guarded_by_piglins";
const MINING_EXHAUSTION: f32 = 0.005;
const ENCHANTMENTS: &str = "minecraft:enchantments";
const ENCHANTMENT_REGISTRY: &str = "minecraft:enchantment";
const BREAKS_DECORATED_POTS: &str = "minecraft:breaks_decorated_pots";
const PREVENTS_SHATTERING: &str = "minecraft:prevents_decorated_pot_shattering";
const PREVENTS_BEE_SPAWNS: &str = "minecraft:prevents_bee_spawns_when_mining";
const PREVENTS_ICE_MELTING: &str = "minecraft:prevents_ice_melting";

pub fn item_name(item: u32) -> &'static str {
    registry(ITEMS)
        .and_then(|items| items.name_of(item as usize))
        .unwrap_or_else(|| panic!("item {item} is registered"))
}

pub struct BlockDrop {
    pub drops: Option<calcite_plugins::BlockDrops>,
    pub state: BlockState,
    pub pos: Pos,
    pub tool: Option<ItemStack>,
    pub block_entity: Option<EntityLoot>,
    pub breaker: calcite_loot::EntityParams,
}

fn shatters_pots(tool: &ItemStack) -> bool {
    let breaks = item_tag(BREAKS_DECORATED_POTS).is_some_and(|items| items.contains(&tool.item));
    breaks && !has_enchantment_tagged(tool, PREVENTS_SHATTERING)
}

pub(in crate::game) fn has_enchantment_tagged(tool: &ItemStack, tag: &str) -> bool {
    let Some(Value::Map(enchantments)) = tool.component(ENCHANTMENTS) else {
        return false;
    };
    enchantments
        .iter()
        .any(|(enchantment, _)| matches!(enchantment, Value::Reference(id) if tagged(ENCHANTMENT_REGISTRY, tag, *id)))
}

impl PlayListener {
    pub(in crate::game) fn instant_damage(&mut self, state: BlockState) -> bool {
        self.abilities.instabuild() || self.destroy_progress(state) >= 1.0
    }

    pub(in crate::game) fn finish_break(
        &mut self,
        pos:Pos,
        state:BlockState,
        result:calcite_plugins::Change<calcite_plugins::BlockDrops>,
        commands:&Outbox,
        shared:&mut Shared,
        scores:&mut Scores,
    ){
        let drops=match result{
            calcite_plugins::Change::Cancel=>None,
            calcite_plugins::Change::Replace(drops)=>Some(drops),
            calcite_plugins::Change::Keep=>Some(calcite_plugins::BlockDrops{items:true,experience:0}),
        };
        if drops.is_none()||shared.world.levels[self.level].block(pos)!=state||
            !self.destroy_block(pos,commands,shared,scores,drops){
            self.resend_block(commands,&shared.world.levels[self.level],pos);
        }
    }

    pub(super) fn destroy_block(
        &mut self,
        pos: Pos,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
        drops:Option<calcite_plugins::BlockDrops>,
    ) -> bool {
        let instabuild = self.abilities.instabuild();
        let state = shared.world.levels[self.level].block(pos);
        if let Some(stack) = self.main_hand().cloned() {
            if item_name(stack.item) == DEBUG_STICK {
                let mut stick = stack;
                self.debug_stick(&mut stick, pos, false, commands, shared);
                self.inventory.set_item_by_slot(EquipmentSlot::MainHand, Some(stick));
                return false;
            }
            if Tool::of(&stack).is_some_and(|tool| !tool.breaks_in_creative) && instabuild {
                return false;
            }
        }
        if state.block().is_game_master() && !self.can_use_game_master_blocks(shared) {
            shared.world.levels[self.level].block_updated(pos);
            return false;
        }
        if self.block_action_restricted(&shared.world.levels[self.level], pos) {
            return false;
        }
        if drops.is_none()&&shared.block_hooks.breaking&&!state.is_air(){
            let xp=if !instabuild&&self.has_correct_tool_for_drops(state){
                let empty=ItemStack::new(0,0,Patch::default());
                crate::game::block_drops::mining_experience(&mut shared.world.levels[self.level],state.block().after_break_rule(),self.main_hand().unwrap_or(&empty))
            }else{0};
            self.signal(Signal::BreakBlock(pos,state,xp));
            return true;
        }
        let drop_items=drops.is_none_or(|d|d.items);
        if !instabuild && drop_items && state.block().will_destroy_rule() == WillDestroyRule::ShulkerBox {
            let mut announcements = Vec::new();
            self.unpack_with_trigger(pos, commands, shared, &*scores.board, &mut announcements);
            for broadcast in announcements {
                self.signal(Signal::Announce(broadcast));
            }
        }
        let breaker = Breaker {
            source: Some(self.vibration_source()),
            prevents_drops: instabuild,
            correct_tool: self.has_correct_tool_for_drops(state),
            shatters_pots: self.main_hand().is_some_and(shatters_pots),
            keeps_bees: self.main_hand().is_some_and(|tool| has_enchantment_tagged(tool, PREVENTS_BEE_SPAWNS)),
            block_drops: drop_items&&shared.world.rules.boolean(BLOCK_DROPS),
            shears: self.main_hand().is_some_and(|tool| item_name(tool.item) == SHEARS),
        };
        if !instabuild && drop_items && state.block().will_destroy_rule() == WillDestroyRule::DoublePlant {
            self.drop_before_removal(state, pos, shared);
        }
        let level = &mut shared.world.levels[self.level];
        let mut effects = Vec::new();
        let Ok(adjusted) = will_destroy(level, pos, state, &breaker, &mut effects) else {
            return false;
        };
        if has_tag(state, GUARDED_BY_PIGLINS) {
            self.signal(Signal::AngerPiglins(false));
        }
        let bees = level.beehive_bees(pos);
        let released = (!instabuild && !breaker.keeps_bees).then(|| level.hive_release(pos, state, ReleaseStatus::Emergency, Some(self.uuid()))).flatten();
        let block_entity = level.block_entity(pos).map(BlockEntity::loot);
        let replacement = level.block(pos).fluid_block();
        let changed = level.set_block(pos, replacement, UPDATE_ALL);
        if changed && state.block().destroy_rule() == DestroyRule::MovingPiston {
            level.remove_extended_base(adjusted, pos);
        }
        level.drain_events(&mut effects);
        self.apply_effects(commands, effects);
        if instabuild {
            return true;
        }
        let correct_tool = self.has_correct_tool_for_drops(adjusted);
        let tool = self.main_hand().cloned();
        let tool_before = tool.clone();
        self.mine_block(adjusted, &mut Wear { shared, commands, scores });
        if changed && correct_tool {
            self.award_named_stat(MINED, state.block().name(), 1, commands, scores);
            self.food.cause_exhaustion(MINING_EXHAUSTION, self.abilities.invulnerable());
            let rule = state.block().player_destroy_rule();
            let hive = block_entity.is_some() && rule == PlayerDestroyRule::Beehive;
            let melts = tool.as_ref().is_none_or(|tool| !has_enchantment_tagged(tool, PREVENTS_ICE_MELTING));
            if rule != PlayerDestroyRule::DoublePlant {
                let miner = calcite_loot::EntityParams { this: self.loot_facts(shared), ..calcite_loot::EntityParams::default() };
                self.signal(Signal::DropResources(Box::new(BlockDrop { state: adjusted, pos, tool, block_entity, breaker: miner, drops })));
            }
            match rule {
                PlayerDestroyRule::Ice if melts => {
                    let melted = state.block().melts_into().expect("an ice block melts into a state");
                    self.signal(Signal::MeltBrokenIce(pos, melted));
                }
                PlayerDestroyRule::TurtleEgg => self.signal(Signal::CrackEgg(pos, Some(adjusted))),
                _ => {}
            }
            let bees = bees.map(|bees| bees - released.as_ref().map_or(0, |release| release.releases.len()));
            let releasing = hive && !breaker.keeps_bees && released.is_some();
            if hive && !breaker.keeps_bees {
                if let Some(release) = released {
                    self.signal(Signal::ReleaseHive(Box::new(release)));
                }
                shared.world.levels[self.level].beehive_destroyed(pos, state);
                self.signal(Signal::AngerBees(pos));
            }
            if let Some(bees) = bees {
                let with = tool_before.unwrap_or_else(|| ItemStack::new(0, 0, calcite_items::Patch::default()));
                self.signal(Signal::NestDestroyed(Box::new((state, with, bees as i32, releasing))));
            }
        }
        true
    }

    fn drop_before_removal(&self, state: BlockState, pos: Pos, shared: &mut Shared) {
        let tool = self.main_hand().cloned().unwrap_or_else(|| ItemStack::new(0, 0, Patch::default()));
        let miner = calcite_loot::EntityParams { this: self.loot_facts(shared), ..calcite_loot::EntityParams::default() };
        shared.world.levels[self.level].drop_block_loot(state, pos, &tool, LootBreaker::Known(&miner), None);
    }

    fn mine_block(&mut self, state: BlockState, wear: &mut Wear) {
        let Some(stack) = self.main_hand() else {
            return;
        };
        let Some(tool) = Tool::of(stack) else {
            return;
        };
        let item = stack.item;
        let shears = item_name(item) == SHEARS;
        let wears = if shears { !has_tag(state, FIRE) } else { state.block().destroy_time() != 0.0 };
        if wears && tool.damage_per_block > 0 {
            self.hurt_equipped(EquipmentSlot::MainHand, tool.damage_per_block, wear);
        }
        self.award_item_used(item, wear.commands, wear.scores);
    }
}
