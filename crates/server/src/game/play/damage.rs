use calcite_data::attribute_ids::{ARMOR, ARMOR_TOUGHNESS, KNOCKBACK_RESISTANCE, MAX_HEALTH};
use crate::game::entities::ENTITY_DAMAGE;
use calcite_data::damage_tags::{
    BYPASSES_ARMOR, BYPASSES_COOLDOWN, BYPASSES_EFFECTS, BYPASSES_INVULNERABILITY,
    BYPASSES_RESISTANCE, DAMAGES_HELMET, IS_DROWNING, IS_FALL, IS_FIRE, IS_FREEZING, NO_HURT_SOUND,
    NO_IMPACT, NO_KNOCKBACK,
};
use calcite_data::damage_type_ids::{ENDER_PEARL, PLAYER_ATTACK, THORNS};
use calcite_data::effect_ids::{FIRE_RESISTANCE, INFESTED, RESISTANCE};
use calcite_data::game_rule_ids::{DROWNING_DAMAGE, FALL_DAMAGE, FIRE_DAMAGE, FREEZE_DAMAGE};
use calcite_items::EquipmentSlot;
use calcite_plugins::{Damage,DamageModifier,HitStyle};
use calcite_java::mth::{atan2, rad_to_deg};
use calcite_protocol::play::{self, DamageEvent};
use calcite_random::RandomSource;

use super::advancements::Broadcast;
use super::combat::{Arena, Culprit, DamageSource};
use super::combat_tracker::{CombatChange, Fall, FallLocation, Victim};
use super::sight::Signal;
use super::stats::Custom;
use super::PlayListener;
use crate::game::entities::mob::infested_launches;
use crate::game::combat_rules::{ARMOR_EFFECTIVENESS, damage_after_armor, knockback};
use crate::game::effect_rules::damage_after_resistance;
use crate::game::Shared;
use crate::world::game_events::Blow;
use crate::game::sounds::{PLAYERS, PlacedSound, SoundEvent, event_packet, sound_id, sound_packet};
use calcite_protocol::play::Sound;
use crate::outbox::Outbox;

const EASY: u8 = 1;
const HARD: u8 = 3;
const PEACEFUL: u8 = 0;
const COOLDOWN_THRESHOLD: i32 = 10;
const COOLDOWN_TICKS: i32 = 20;
const HURT_TICKS: i32 = 10;
const PLAYER_MEMORY_TICKS: i32 = 100;
const HELMET_FACTOR: f32 = 0.75;
const KNOCKBACK_POWER: f32 = 0.4;
const STAT_LIMIT: f32 = 3.402_823_5e37;
const STAT_SCALE: f32 = 10.0;
pub const DEATH_SOUND: &str = "minecraft:entity.player.death";
const THORNS_SOUND: &str = "minecraft:enchant.thorns.hit";
const PLAYER_TYPE: &str = "minecraft:player";

pub enum HitInput {
    Vanilla(f32),
    Approved(Box<Damage>),
    Cancelled,
}

impl HitInput {
    fn adjust(&self,modifier:DamageModifier,before:f32,after:f32)->f32{
        match self{
            Self::Approved(change)=>change.adjusted(modifier,before,after),
            _=>after,
        }
    }

    pub(super) fn adjust_reduction(&self,modifier:DamageModifier,before:f32,reduction:f32)->f32{
        if let Self::Approved(change)=self&&change.overrides(modifier){
            (before-change.adjusted(modifier,before,before-reduction)).max(0.)
        }else{reduction}
    }
}

enum Mitigation<'a>{
    Preview(&'a mut Damage),
    Apply(&'a HitInput),
}

impl Mitigation<'_>{
    fn step(&mut self,modifier:DamageModifier,before:f32,after:f32)->f32{
        match self{
            Self::Preview(result)=>{
                result.step(modifier,before,after);
                after
            }
            Self::Apply(input)=>input.adjust(modifier,before,after),
        }
    }
}

fn rules_protect(source: &DamageSource, arena: &Arena) -> bool {
    let rules = &arena.shared.world.rules;
    if source.is(IS_DROWNING) {
        return !rules.boolean(DROWNING_DAMAGE);
    }
    if source.is(IS_FALL) {
        return !rules.boolean(FALL_DAMAGE);
    }
    if source.is(IS_FIRE) {
        return !rules.boolean(FIRE_DAMAGE);
    }
    source.is(IS_FREEZING) && !rules.boolean(FREEZE_DAMAGE)
}

const LAST_BLOW_TICKS: i64 = 40;

pub fn catalyst_blow(last: Option<(Blow, i64)>, game_time: i64, killer: Option<u128>) -> Blow {
    match last {
        Some((blow, stamp)) if game_time - stamp <= LAST_BLOW_TICKS => blow,
        _ => Blow { kind: PLAYER_ATTACK.get() as u32, causing: killer, direct: killer },
    }
}

pub fn living_killer(source: &DamageSource) -> Option<&[(u32, i32)]> {
    source.causing.as_ref().filter(|killer| killer.living()).map(|killer| &killer.worn_enchantments[..])
}

pub fn catalyst_killer<'a>((last, remembered): (Option<(Blow, i64)>, Option<&'a [(u32, i32)]>), game_time: i64, lethal: Option<&'a DamageSource>) -> Option<&'a [(u32, i32)]> {
    let (blow, _) = last.filter(|&(_, stamp)| game_time - stamp <= LAST_BLOW_TICKS)?;
    let causing = blow.causing?;
    match lethal.filter(|source| source.causing.as_ref().is_some_and(|killer| killer.uuid == causing)) {
        Some(source) => living_killer(source),
        None => remembered,
    }
}

pub fn stat_amount(amount: f32) -> Option<i32> {
    (amount > 0.0).then_some(amount).and_then(capped_stat)
}

fn capped_stat(amount: f32) -> Option<i32> {
    (amount < STAT_LIMIT).then(|| (amount * STAT_SCALE).round() as i32)
}

impl PlayListener {
    pub fn culprit(&self, board: &crate::game::scoreboard::Scoreboard) -> Culprit {
        Culprit {
            aim: None,
            entity_id: self.entity_id,
            kind: calcite_data::entity_type_id(PLAYER_TYPE).expect("vanilla has players"),
            uuid: self.profile.id,
            score_name: self.profile.name.clone(),
            name: self.display_name(board),
            position: self.movement.body.position,
            creative: self.abilities.instabuild(),
            team: board.team_of(&self.profile.name).map(|team| team.name.clone()),
            held_name: Culprit::held_name(self.inventory.item_by_slot(EquipmentSlot::MainHand)),
            mob: false,
            living: true,
            player: true,
            may_build: self.abilities.may_build(),
            weapon: self.inventory.item_by_slot(EquipmentSlot::MainHand).filter(|stack| !stack.is_empty()).cloned(),
            worn_enchantments: crate::game::enchanted::worn_value_enchantments(|slot| self.inventory.item_by_slot(slot)),
            loot_facts: None,
            drop_random: None,
            pierces: false,
            disables_blocking: self.disables_blocking(),
            throws: None,
            projectile_fire: None,
            tamer: None,
        }
    }

    pub(super) fn dead_or_dying(&self) -> bool {
        self.entity_data.health() <= 0.0
    }

    pub(in crate::game) fn alive(&self) -> bool {
        !self.combat.removed && self.entity_data.health() > 0.0
    }

    pub fn is_invulnerable(&self) -> bool {
        self.carried.invulnerable() || self.timers.invulnerable_time > 0
    }

    pub(super) fn invulnerable_to(&self, source: &DamageSource, arena: &Arena) -> bool {
        self.combat.removed
            || self.is_invulnerable() && !source.is(BYPASSES_INVULNERABILITY) && !source.is_creative_player()
            || self.immune_by_enchantment(source, arena)
            || self.movement.changing_dimension && source.kind != ENDER_PEARL.get()
            || rules_protect(source, arena)
            || !self.movement.client_loaded()
    }

    fn may_be_harmed_by(&self, attacker: &Culprit, arena: &Arena) -> bool {
        !attacker.player || arena.shared.world.player_can_harm_player(self.profile.id, attacker.uuid)
    }

    pub fn pulse(&self) -> u32 {
        self.pulse
    }

    pub(in crate::game) fn stir(&mut self) {
        self.pulse = self.pulse.wrapping_add(1);
    }

    pub fn hurt(&mut self,source:&DamageSource,amount:f32,arena:&mut Arena)->bool{
        self.hurt_from(source,amount,HitStyle::Normal,None,arena)
    }

    pub(super) fn hurt_from(&mut self,source:&DamageSource,amount:f32,style:HitStyle,block:Option<[i32;3]>,arena:&mut Arena)->bool{
        if arena.shared.combat_hooks.damage{
            if self.dead_or_dying(){return false;}
            self.signal(Signal::IncomingDamage(Box::new(source.clone()),amount,style,block));
            true
        }else{
            self.receive_hit(source,HitInput::Vanilla(amount),arena)
        }
    }

    fn can_hurt(&self,source:&DamageSource,arena:&Arena)->bool{
        !self.invulnerable_to(source,arena)
            && !source.causing.as_ref().is_some_and(|attacker|!self.may_be_harmed_by(attacker,arena))
            && !(self.abilities.invulnerable()&&!source.is(BYPASSES_INVULNERABILITY))
            && !self.dead_or_dying()
    }

    fn scaled(&self,source:&DamageSource,amount:f32,arena:&Arena)->f32{
        if !source.scales_with_difficulty(){return amount;}
        match arena.shared.difficulty(){
            PEACEFUL=>0.,
            EASY=>(amount/2.+1.).min(amount),
            HARD=>amount*3./2.,
            _=>amount,
        }
    }

    fn ignores(&self,source:&DamageSource,damage:f32)->bool{
        damage==0.&&!source.knocks_back_at_zero_damage()||source.is(IS_FIRE)&&self.effects.has(FIRE_RESISTANCE)
    }

    fn strikes_helmet(&self,source:&DamageSource)->bool{
        source.is(DAMAGES_HELMET)&&self.inventory.item_by_slot(EquipmentSlot::Head).is_some_and(|stack|!stack.is_empty())
    }

    fn reduces_for_cooldown(&self,source:&DamageSource)->bool{
        self.combat.damage_cooldown>COOLDOWN_THRESHOLD&&!source.is(BYPASSES_COOLDOWN)
    }

    pub(in crate::game) fn preview_hit(&mut self,source:&DamageSource,amount:f32,arena:&mut Arena)->Option<Damage>{
        if !self.can_hurt(source,arena){return None;}
        let scaled=self.scaled(source,amount,arena);
        if self.ignores(source,scaled){return None;}
        self.preview_modifiers(source,scaled,arena)
    }

    pub(in crate::game) fn preview_modifiers(&mut self,source:&DamageSource,base:f32,arena:&mut Arena)->Option<Damage>{
        let mut damage=base.clamp(0.,f32::MAX);
        let mut parts=Damage::new(damage);
        if let Some(blocked)=self.preview_blocking(source,damage){
            parts.step(DamageModifier::Blocking,damage,damage-blocked);
            damage-=blocked;
        }
        if self.strikes_helmet(source){
            parts.step(DamageModifier::HardHat,damage,damage*HELMET_FACTOR);
            damage*=HELMET_FACTOR;
        }
        if self.reduces_for_cooldown(source){
            if damage<=self.combat.last_hurt{return None;}
            parts.step(DamageModifier::InvulnerabilityReduction,damage,damage-self.combat.last_hurt);
            damage-=self.combat.last_hurt;
        }
        let random=self.random.clone();
        self.mitigate(source,damage,Mitigation::Preview(&mut parts),arena);
        self.random=random;
        Some(parts)
    }

    pub(in crate::game) fn player_killer(&self)->Option<u128>{
        self.combat.kill_credit().filter(|credit|credit.player).map(|credit|credit.uuid)
    }

    pub(in crate::game) fn receive_hit(&mut self,source:&DamageSource,input:HitInput,arena:&mut Arena)->bool{
        if matches!(input,HitInput::Cancelled){return false;}
        self.stir();
        if !self.can_hurt(source,arena){return false;}
        self.remove_entities_on_shoulder(arena.shared);
        let mut damage=match &input{
            HitInput::Vanilla(amount)=>self.scaled(source,*amount,arena),
            HitInput::Approved(damage)=>damage.base(),
            HitInput::Cancelled=>return false,
        };
        if self.ignores(source,damage){return false;}
        if self.is_sleeping() {
            self.rise_before_harm(arena.shared);
            self.signal(Signal::WakeUp { forceful: true, risen: true });
            self.defer_own_packets();
        }
        damage = damage.max(0.0);
        let original = damage;
        let blocked = self.apply_item_blocking(source,damage,&input,arena);
        let blocked_amount = blocked.as_ref().map(|blocked| blocked.amount);
        damage -= blocked_amount.unwrap_or(0.0);
        let blocking = blocked.is_some();
        if self.strikes_helmet(source) {
            self.hurt_helmet(source, damage, arena);
            damage=input.adjust(DamageModifier::HardHat,damage,damage*HELMET_FACTOR);
        }
        if !damage.is_finite() {
            damage = f32::MAX;
        }
        let full = !self.reduces_for_cooldown(source);
        if full {
            self.combat.last_hurt = damage;
            self.combat.damage_cooldown = COOLDOWN_TICKS;
            self.actually_hurt(source,damage,&input,arena);
            self.timers.hurt_time = HURT_TICKS;
        } else {
            if damage <= self.combat.last_hurt {
                return false;
            }
            let amount=input.adjust(DamageModifier::InvulnerabilityReduction,damage,damage-self.combat.last_hurt);
            self.actually_hurt(source,amount,&input,arena);
            self.combat.last_hurt = damage;
        }
        if let Some(attacker) = &source.causing {
            let age = self.timers.age;
            let kind = calcite_data::entity_type_id(PLAYER_TYPE).expect("vanilla has players");
            self.combat.remember(attacker, age, PLAYER_MEMORY_TICKS, source.angers(kind));
        }
        if full {
            match blocked.filter(|blocked| blocking && !blocked.broke) {
                Some(blocked) => self.on_blocked(blocked.sound),
                None => self.broadcast_damage_event(source, arena),
            }
            if !source.is(NO_IMPACT) && (!blocking || damage > 0.0) {
                self.combat.sync_velocity = true;
            }
            if !source.is(NO_KNOCKBACK) && !(blocking && damage <= 0.0) {
                self.deal_default_knockback(source, arena, blocking);
            }
        }
        if self.dead_or_dying() {
            if !self.check_totem_death_protection(source, arena) {
                if arena.shared.combat_hooks.death{
                    self.signal(Signal::LethalDamage(Box::new(source.clone()),full));
                }else{
                    self.finish_death(source,full,None,arena);
                }
            }
        } else if full {
            self.play_hurt_sound(source, arena);
            self.play_secondary_hurt_sound(source, arena);
        }
        if !blocking || damage > 0.0 {
            let game_time = arena.shared.world.levels[self.level].game_time();
            self.combat.last_damage = Some((source.kind, game_time));
            if !self.dead_or_dying() {
                self.combat.last_blow = Some((source.catalyst_blow(), game_time));
                self.combat.last_blow_worn = living_killer(source).map(<[_]>::to_vec);
            }
            self.infest(arena.shared);
        }
        let facts = source.hurt((original, damage, blocking));
        let blocked_stat = blocked_amount.and_then(capped_stat);
        match facts.blow.source.is_some() || facts.blow.direct.is_some() {
            true => self.signal(Signal::Struck(Box::new(facts.clone()), blocked_stat)),
            false => self.struck(&facts, blocked_stat, arena),
        }
        if let Some(player) = source.player_cause() {
            self.signal(Signal::HurtByPlayer(player, Box::new(facts)));
        }
        !blocking || damage > 0.0
    }

    fn infest(&mut self, shared: &Shared) {
        if !self.effects.has(INFESTED) {
            return;
        }
        let height = f64::from(self.dimensions(shared).height);
        let (position, rotation) = (self.position(), self.rotation());
        let launches = infested_launches(&mut self.random, position, height, rotation);
        if !launches.is_empty() {
            self.signal(Signal::Infested(launches));
        }
    }

    fn mitigate(&mut self,source:&DamageSource,amount:f32,mut phase:Mitigation,arena:&mut Arena)->f32{
        let mut damage=amount;
        let applying=matches!(phase,Mitigation::Apply(_));
        if !source.is(BYPASSES_ARMOR){
            if applying{self.hurt_armor(source,damage,arena);}
            let armor=self.attributes.value(ARMOR).floor() as f32;
            let toughness=self.attributes.value(ARMOR_TOUGHNESS) as f32;
            let weapon=source.direct.as_ref().and_then(|direct|direct.weapon.as_ref());
            let mitigated=damage_after_armor(damage,(armor,toughness),(weapon,|enchantments:&[(u32,i32)],fraction|
                self.struck_value((source,&*arena),(enchantments,ARMOR_EFFECTIVENESS),fraction)));
            damage=phase.step(DamageModifier::Armor,damage,mitigated);
        }
        if !source.is(BYPASSES_EFFECTS){
            if let Some(amplifier)=self.effects.amplifier(RESISTANCE)&&!source.is(BYPASSES_RESISTANCE){
                let before=damage;
                damage=phase.step(DamageModifier::Resistance,damage,damage_after_resistance(damage,amplifier));
                if applying&&let Some(resisted)=stat_amount(before-damage){
                    self.award_stat(Custom::DamageResisted,resisted,arena.commands,arena.scores);
                }
            }
            damage=phase.step(DamageModifier::Magic,damage,self.after_protection(source,arena,damage));
        }
        let original=damage;
        let absorption=self.entity_data.absorption();
        damage=phase.step(DamageModifier::Absorption,damage,(damage-absorption).max(0.));
        if applying{
            self.set_absorption(absorption-(original-damage).max(0.));
            if let Some(absorbed)=stat_amount(original-damage){
                self.award_stat(Custom::DamageAbsorbed,absorbed,arena.commands,arena.scores);
            }
        }
        damage
    }

    fn actually_hurt(&mut self, source:&DamageSource, amount:f32,input:&HitInput,arena:&mut Arena){
        if self.invulnerable_to(source,arena){return;}
        let damage=self.mitigate(source,amount,Mitigation::Apply(input),arena);
        if damage != 0.0 {
            self.food
                .cause_exhaustion(source.data().exhaustion, self.abilities.invulnerable());
            self.record_damage(source, damage, arena);
            self.set_health(self.entity_data.health() - damage);
            if damage < STAT_LIMIT {
                let taken = (damage * STAT_SCALE).round() as i32;
                self.award_stat(Custom::DamageTaken, taken, arena.commands, arena.scores);
            }
            self.vibrate(ENTITY_DAMAGE);
        }
    }

    fn record_damage(&mut self, source: &DamageSource, damage: f32, arena: &mut Arena) {
        let name = self.display_name(arena.scores.board);
        let victim = Victim {
            name: &name,
            alive: self.alive(),
            age: self.timers.age,
            kill_credit: None,
        };
        let body = &self.movement.body;
        let climbed = body.last_climbable().map(|pos| arena.shared.world.block_state(self.level, pos));
        let fall = Fall { distance: body.fall_distance as f32, location: FallLocation::current(climbed, self.in_water()) };
        let changes = self.combat.tracker.record_damage(source, damage, fall, &victim);
        self.apply_combat_changes(changes, arena);
    }

    pub(super) fn recheck_combat(&mut self, arena: &Arena) {
        let name = self.display_name(arena.scores.board);
        let victim = Victim {
            name: &name,
            alive: self.alive(),
            age: self.timers.age,
            kill_credit: None,
        };
        let changes = self.combat.tracker.recheck_status(&victim);
        self.apply_combat_changes(changes, arena);
    }

    pub(super) fn apply_combat_changes(&mut self, changes: Vec<CombatChange>, arena: &Arena) {
        for change in changes {
            let packet = match change {
                CombatChange::Entered => play::player_combat_enter(),
                CombatChange::Left(duration) => play::player_combat_end(duration),
            };
            self.send_in_order(arena.commands, packet);
        }
    }

    pub(super) fn set_health(&mut self, health: f32) {
        let max = self.attributes.value(MAX_HEALTH) as f32;
        self.entity_data.set_health(health.max(0.0).min(max));
    }

    pub(in crate::game) fn send_touched_health(&mut self, arena: &Arena) {
        self.send_health(arena.commands);
    }

    pub(super) fn set_absorption(&mut self, absorption: f32) {
        let max = self.attributes.value(calcite_data::attribute_ids::MAX_ABSORPTION) as f32;
        self.entity_data.set_absorption(absorption.max(0.0).min(max));
    }

    fn broadcast_damage_event(&mut self, source: &DamageSource, arena: &Arena) {
        let packet = play::damage_event(&DamageEvent {
            entity_id: self.entity_id,
            damage_type: source.kind as i32,
            cause: source.causing.as_ref().map(|causing| causing.entity_id),
            direct: source.direct.as_ref().map(|direct| direct.entity_id),
            position: source.position,
        });
        self.send_in_order(arena.commands, packet.clone());
        self.signal(Signal::ToTrackers(packet));
    }

    fn deal_default_knockback(&mut self, source: &DamageSource, arena: &Arena, blocking: bool) {
        let (xd, zd) = source.knockback_direction(self.movement.body.position);
        let resistance = self.attributes.value(KNOCKBACK_RESISTANCE);
        knockback(&mut self.movement.body, &mut self.random, resistance, f64::from(KNOCKBACK_POWER), xd, zd);
        if blocking {
            return;
        }
        let yaw = self.movement.body.rotation[0];
        self.combat.hurt_dir = (rad_to_deg(atan2(zd, xd)) - f64::from(yaw)) as f32;
        self.send_in_order(arena.commands, play::hurt_animation(self.entity_id, self.combat.hurt_dir));
    }

    pub(super) fn play_voice(&mut self, sound: &'static str, arena: &Arena) {
        self.play_sound_to_others(sound, 1.0, 1.0, arena.shared);
    }

    pub(super) fn play_sound_to_others(&mut self, sound: &'static str, volume: f32, pitch: f32, shared: &Shared) {
        self.play_event_to_others(sound_id(sound).into(), volume, pitch, shared);
    }

    pub(super) fn play_event_to_others(&mut self,event:calcite_data::SoundEvent,volume:f32,pitch:f32,shared:&Shared){
        self.play_categorized_event(event,PLAYERS,volume,pitch,shared)
    }

    pub(super) fn play_categorized_event(&mut self,event:calcite_data::SoundEvent,source:i32,volume:f32,pitch:f32,shared:&Shared){
        let position = self.movement.body.position;
        let seed = shared.world.levels[self.level].sound_seeds.borrow_mut().next_long();
        let (packet, range) = event_packet(event, &Sound { source, position, volume, pitch, seed });
        self.signal(Signal::Announce(Broadcast::Sound(PlacedSound {
            range,
            level: self.level,
            position,
            volume,
            packet,
        })));
    }

    fn play_hurt_sound(&mut self, source: &DamageSource, arena: &Arena) {
        if !source.is(NO_HURT_SOUND) {
            self.play_voice(source.data().hurt_sound, arena);
        }
    }

    pub(super) fn play_secondary_hurt_sound(&mut self, source: &DamageSource, arena: &Arena) {
        if self.entity_data.silent() || source.kind != THORNS.get() {
            return;
        }
        self.play_sound_to_all(THORNS_SOUND, 1.0, 1.0, arena.commands, arena.shared);
    }

    pub(super) fn play_sound_to_all(&mut self, sound: &'static str, volume: f32, pitch: f32, commands: &Outbox, shared: &Shared) {
        let event = SoundEvent { name: sound, source: PLAYERS };
        let position = self.movement.body.position;
        let seed = shared.world.levels[self.level].sound_seeds.borrow_mut().next_long();
        let packet = sound_packet(&event, position, volume, pitch, seed);
        self.send_in_order(commands, packet.clone());
        self.signal(Signal::Announce(Broadcast::Sound(PlacedSound {
            range: None,
            level: self.level,
            position,
            volume,
            packet,
        })));
    }
}
