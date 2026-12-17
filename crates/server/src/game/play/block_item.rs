use crate::outbox::Outbox;
use std::sync::LazyLock;

use calcite_data::game_rule_ids::SEND_COMMAND_FEEDBACK;
use calcite_data::{Block, BlockState, Direction, ItemPlaceRule, PlaceRule, PlacedByRule, item_interaction};
use calcite_items::ItemStack;
use calcite_physics::CollisionContext;
use calcite_protocol::play::BlockHit;


use super::PlayListener;
use super::signs::can_hang_sign;
use crate::game::Shared;
use crate::game::push_up::lift_height;
use crate::game::scoreboard::Scoreboard;
use crate::physics::Aabb;
use crate::world::game_events::{BLOCK_PLACE, Context};
use crate::world::Level;
use crate::world::blocks::{UPDATE_ALL, UPDATE_KNOWN_SHAPE};
use crate::world::interaction::{
    Extended, Looking, NotPorted, PlaceContext, Placer, can_survive, extend_scaffolding, roll_for_placement, set_placed_by, state_for_placement, unobstructed,
    update_block_state_from_item,
};

const UPDATE_IMMEDIATE: u32 = 8;
const PEACEFUL: u8 = 0;
const PLACE_PITCH: f32 = 0.8;
const WATER_NAME: &str = "minecraft:water";

static WATER: LazyLock<BlockState> = LazyLock::new(|| {
    Block::from_name(WATER_NAME)
        .unwrap_or_else(|| panic!("{WATER_NAME} is a vanilla block"))
        .default_state()
});

#[derive(Clone, Copy)]
pub enum Used {
    Success { to_self: bool },
    Consume,
    Fail,
    Pass,
}

impl Used {
    pub fn consumes(self) -> bool {
        matches!(self, Used::Success { .. } | Used::Consume)
    }
}

#[derive(Clone,Copy)]
pub struct Placement{
    pub pos:[i32;3],
    pub state:BlockState,
    previous:BlockState,
    item:u32,
    raise:Option<(BlockState,BlockState)>,
}

pub enum PlacementStage{
    Direct,
    Check,
    Prepared(Placement),
    Approved(Placement),
}

impl PlacementStage{
    pub fn pending(&self)->bool{
        matches!(self,Self::Prepared(_))
    }
}

pub enum Placed {
    Deferred,
    Done,
    Failed,
    Unported,
}

impl PlayListener {
    pub(in crate::game) fn looking(&self) -> Looking {
        let body = &self.movement.body;
        Looking {
            yaw: body.rotation[0],
            head_yaw: body.head,
            pitch: body.rotation[1],
        }
    }

    pub(super) fn place_block_item(
        &mut self,
        stack: &mut ItemStack,
        (hit,stage): (BlockHit,&mut PlacementStage),
        obstacles: &[Aabb],
        commands: &Outbox,
        shared: &mut Shared,
        board: &Scoreboard,
    ) -> Placed {
        let plan=if let PlacementStage::Approved(plan)=stage{
            if plan.item!=stack.item || shared.world.levels[self.level].block(plan.pos)!=plan.previous{
                return Placed::Deferred;
            }
            *plan
        }else{
            match self.prepare_placement(stack,hit,obstacles,commands,shared){
                Ok(Some(plan))=>plan,
                Ok(None)=>return Placed::Failed,
                Err(NotPorted)=>return Placed::Unported,
            }
        };
        if matches!(stage,PlacementStage::Check){
            *stage=PlacementStage::Prepared(plan);
            return Placed::Deferred;
        }
        match self.commit_placement(stack,plan,commands,shared,board){
            Ok(true)=>Placed::Done,
            Ok(false)=>Placed::Failed,
            Err(NotPorted)=>Placed::Unported,
        }
    }

    fn prepare_placement(
        &mut self,
        stack: &mut ItemStack,
        hit: BlockHit,
        obstacles: &[Aabb],
        commands: &Outbox,
        shared: &mut Shared,
    ) -> Result<Option<Placement>, NotPorted> {
        let interaction = item_interaction(stack.item);
        let block = u16::try_from(interaction.block).ok().and_then(Block::from_id).ok_or(NotPorted)?;
        if !block.is_enabled() {
            return Ok(None);
        }
        let level = &shared.world.levels[self.level];
        let mut context = PlaceContext::new(level, hit, stack, self.looking(), self.entity_data.shift_key_down())?;
        context.game_master = self.can_use_game_master_blocks(shared);
        if !context.can_place(level)? {
            return Ok(None);
        }
        if interaction.place == ItemPlaceRule::Scaffolding {
            context = match extend_scaffolding(level, context)? {
                Extended::At(extended) => extended,
                Extended::AboveLimit => {
                    self.send_build_limit(commands, true, level.max_y());
                    return Ok(None);
                }
                Extended::Refused => return Ok(None),
            };
        }
        let mut raise=None;
        if interaction.place == ItemPlaceRule::Block {
            roll_for_placement(&mut shared.world.levels[self.level], block, &mut context);
            if block.place_rule() == PlaceRule::DirtPath
                && let Some(dirt) = state_for_placement(&shared.world.levels[self.level], block, &context)?.filter(|state| pushes_up(block, *state))
            {
                raise=Some((block.default_state(),dirt));
            }
        }
        let Some(state) = self.placement_state(stack.item, block, &context, obstacles, shared)? else {
            return Ok(None);
        };
        let pos = context.pos();
        Ok(Some(Placement{pos,state,previous:shared.world.levels[self.level].block(pos),item:stack.item,raise}))
    }

    fn commit_placement(
        &mut self,stack:&mut ItemStack,plan:Placement,commands:&Outbox,shared:&mut Shared,board:&Scoreboard
    )->Result<bool,NotPorted>{
        let Placement{pos,state,raise,..}=plan;
        let interaction=item_interaction(stack.item);
        if let Some((from,to))=raise{
            let level=&mut shared.world.levels[self.level];
            level.push_entities_up(from,to,pos);
            let mut pushed=Vec::new();
            level.drain_events(&mut pushed);
            self.apply_effects(commands,pushed);
        }
        let game_master = self.can_use_game_master_blocks(shared);
        let peaceful = shared.world.difficulty == PEACEFUL;
        let command_feedback = shared.world.rules.boolean(SEND_COMMAND_FEEDBACK);
        let level = &mut shared.world.levels[self.level];
        let mut effects = Vec::new();
        if interaction.place == ItemPlaceRule::DoubleHigh {
            let above = Direction::Up.relative(pos);
            let fill = if level.block(above).fluid().is_water() { *WATER } else { BlockState::AIR };
            level.set_block(above, fill, UPDATE_ALL | UPDATE_IMMEDIATE | UPDATE_KNOWN_SHAPE);
            level.drain_events(&mut effects);
        }
        let placed = level.set_block(pos, state, UPDATE_ALL | UPDATE_IMMEDIATE);
        level.drain_events(&mut effects);
        if !placed {
            self.apply_effects(commands, effects);
            return Ok(false);
        }
        let mut placed_state = level.block(pos);
        if placed_state.block() == state.block() {
            placed_state = update_block_state_from_item(level, pos, placed_state, stack);
            level.drain_events(&mut effects);
            level.load_item_data(pos, stack, game_master);
            level.apply_item_components(pos, stack);
            set_placed_by(level, pos, placed_state, &Placer { stack, peaceful, command_feedback, name: &self.profile.name }, &mut effects)?;
            self.apply_effects(commands, std::mem::take(&mut effects));
            if placed_state.block().placed_by_rule() == PlacedByRule::Sign {
                self.sign_placed(pos, commands, shared);
            }
            self.placed_block(pos, stack, commands, shared, board);
        }
        let level = &mut shared.world.levels[self.level];
        let sounds = placed_state.sounds();
        if let Some(event) = interaction.place_sound.map(calcite_data::SoundEvent::Registered).or(sounds.place_sound) {
            effects.push(level.sound_effect(event, pos, (sounds.volume + 1.0) / 2.0, sounds.pitch * PLACE_PITCH));
        }
        level.block_game_event(BLOCK_PLACE, pos, Context::of(Some(self.vibration_source()), Some(placed_state)));
        level.drain_events(&mut effects);
        self.apply_effects(commands, effects);
        if !self.has_infinite_materials() {
            stack.count -= 1;
        }
        Ok(true)
    }

    fn placement_context(&self) -> CollisionContext {
        self.collision_context().for_placement()
    }

    fn placement_state(
        &self,
        item: u32,
        block: Block,
        context: &PlaceContext,
        obstacles: &[Aabb],
        shared: &Shared,
    ) -> Result<Option<BlockState>, NotPorted> {
        let level = &shared.world.levels[self.level];
        let pos = context.pos();
        let interaction = item_interaction(item);
        match interaction.place {
            ItemPlaceRule::Block | ItemPlaceRule::DoubleHigh | ItemPlaceRule::Scaffolding => {}
            ItemPlaceRule::GameMaster if self.can_use_game_master_blocks(shared) => {}
            ItemPlaceRule::GameMaster => return Ok(None),
            ItemPlaceRule::StandingAndWall => return standing_or_wall(level, item, block, context, obstacles, &self.placement_context(), false),
            ItemPlaceRule::HangingSign => return standing_or_wall(level, item, block, context, obstacles, &self.placement_context(), true),
            ItemPlaceRule::None => return Err(NotPorted),
        }
        let Some(state) = state_for_placement(level, block, context)? else {
            return Ok(None);
        };
        let grown = pushes_up(block, state).then(|| level.grown_shape(block.default_state(), state, pos)).flatten();
        let lifted: Vec<Aabb>;
        let obstacles = match &grown {
            Some(grown) => {
                let bounds = grown.bounds();
                lifted = obstacles
                    .iter()
                    .map(|entity| if entity.intersects(&bounds) { entity.moved([0.0, lift_height(entity, grown), 0.0]) } else { *entity })
                    .collect();
                &lifted[..]
            }
            None => obstacles,
        };
        let must_survive = interaction.place != ItemPlaceRule::Scaffolding;
        let fits = (!must_survive || can_survive(level, state, pos)?) && unobstructed(level, state, pos, obstacles, &self.placement_context());
        Ok(fits.then_some(state))
    }
}

fn pushes_up(block: Block, state: BlockState) -> bool {
    block.place_rule() == PlaceRule::DirtPath && state.block() != block
}

fn standing_or_wall(
    level: &Level,
    item: u32,
    block: Block,
    context: &PlaceContext,
    obstacles: &[Aabb],
    collision: &CollisionContext,
    hanging: bool,
) -> Result<Option<BlockState>, NotPorted> {
    let interaction = item_interaction(item);
    let wall = u16::try_from(interaction.wall).ok().and_then(Block::from_id).ok_or(NotPorted)?;
    let attachment = usize::try_from(interaction.attachment)
        .ok()
        .and_then(|index| Direction::ALL.get(index).copied())
        .ok_or(NotPorted)?;
    let pos = context.pos();
    let wall_state = state_for_placement(level, wall, context)?;
    let mut chosen = None;
    for direction in context.nearest_looking_directions() {
        if direction == attachment.opposite() {
            continue;
        }
        let possible = if direction == attachment { state_for_placement(level, block, context)? } else { wall_state };
        if let Some(possible) = possible
            && (!hanging || can_hang_sign(level, possible, pos))
            && can_survive(level, possible, pos)?
        {
            chosen = Some(possible);
            break;
        }
    }
    Ok(chosen.filter(|state| unobstructed(level, *state, pos, obstacles, collision)))
}
