use calcite_data::damage_type_ids::GENERIC_KILL;
use calcite_plugins::{PlayerState,PlayerUpdate};
use calcite_world::StatKey;
use calcite_items::{EquipmentSlot, ItemStack};

use super::{Arena,DamageSource,PlayListener};

pub(in crate::game) enum Durability {
    Requested(i32),
    Rolled(i32),
}

impl From<i32> for Durability {
    fn from(amount: i32) -> Self { Self::Requested(amount) }
}

impl super::EffectInstance{
    pub(in crate::game) fn as_plugin_effect(&self)->calcite_plugins::PotionEffect{
        calcite_plugins::PotionEffect{
            id:self.effect,duration:self.duration,amplifier:self.amplifier,ambient:self.ambient,particles:self.visible,icon:self.show_icon,
        }
    }
}

impl PlayListener {
    pub(in crate::game) fn plugin_flags(&self)->u8{self.entity_data.shared_flags()}

    pub(in crate::game) fn plugin_appearance(&self)->(bool,bool){
        (self.entity_data.glowing_tag(),self.entity_data.invisible())
    }

    pub(in crate::game) fn set_entity_flag(&mut self,flag:calcite_plugins::EntityFlag,on:bool){
        match flag{
            calcite_plugins::EntityFlag::Glowing=>{
                self.entity_data.set_glowing_tag(on);
                let data=self.carried.kept_mut();
                if on{data.insert("Glowing".into(),calcite_nbt::Tag::Byte(1));}
                else{data.remove("Glowing");}
            }
            calcite_plugins::EntityFlag::Invisible=>self.entity_data.set_invisible(on),
        }
    }

    pub(in crate::game) fn plugin_gravity(&mut self, enabled: Option<bool>) -> bool {
        if let Some(enabled) = enabled {
            self.movement.body.set_no_gravity(!enabled);
            self.entity_data.set_no_gravity(!enabled);
        }
        !self.movement.body.no_gravity()
    }

    pub(in crate::game) fn plugin_location(&self)->calcite_plugins::Location{
        calcite_plugins::Location{world:self.level_index(),position:self.position(),rotation:self.rotation()}
    }

    pub(in crate::game) fn projectile_motion(&self) -> ([f64; 3], bool) {
        (self.movement.known_movement(), self.movement.body.on_ground)
    }

    pub(in crate::game) fn plugin_accepts_moves(&self)->bool{
        self.movement.client_loaded()&&!self.movement.awaiting_position()&&!self.has_won_game()&&self.is_alive()&&!self.is_sleeping()
    }

    pub(in crate::game) fn plugin_flight_toggle(&self,flying:bool)->bool{
        self.abilities.may_fly()&&self.abilities.flying()!=flying
    }

    pub(in crate::game) fn plugin_abilities(&self)->Vec<u8>{self.abilities.packet()}

    pub(in crate::game) fn plugin_sprinting(&self)->bool{self.entity_data.sprinting()}

    pub(in crate::game) fn pending_plugin_teleport(&self)->bool{
        self.movement.plugin_teleport&&self.movement.awaiting_position()
    }

    pub(in crate::game) fn plugin_values(&self) -> Option<&calcite_nbt::Compound> {
        self.carried.kept().compound(calcite_world::PLUGIN_VALUES)
    }

    pub(in crate::game) fn set_plugin_values(&mut self, data: calcite_nbt::Compound) {
        let values = self.carried.kept_mut();
        if data.is_empty() { values.remove(calcite_world::PLUGIN_VALUES); }
        else { values.insert(calcite_world::PLUGIN_VALUES.to_owned(), calcite_nbt::Tag::Compound(data)); }
    }

    pub(in crate::game) fn language(&self)->&str {&self.information.language}

    pub(in crate::game) fn plugin_effects(&self)->Vec<calcite_plugins::PotionEffect>{
        self.effects.iter().map(super::EffectInstance::as_plugin_effect).collect()
    }

    pub(in crate::game) fn plugin_health(&self)->calcite_plugins::Health{
        calcite_plugins::Health{current:self.health(),maximum:self.max_health(),absorption:self.entity_data.absorption()}
    }

    pub(in crate::game) fn plugin_state(&self)->PlayerState{
        let (exp,level,total)=self.vitals.experience();
        let abilities=self.abilities.snapshot();
        let client=&self.information;
        PlayerState{
            options:calcite_plugins::ClientOptions{
                view_distance:client.view_distance,
                chat_visibility:client.chat_visibility,
                chat_colors:client.chat_colors,
                model_customisation:client.model_customisation,
                main_hand:client.main_hand,
                text_filtering:client.text_filtering,
                allows_listing:client.allows_listing,
                particle_status:client.particle_status,
            },
            health_scale:self.health_scale,
            health_scaled:self.health_scaled,
            max_air:self.max_air,
            fall_distance:self.movement.body.fall_distance as f32,
            sleeping:self.is_sleeping(),
            sleeping_ignored:self.sleeping_ignored,
            compass:self.compass_target,
            time:self.player_time,
            rain:self.player_rain,
            food:self.food_level(),
            exhaustion:self.food.exhaustion(),
            saturation:self.food.saturation(),
            air:self.entity_data.air(),
            fire:self.timers.fire,
            frozen:self.entity_data.ticks_frozen(),
            portal_cooldown:self.timers.portal_cooldown,
            invulnerable_time:self.timers.invulnerable_time,
            age:self.timers.age,
            exp,level,total,
            flying:abilities.flying,
            on_ground:self.movement.body.on_ground,
            gliding:self.fall_flying(),
            swimming:self.is_swimming(),
            in_water:self.in_water(),
            in_lava:self.in_lava(),
            may_fly:abilities.may_fly,
            walk_speed:abilities.walking_speed*2.0,
            fly_speed:abilities.flying_speed*2.0,
            invulnerable:abilities.invulnerable,
            sprinting:self.entity_data.sprinting(),
            sneaking:self.entity_data.shift_key_down(),
        }
    }

    pub(in crate::game) fn wear_amount(&self, stack: &ItemStack, amount: i32, shared: &crate::game::Shared) -> i32 {
        if !stack.is_damageable() || self.has_infinite_materials() { return 0; }
        if amount <= 0 { return amount; }
        stack.durability_change(amount, &mut crate::game::enchanted_conditions::tool_checks(&shared.world.levels[self.level], stack))
    }

    pub(in crate::game) fn wear_stack(&mut self, stack: &mut ItemStack, amount: impl Into<Durability>, arena: &mut Arena) -> Option<ItemStack> {
        let amount = match amount.into() {
            Durability::Rolled(amount) => amount,
            Durability::Requested(amount) => self.wear_amount(stack, amount, arena.shared),
        };
        self.apply_wear(stack, amount, arena)
    }

    pub(super) fn equipment_wear(&mut self, stack: &ItemStack, amount: impl Into<Durability>, slot: EquipmentSlot, shared: &crate::game::Shared) -> Option<Durability> {
        let amount = amount.into();
        let Durability::Requested(original) = amount else { return Some(amount) };
        if !shared.world.levels[self.level].plugin_events.smp.wear { return Some(amount); }
        let rolled = self.wear_amount(stack, original, shared);
        if rolled != 0 {
            let item = stack.clone();
            self.smp_action(move |game, id, level| game.wear_equipment(id, level, slot, item, original, rolled));
        }
        None
    }

    pub(in crate::game) fn commit_wear(&mut self, slot: EquipmentSlot, expected: &ItemStack, amount: i32, arena: &mut Arena) {
        let Some(mut stack) = self.inventory.item_by_slot(slot).filter(|s| s.item == expected.item).cloned() else { return };
        let mut wear = super::Wear { shared: arena.shared, commands: arena.commands, scores: arena.scores };
        self.hurt_and_break(&mut stack, Durability::Rolled(amount), slot, &mut wear);
        self.inventory.set_item_by_slot(slot, Some(stack));
    }

    pub(in crate::game) fn plugin_update(&mut self,update:PlayerUpdate,arena:&mut Arena)->bool{
        use PlayerUpdate::*;
        match update{
            Teleport(change)=>{
                let Some(flags)=super::Relatives::from_bits(change.relatives)else{return false;};
                self.movement.plugin_teleport=true;
                self.movement.teleport_with_motion(arena.commands,change.position,change.motion,change.rotation,flags);
                return true;
            }
            ResetPosition=>{
                self.movement.reset_position();
                return true;
            }
            AddEffect(effect) if effect.id<calcite_data::mob_effects().len()=>{
                let mut instance=super::EffectInstance::new(effect.id,effect.duration,effect.amplifier,effect.ambient,effect.particles);
                instance.show_icon=effect.icon;
                return self.add_effect(instance,arena);
            }
            RemoveEffect(id) if id<calcite_data::mob_effects().len()=>return self.remove_effect(id,arena),
            ClearEffects=>return self.remove_all_effects(arena),
            FallDistance(value) if value.is_finite()=>{
                self.movement.body.fall_distance=value.into();
                return true;
            }
            IgnoreSleep(value)=>{
                self.sleeping_ignored=value;
                return true;
            }
            Compass(target)=>{
                let Some(spawn)=super::level_info::target_spawn(&arena.shared.world,target) else{return false;};
                self.compass_target=Some(target);
                crate::game::send(arena.commands,super::spawn_position(&spawn));
                return true;
            }
            Spawn(Some(location),forced)=>{
                let Some(spawn)=super::level_info::target_spawn(&arena.shared.world,location) else{return false;};
                self.set_respawn(&spawn,forced);
                return true;
            }
            Spawn(None,_)=>{
                self.carried.clear_respawn();
                return true;
            }
            Weather(rain)=>{
                self.player_rain=rain;
                super::super::weather::send_weather(arena.commands,&arena.shared.world,self.level,rain,false);
                return true;
            }
            Time(time)=>{
                self.player_time=time;
                super::level_info::send_time(arena.commands,arena.shared,self.level,time);
                return true;
            }
            ResendHealth=>self.vitals.resend_health(),
            HealthScale(n,scaled) if n>0.0&&n.is_finite()=>{
                if self.health_scaled!=scaled||self.health_scale!=n{
                    self.health_scale=n;
                    self.health_scaled=scaled;
                    self.attributes.resend_max_health();
                }
            }
            Health(n) if n==0.0=>{self.hurt(&DamageSource::of(GENERIC_KILL.get()),f32::MAX,arena);}
            Health(n) if n>0.0&&n<=self.max_health()=>self.entity_data.set_health(n),
            Absorption(n) if n>=0.0&&n.is_finite()=>self.entity_data.set_absorption(n),
            Food(n)=>self.food.set_level(n),
            Saturation(n) if n>=0.0&&n.is_finite()=>self.food.set_saturation(n),
            Exhaustion(n) if n>=0.0&&n.is_finite()=>self.food.set_exhaustion(n),
            MaxAir(n)=>self.max_air=n,
            Air(n)=>self.entity_data.set_air(n),
            Fire(n)=>self.timers.fire=n,
            PortalCooldown(n)=>self.timers.portal_cooldown=n,
            Frozen(n) if n>=0=>self.entity_data.set_ticks_frozen(n),
            InvulnerabilityTicks(n)=>self.timers.invulnerable_time=n,
            Age(n) if n>0=>self.timers.age=n,
            Progress(n) if (0.0..=1.0).contains(&n)=>self.vitals.set_experience_progress(n),
            Level(n) if n>=0=>self.set_experience_levels(n),
            Total(n) if n>=0=>self.vitals.set_experience_total(n),
            GiveLevels(n)=>{self.give_experience_levels(n);}
            GivePoints(n)=>{self.give_experience_points(n);}
            Sprinting(value)=>self.set_sprinting(value,&arena.shared.settings.play),
            Gliding(value)=>self.request_glide(value,arena.shared),
            Swimming(value)=>self.set_swimming(value),
            Sneaking(value)=>self.entity_data.set_shift_key_down(value),
            _=>{
                match update{
                    Flight(value) if !value||self.abilities.may_fly()=>self.abilities.request_flying(value),
                    AllowFlight(value)=>self.abilities.allow_flight(value),
                    Invulnerable(value)=>self.abilities.set_invulnerable(value),
                    WalkingSpeed(n) if (-1.0..=1.0).contains(&n)=>self.abilities.walking_speed=n/2.0,
                    FlyingSpeed(n) if (-1.0..=1.0).contains(&n)=>self.abilities.set_flying_speed(n/2.0),
                    _=>return false,
                }
                self.update_abilities(arena.commands);
            }
        }
        self.send_health(arena.commands);
        self.vitals.send_experience(arena.commands);
        self.record_vitals(arena.commands,arena.scores);
        true
    }

    pub(in crate::game) fn statistic(&self,key:StatKey)->i32{self.stats.value(key)}

    pub(in crate::game) fn change_statistic(&mut self,group:&str,entry:&str,delta:i32,arena:&mut Arena){
        self.award_named_stat(group,entry,delta,arena.commands,arena.scores);
    }
}
