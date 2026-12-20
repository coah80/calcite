use calcite_data::FluidType;
use calcite_ai::{
    AnimalGlimpse, AnimalView, Controlled, Controls, Fluid, Glimpse, Home, Hops, MobView, PlayerGlimpse, Sensing,
};
use calcite_data::attribute_ids::TEMPT_RANGE;
use calcite_pathfinding::{NavigationKind, NodeEvaluator, PathNavigation, PathType, PathTypeCache};
use calcite_random::{LegacyRandom, RandomSource};

use super::ageable::Animal;
use super::controlled::MobBody;
use super::equipment::MobEquipment;
use super::offspring::{Draw, Inherit};
use crate::game::entities::data::SynchedData;
use crate::game::entities::tick::Effect;
use super::living::health;
use super::navigation::{LevelView, Navigation, Walker};
use super::state;
use crate::game::entities::Entities;
use crate::game::entities::entity::Entity;
use crate::game::entities::wetness::Wetness;
use crate::game::entities::resize::{fudged_position, outgrew};
use crate::physics::{Aabb, Dimensions};
use crate::game::spawning::SpawnView;

const REACH: i32 = 1;
const SIGHT_RANGE: f64 = 128.0;
const PARENT_AGE_AFTER_BREEDING: i32 = 6000;
const BREEDING_EXPERIENCE: i32 = 7;

pub struct Breeding {
    pub partner: i32,
    pub inherit: Inherit,
    pub love_cause: Option<u128>,
    pub experience: Option<i32>,
    pub sound: Option<&'static str>,
    pub brood: Brood,
}

#[derive(Clone, Copy)]
pub enum Brood {
    Child,
    Egg,
    Frogspawn,
    SnifferEgg { at: [f64; 3], plop: Option<crate::game::play::body::Footstep> },
}

const WATER_SEARCH_Y: i32 = 1;

pub struct MobCtx<'a> {
    pub me: MobBody<'a>,
    pub controls: &'a mut Controls,
    pub sensing: &'a mut Sensing,
    pub navigation: &'a mut Navigation,
    pub reins: Option<&'a mut super::reins::Reins>,
    pub keeps_own_navigation: bool,
    pub random: &'a mut LegacyRandom,
    pub data: &'a SynchedData,
    pub offspring: Draw,
    pub id: i32,
    pub uuid: u128,
    pub baby: bool,
    pub tempted_by: fn(u32) -> bool,
    pub recent_hurt: Option<(usize, Option<i32>)>,
    pub leash: Option<&'a mut crate::game::entities::leash::Leash>,
    pub shell: Option<&'a mut super::armadillo::Shell>,
    pub kind: usize,
    pub tick_count: i32,
    pub home: Option<Home>,
    pub on_fire: bool,
    pub panic_cause: bool,
    pub bred: Option<Breeding>,
    pub effects: Vec<Effect>,
    pub mob_drops: bool,
    pub controlled: bool,
    pub passenger: bool,
    pub carrying: bool,
    pub animal: Option<&'a mut Animal>,
    pub hops: Option<&'a mut Hops>,
    pub aquatic: Option<&'a mut super::aquatic::Aquatic>,
    pub hostile: Option<&'a mut super::hostile::Hostile>,
    pub hurt_by_mob: Option<i32>,
    pub walk_target: fn(&dyn SpawnView, [i32; 3]) -> f32,
    pub store: &'a Entities,
    pub players: &'a [PlayerGlimpse],
    pub wetness: &'a Wetness,
    pub first_tick: bool,
    pub target: Option<i32>,
    pub aggression: Vec<bool>,
    pub synched: Vec<(u8, calcite_protocol::play::EntityValue)>,
    pub last_hurt_by: Option<(i32, i32)>,
    pub vehicle: Option<i32>,
    pub boarding_cooldown: i32,
    pub equipment: &'a mut MobEquipment,
    pub persistence_required: &'a mut bool,
    pub mind: Option<&'a mut calcite_ai::brain::Mind>,
    pub brain: Option<super::MobBrain>,
    pub level_random: &'a mut LegacyRandom,
    pub after_brain: fn(&mut MobCtx<'_>),
    pub loot_rule: fn(&calcite_items::ItemStack) -> bool,
    pub can_pick_up_loot: bool,
    pub pet: Option<super::fauna::PetCtx<'a>>,
    pub anger: Option<super::fauna::AngerCtx<'a>>,
    pub keepers: &'a [super::fauna::Keeper],
    pub keeps_love_while_aging: bool,
    pub collider: crate::game::play::body::Collider,
    pub physique: Option<crate::game::play::body::Physique>,
    pub turtle: Option<&'a mut super::fauna::TurtleState>,
    pub breaks_doors: bool,
    pub bee: Option<&'a mut calcite_ai::BeeMind>,
    pub feline: Option<&'a mut super::fauna::Feline>,
    pub fox_crouch: Option<&'a mut f32>,
    pub bear_warning: Option<&'a mut i32>,
    pub panda: Option<&'a mut super::fauna::PandaMind>,
    pub in_powder_snow: bool,
    pub climbs_out_of_powder_snow: bool,
    pub steed: Option<super::equine::SteedCtx<'a>>,
    pub allay: Option<&'a mut super::allay::Allay>,
    pub guardian: Option<&'a mut super::guardian::Guardian>,
    pub bat: Option<&'a mut super::bat::Bat>,
    pub golem: Option<super::golem::GolemCtx<'a>>,
    pub raider: super::raider::RaiderCtx<'a>,
    pub villager: Option<&'a mut super::villager::Villager>,
    pub nether: Option<super::nether::NetherCtx<'a>>,
    pub zombie: Option<&'a mut super::zombie::Zombie>,
    pub trader: Option<&'a mut super::wandering_trader::WanderingTrader>,
    pub enderman: Option<&'a mut super::hostile::EndermanMind>,
    pub nautilus: Option<&'a mut super::nautilus::NautilusMind>,
    pub happy_ghast: Option<super::happy_ghast_view::HappyGhastCtx<'a>>,
    pub held: Option<Option<calcite_items::ItemStack>>,
    pub sound_source: i32,
    pub refresh_brain: bool,
    pub struck: bool,
    pub woken: Option<[i32; 3]>,
}

pub fn glimpsed_alive(entity: &Entity) -> bool {
    !entity.removed && state(entity).is_none_or(|_| health(&entity.data) > 0.0)
}

pub fn entity_glimpse(entity: &Entity) -> Glimpse {
    let alive = glimpsed_alive(entity);
    let size = entity.size();
    Glimpse {
        id: entity.id,
        position: entity.body.position,
        eye_y: entity.body.position[1] + f64::from(size.eye_height),
        rotation: entity.body.rotation,
        alive,
        size: [size.width, size.height],
    }
}

impl MobCtx<'_> {
    pub(super) fn collision_context(&self) -> calcite_physics::CollisionContext {
        self.collider.context(self.me.body.fall_distance, self.me.body.position[1])
    }

    pub(super) fn adult_size(&self) -> Dimensions {
        let definition = &calcite_data::entity_types()[self.kind];
        Dimensions { width: definition.width, height: definition.height, eye_height: definition.eye_height }
    }

    pub(super) fn refit_to(&mut self, default: Dimensions) {
        let new = default.scaled(self.me.living.applied_scale);
        let old = std::mem::replace(&mut self.me.size, new);
        if self.first_tick || !outgrew(old, new) {
            return;
        }
        let level = &self.me.world.levels[self.me.level];
        let context = self.collision_context();
        if let Some(position) = fudged_position(level, &context, self.me.body.position, (old, new)) {
            self.me.body.set_position(position);
        }
    }
}

impl MobCtx<'_> {
    pub(super) fn stop_in_place(&mut self) {
        super::navigation::stop_in_place(&mut self.navigation.path, self.me.living, &mut self.me.body.delta, self.leash.as_deref_mut());
    }

    fn level_bounds(&self) -> (i32, i32) {
        let dimension = self.me.world.levels[self.me.level].dimension_type;
        (dimension.min_y, dimension.min_y + dimension.height - 1)
    }
}

impl MobCtx<'_> {
    pub fn own_target(&self) -> Option<i32> {
        if !super::targeting::targets_from_brain(self.kind) {
            return self.target;
        }
        let memories = &self.mind.as_deref()?.memories;
        memories.get_copy(calcite_ai::brain::keys::ATTACK_TARGET).map(|calcite_ai::brain::EntityRef(id)| id)
    }

    pub fn valid_own_target(&self) -> Option<i32> {
        calcite_ai::valid_target(self, self.own_target())
    }

    pub fn resume_behaviors(&mut self) {
        if let Some(mut brain) = self.brain.take() {
            for behavior in brain.behaviors_mut() {
                calcite_ai::brain::Behavior::resume(behavior, self);
            }
            self.brain = Some(brain);
        }
    }
}

impl<'a> MobView for MobCtx<'a> {
    fn brain_halted(&self) -> bool {
        self.brain.as_ref().is_some_and(|brain| brain.halted())
    }

    fn take_goal_halt(&mut self) -> bool {
        std::mem::take(&mut self.struck)
    }

    fn with_own_navigation<R>(&mut self, act: impl FnOnce(&mut Self) -> R) -> R {
        let kept = std::mem::replace(&mut self.keeps_own_navigation, true);
        let result = act(self);
        self.keeps_own_navigation = kept;
        result
    }
    type Body = MobBody<'a>;

    fn body(&self) -> &MobBody<'a> {
        &self.me
    }

    fn parts(&mut self) -> (&mut MobBody<'a>, &mut Controls) {
        (&mut self.me, &mut *self.controls)
    }

    fn sensing(&mut self) -> &mut Sensing {
        self.sensing
    }

    fn random(&mut self) -> &mut LegacyRandom {
        self.random
    }

    fn id(&self) -> i32 {
        self.id
    }

    fn tick_count(&self) -> i32 {
        self.tick_count
    }

    fn no_action_time(&self) -> i32 {
        self.me.living.no_action_time
    }

    fn set_no_action_time(&mut self, ticks: i32) {
        self.me.living.no_action_time = ticks;
    }

    fn has_controlling_passenger(&self) -> bool {
        self.controlled
    }

    fn leashed(&self) -> bool {
        self.leash.is_some()
    }

    fn lures(&self, item: u32) -> bool {
        (self.tempted_by)(item)
    }

    fn water_malus(&self) -> f32 {
        self.own_malus().get(PathType::Water)
    }

    fn set_water_malus(&mut self, malus: f32) {
        match self.reins.as_deref_mut() {
            Some(reins) => reins.navigation.malus.set(PathType::Water, malus),
            None => self.navigation.malus.set(PathType::Water, malus),
        }
    }

    fn carries(&self, player: &PlayerGlimpse) -> bool {
        let mut vehicle = player.vehicle;
        while let Some(id) = vehicle {
            if id == self.id {
                return true;
            }
            vehicle = self.store.get(id).and_then(|entity| entity.vehicle);
        }
        false
    }

    fn is_baby(&self) -> bool {
        self.baby
    }

    fn tempt_range(&self) -> f64 {
        self.me.living.attributes.value(TEMPT_RANGE)
    }

    fn players(&self) -> &[PlayerGlimpse] {
        self.players
    }

    fn glimpse(&self, id: i32) -> Option<Glimpse> {
        if let Some(player) = self.players.iter().find(|player| player.glimpse.id == id) {
            return Some(player.glimpse);
        }
        self.store.get(id).map(entity_glimpse).or_else(|| self.store.departed_glimpse(id))
    }

    fn climbs_out_of_powder_snow(&self) -> bool {
        self.climbs_out_of_powder_snow
    }

    fn line_of_sight(&self, target: &Glimpse) -> bool {
        if self.ravager_dazed() {
            return false;
        }
        let [x, _, z] = self.me.body.position;
        let from = [x, self.me.eye_y(), z];
        let to = [target.position[0], target.eye_y, target.position[2]];
        let distance = (0..3).map(|axis| (to[axis] - from[axis]) * (to[axis] - from[axis])).sum::<f64>().sqrt();
        let context = self.collision_context();
        distance <= SIGHT_RANGE && self.me.world.levels[self.me.level].clip_colliders_for(from, to, &context).miss
    }

    fn navigation_done(&self) -> bool {
        match self.reins.as_deref() {
            Some(reins) if self.keeps_own_navigation => reins.navigation.path.is_done(),
            _ => self.navigation.path.is_done(),
        }
    }

    fn stop_navigation(&mut self) {
        match self.reins.as_deref_mut() {
            Some(reins) if self.keeps_own_navigation => reins.navigation.path.stop(),
            _ => self.navigation.path.stop(),
        }
    }

    fn move_to(&mut self, target: [f64; 3], speed: f64) -> bool {
        self.navigate(|path, view, cache, walker| path.move_to_point(view, Some(cache), walker, target, REACH, speed))
    }

    fn move_to_entity(&mut self, target: i32, speed: f64) -> bool {
        let Some(target) = self.glimpse(target) else {
            return false;
        };
        self.move_to_seen(&target, speed)
    }

    fn move_to_seen(&mut self, seen: &Glimpse, speed: f64) -> bool {
        let block = seen.position.map(|value| value.floor() as i32);
        self.navigate(|path, view, cache, walker| path.move_to_entity(view, Some(cache), walker, block, speed))
    }

    fn tick_navigation(&mut self) {
        if self.controls.frozen || self.bee.as_ref().is_some_and(|bee| bee.pollinating) {
            return;
        }
        self.navigate_own(|path, view, cache, walker| path.tick(view, Some(cache), walker));
    }

    fn custom_server_ai_step(&mut self) {
        if self.brain_halted() {
            return self.think_with_brain();
        }
        if self.fox_crouch.is_some() {
            self.pause_fox_controls();
        }
        self.pause_panda_controls();
        super::guardian::custom_server_ai_step(self);
        super::bat::custom_server_ai_step(self);
        self.vindicator_ai_step();
        self.spellcaster_ai_step();
        super::nether::custom_server_ai_step(self);
        self.enderman_custom_server_ai_step();
        self.wither_custom_server_ai_step();
        if self.bee.is_some() {
            return super::fauna::bee_custom_server_ai_step(self);
        }
        if self.feline.is_some() {
            return self.set_crouch();
        }
        if self.happy_ghast.is_some() {
            return self.happy_ghast_custom_server_ai_step();
        }
        self.think_with_brain();
    }

    fn tick_controls(&mut self, navigating: bool) {
        self.swap_reins_movement();
        self.tick_own_controls(navigating);
        self.swap_reins_movement();
    }

    fn fluid_height(&self, fluid: Fluid) -> f64 {
        match fluid {
            Fluid::Water => self.wetness.contact.height(FluidType::is_water),
            Fluid::Floatable => self.wetness.contact.height(FluidType::is_entity_floatable),
            Fluid::Lava => self.wetness.contact.height(FluidType::is_lava),
        }
    }

    fn fluid_jump_threshold(&self) -> f64 {
        super::hostile::fluid_jump_threshold(self.kind, self.me.size)
    }

    fn in_lava(&self) -> bool {
        self.wetness.in_lava()
    }

    fn in_water(&self) -> bool {
        self.wetness.in_water()
    }

    fn on_fire(&self) -> bool {
        self.on_fire
    }

    fn hurt_by_panic_cause(&self) -> bool {
        self.panic_cause
    }

    fn water_nearby(&self, horizontal: i32) -> Option<[i32; 3]> {
        let origin = self.me.body.block_position();
        if !calcite_physics::block_collision_shape(self.me.block(origin), &self.me.world.levels[self.me.level], origin).is_empty() {
            return None;
        }
        calcite_ai::brain::ManhattanBox::new(origin, horizontal, WATER_SEARCH_Y, horizontal).find(|&block| self.me.block(block).fluid().is_water())
    }

    fn home(&self) -> Option<Home> {
        self.home
    }

    fn outside_build_height(&self, y: i32) -> bool {
        let (min, max) = self.level_bounds();
        y < min || y > max
    }

    fn max_y(&self) -> i32 {
        self.level_bounds().1
    }

    fn stable_destination(&self, block: [i32; 3]) -> bool {
        let context = self.collision_context();
        self.navigation.path.is_stable_destination(&self.view(), &context, block)
    }

    fn has_malus(&mut self, block: [i32; 3]) -> bool {
        self.navigate_own(|_, view, cache, walker| {
            let path_type = NodeEvaluator::static_path_type(view, Some(cache), walker, block);
            walker.malus.get(path_type) != 0.0
        })
    }

    fn walk_target_value(&self, block: [i32; 3]) -> f32 {
        if let Some(turtle) = self.turtle.as_deref() {
            return super::fauna::turtle_walk_target(&self.me.world.levels[self.me.level], block, turtle.going_home);
        }
        if matches!(self.nether, Some(super::nether::NetherCtx::Boar { overworld: Some(_), .. })) && calcite_ai::brain::mobs::hoglin::near_repellent(self, block) {
            return -1.0;
        }
        (self.walk_target)(&self.me.world.levels[self.me.level], block)
    }

    fn is_water(&self, block: [i32; 3]) -> bool {
        self.me.block(block).fluid().is_water()
    }

    fn is_solid(&self, block: [i32; 3]) -> bool {
        self.me.block(block).is_solid()
    }

    fn bright_outside(&self) -> bool {
        self.me.world.levels[self.me.level].is_bright_outside()
    }

    fn ground_navigation(&self) -> bool {
        matches!(self.navigation.path.kind(), NavigationKind::Ground | NavigationKind::WallClimber | NavigationKind::Warden)
    }
}

impl MobCtx<'_> {
    fn view(&self) -> LevelView<'_> {
        LevelView {
            world: self.me.world,
            level: self.me.level,
        }
    }

    pub(super) fn path_for_other_reaches(&mut self, other: i32, target: [i32; 3], accuracy: i32) -> bool {
        let Some(entity) = self.store.get(other) else {
            return false;
        };
        let Some(mob) = state(entity) else {
            return false;
        };
        let follow_range = mob.living.attributes.value(calcite_data::attribute_ids::FOLLOW_RANGE);
        let mut path = PathNavigation::new(NavigationKind::Ground, follow_range);
        path.set_can_open_doors(true);
        path.set_can_float(true);
        path.set_required_path_length_for(super::villager::REQUIRED_PATH_LENGTH, follow_range);
        let mut movement = mob.controls.movement;
        let mut random = entity.random.clone();
        let mut malus = mob.navigation.malus.clone();
        let footing = super::navigation::footing(entity, mob, (self.store, self.players), self.me.world.difficulty);
        let water_hooks = super::navigation::water_hooks(mob.navigation.restored_water_malus, footing.on_fire, &footing.soaking);
        let view = LevelView { world: self.me.world, level: self.me.level };
        let mut cache = self.me.world.levels[self.me.level].path_types.borrow_mut();
        let mut walker = Walker {
            body: &entity.body,
            living: &mob.living,
            size: footing.size,
            movement: &mut movement,
            random: &mut random,
            malus: &mut malus,
            passenger: footing.passenger,
            soaking: footing.soaking,
            walks_on_powder_snow: footing.walks_on_powder_snow,
            stands_on_lava: mob.navigation.stands_on_lava,
            max_fall_distance: footing.max_fall_distance,
            water_hooks,
            creaking_home: None,
        };
        path.create_path_to(&view, Some(&mut cache), &mut walker, target, accuracy).is_some_and(|created| created.can_reach())
    }

    fn tick_own_controls(&mut self, navigating: bool) {
        super::drowned::steer(self);
        if let Some(block) = self.controls.movement.strafe_block(&self.me) {
            let path_type = self.navigate_own(|path, view, cache, walker| path.path_type_at(view, Some(cache), walker, block));
            self.controls.movement.judge_strafe(block, path_type == PathType::Walkable);
        }
        if self.hops.is_some() {
            calcite_ai::hopping::tick_controls(self, navigating);
        } else {
            super::nether::tick_controls(self);
            calcite_ai::square_look(self);
            if self.happy_ghast.is_some() {
                calcite_ai::ghast_flight(self);
            }
            calcite_ai::cube_steer(self);
            calcite_ai::vex_flight(self);
            calcite_ai::phantom_flight(self);
            super::equine::camel_controls(self);
            calcite_ai::tick_controls(self, navigating);
        }
    }

    pub(super) fn navigate<R>(&mut self, act: impl FnOnce(&mut PathNavigation, &LevelView, &mut PathTypeCache, &mut Walker) -> R) -> R {
        if self.keeps_own_navigation {
            return self.navigate_own(act);
        }
        let store = self.store;
        let vehicle = self.reins.as_ref().and_then(|reins| store.get(reins.vehicle)).and_then(|vehicle| Some((vehicle, state(vehicle)?)));
        if let (Some(vehicle), Some(reins)) = (vehicle, self.reins.as_deref_mut()) {
            let view = LevelView { world: self.me.world, level: self.me.level };
            let mut cache = self.me.world.levels[self.me.level].path_types.borrow_mut();
            let (path, mut walker) = super::reins::vehicle_walker(vehicle, &mut *self.navigation, &mut self.controls.movement, &mut reins.random, ((store, self.players), self.me.world.difficulty));
            return act(path, &view, &mut cache, &mut walker);
        }
        self.navigate_own(act)
    }

    pub(in crate::game) fn recompute_path(&mut self) {
        self.navigate(|path, view, cache, walker| path.recompute_path(view, Some(cache), walker));
    }

    pub(super) fn navigate_own<R>(&mut self, act: impl FnOnce(&mut PathNavigation, &LevelView, &mut PathTypeCache, &mut Walker) -> R) -> R {
        let view = LevelView {
            world: self.me.world,
            level: self.me.level,
        };
        let mut cache = self.me.world.levels[self.me.level].path_types.borrow_mut();
        let max_fall_distance = super::navigation::max_fall_distance(&self.fall());
        let soaking = super::navigation::Soaking::of(self.wetness);
        let creaking_home = matches!(self.hostile.as_deref(), Some(super::hostile::Hostile::Creaking(_))).then(|| super::hostile::creaking_home(self.data)).flatten();
        let (own, inherited) = match self.reins.as_deref_mut() {
            Some(reins) => (&mut reins.navigation, reins.inherits_malus.then_some(&mut self.navigation.malus)),
            None => (&mut *self.navigation, None),
        };
        let water_hooks = super::navigation::water_hooks(own.restored_water_malus, self.on_fire, &soaking);
        let Navigation { path, malus, stands_on_lava, .. } = own;
        let malus = inherited.unwrap_or(malus);
        let mut walker = Walker {
            body: &*self.me.body,
            living: &*self.me.living,
            size: self.me.size,
            movement: &mut self.controls.movement,
            random: &mut *self.random,
            malus,
            passenger: self.passenger,
            soaking,
            walks_on_powder_snow: self.me.walks_on_powder_snow,
            stands_on_lava: *stands_on_lava,
            max_fall_distance,
            water_hooks,
            creaking_home,
        };
        act(path, &view, &mut cache, &mut walker)
    }

    fn fall(&self) -> super::navigation::Fall {
        super::navigation::Fall {
            kind: self.kind,
            targeting: calcite_ai::valid_target(self, self.own_target()).is_some(),
            health: super::living::health(self.data),
            max_health: self.me.living.max_health(),
            difficulty: self.me.world.difficulty,
        }
    }

    pub fn nearby_box(&self, inflate: [f64; 3]) -> Aabb {
        self.me.body.area(self.me.size).inflate(inflate)
    }
}

impl AnimalView for MobCtx<'_> {
    fn age(&self) -> i32 {
        self.animal.as_deref().map_or(0, |animal| animal.ageable.age)
    }

    fn in_love(&self) -> bool {
        self.animal.as_deref().is_some_and(Animal::is_in_love)
    }

    fn same_kind_nearby(&self, inflate: [f64; 3]) -> Vec<i32> {
        let area = self.nearby_box(inflate);
        self.store
            .search(&area)
            .into_iter()
            .filter(|id| self.store.get(*id).is_some_and(|entity| entity.kind == self.kind || super::equine::shares_partners(self.kind, entity)))
            .collect()
    }

    fn animal(&self, id: i32) -> Option<AnimalGlimpse> {
        let entity = self.store.get(id)?;
        let animal = state(entity)?.kind.animal()?;
        let glimpse = entity_glimpse(entity);
        Some(AnimalGlimpse {
            glimpse,
            seen_by_anyone: glimpse.alive,
            visibility: 1.0,
            age: animal.ageable.age,
            in_love: animal.is_in_love(),
            panicking: state(entity).is_some_and(|mob| mob.panicking),
        })
    }

    fn can_mate(&self, partner: i32) -> bool {
        if let Some(mates) = super::equine::can_mate(self, partner) {
            return mates;
        }
        if !super::fauna::may_mate(self, partner) || !super::sniffer_view::may_mate(self, partner) {
            return false;
        }
        partner != self.id
            && self.in_love()
            && self.store.get(partner).is_some_and(|entity| entity.kind == self.kind)
            && self.animal(partner).is_some_and(|partner| partner.in_love)
    }

    fn breed(&mut self, partner: i32) {
        if self.turtle.is_some() {
            return self.breed_turtle(partner);
        }
        if calcite_data::entity_types()[self.kind].name == super::frog::FROG {
            return self.breed_frog(partner);
        }
        if calcite_data::entity_types()[self.kind].name == super::sniffer::SNIFFER {
            return self.breed_sniffer(partner);
        }
        let inherit = match self.store.get(partner) {
            Some(mate) => match super::equine::Breed::of_type(self.kind) {
                Some(breed) => {
                    let mother = super::equine::Parent { breed, data: self.data, attributes: &self.me.living.attributes };
                    super::equine::draw_foal(self.random, &mother, mate).map_or(Inherit::Mother, Inherit::Foal)
                }
                None => (self.offspring)(self.random, self.data, &mate.data),
            },
            None => Inherit::Mother,
        };
        let sound = super::fauna::breed_sound(self.kind, self.random);
        let love_cause = self.animal.as_deref().and_then(|animal| animal.love_cause);
        if !self.me.world.levels[self.me.level].plugin_events.smp.breed && let Some(animal) = self.animal.as_deref_mut() {
            animal.ageable.age = PARENT_AGE_AFTER_BREEDING;
            animal.in_love = 0;
        }
        let experience = self.mob_drops.then(|| self.random.next_int_bounded(BREEDING_EXPERIENCE) + 1);
        self.bred = Some(Breeding {
            partner,
            inherit,
            love_cause,
            experience,
            sound,
            brood: Brood::Child,
        });
    }
}

impl MobCtx<'_> {
    fn breed_frog(&mut self, partner: i32) {
        let love_cause = self.animal.as_deref().and_then(|animal| animal.love_cause);
        if let Some(animal) = self.animal.as_deref_mut() {
            animal.ageable.age = PARENT_AGE_AFTER_BREEDING;
            animal.in_love = 0;
        }
        let experience = self.mob_drops.then(|| self.random.next_int_bounded(BREEDING_EXPERIENCE) + 1);
        self.bred = Some(Breeding { partner, inherit: Inherit::Mother, love_cause, experience, sound: None, brood: Brood::Frogspawn });
        calcite_ai::brain::BrainView::memories_mut(self).set(calcite_ai::brain::keys::IS_PREGNANT, ());
    }

    fn breed_sniffer(&mut self, partner: i32) {
        let love_cause = self.animal.as_deref().and_then(|animal| animal.love_cause);
        if let Some(animal) = self.animal.as_deref_mut() {
            animal.ageable.age = PARENT_AGE_AFTER_BREEDING;
            animal.in_love = 0;
        }
        let experience = self.mob_drops.then(|| self.random.next_int_bounded(BREEDING_EXPERIENCE) + 1);
        let brood = self.sniffer_egg();
        self.bred = Some(Breeding { partner, inherit: Inherit::Mother, love_cause, experience, sound: None, brood });
    }

    fn breed_turtle(&mut self, partner: i32) {
        let love_cause = self.animal.as_deref().and_then(|animal| animal.love_cause);
        self.synched.push((calcite_data::entity_data_ids::TURTLE_HAS_EGG, calcite_protocol::play::EntityValue::Bool(true)));
        if let Some(animal) = self.animal.as_deref_mut() {
            animal.ageable.age = PARENT_AGE_AFTER_BREEDING;
            animal.in_love = 0;
        }
        let experience = self.mob_drops.then(|| self.random.next_int_bounded(BREEDING_EXPERIENCE) + 1);
        self.bred = Some(Breeding { partner, inherit: Inherit::Mother, love_cause, experience, sound: None, brood: Brood::Egg });
    }
}
