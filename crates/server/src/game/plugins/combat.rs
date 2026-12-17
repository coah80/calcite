use calcite_plugins::{Change,Combat,Damage,DamageOrigin,HitStyle,Location};
use crate::game::commands::{Target,View};
use crate::game::entities::{Member,mob};
use crate::game::play::{Arena,DamageSource,HitInput,PlayListener};
use super::{Game,ConnectionId};

pub(in crate::game) enum PendingDeath{
    Player(ConnectionId,Box<DamageSource>,bool),
    Mob(usize,i32,Box<DamageSource>,Option<(crate::game::play::body::Footstep,i32)>),
}

impl DamageSource{
    pub(in crate::game) fn plugin_origin(&self,world:usize,block:Option<[i32;3]>)->DamageOrigin{
        DamageOrigin{
            kind:self.data().name,
            causing:self.causing.as_ref().map(|entity|entity.uuid),
            direct:self.direct.as_ref().map(|entity|entity.uuid),
            location:self.position.map(|position|Location{world,position,rotation:[0.;2]}),
            block:block.map(|pos|(world,pos)),
        }
    }
}

impl Game{
    pub(in crate::game) fn queue_death(&mut self,death:PendingDeath){
        self.pending_deaths.push_back(death);
        if self.plugins.is_some(){self.with_plugins(|plugins,game|game.plugin_deaths(plugins));}
    }

    pub(in crate::game) fn plugin_deaths(&mut self,vm:&mut calcite_plugins::Plugins){
        let mut handled=std::collections::HashSet::new();
        while let Some(death)=self.pending_deaths.pop_front(){
            let (id,source,full)=match death{
                PendingDeath::Player(id,source,full)=>(id,source,full),
                PendingDeath::Mob(level,id,source,sound)=>{
                    if let Some(entity)=self.entities[level].get(id){
                        let notify=handled.insert(entity.uuid);
                        self.finish_mob_death(vm,level,id,&source,sound,notify);
                    }
                    continue;
                }
            };
            let Some(player)=self.player(id)else{continue};
            let uuid=player.uuid();
            let origin=source.plugin_origin(player.level_index(),None);
            let Some(mut death)=self.with_arena(id,&mut Vec::new(),|player,arena|player.pending_death(&source,full,arena)).flatten()else{continue};
            if handled.insert(uuid){vm.death_event(self,uuid,origin,&mut death);}
            self.player_suffers(id,|player,arena|player.finish_death(&source,full,Some(&death),arena));
        }
    }

    fn plugin_damage_source(&self,world:usize,origin:DamageOrigin)->Option<DamageSource>{
        let mut source=DamageSource::of(calcite_data::damage_type_id(origin.kind)?);
        source.causing=origin.causing.and_then(|uuid|self.culprit_of(world,uuid));
        source.direct=origin.direct.and_then(|uuid|self.culprit_of(world,uuid));
        source.position=origin.location.map(|location|location.position);
        Some(source)
    }

    fn review_hit(&mut self,player:ConnectionId,source:&DamageSource,amount:f32,style:HitStyle,block:Option<[i32;3]>)->Option<HitInput>{
        if !self.shared.combat_hooks.damage||self.plugins.is_none(){return Some(HitInput::Vanilla(amount));}
        let (target,origin,damage)=self.with_arena(player,&mut Vec::new(),|victim,arena|{
            (victim.uuid(),source.plugin_origin(victim.level_index(),block),victim.preview_hit(source,amount,arena))
        })?;
        let Some(damage)=damage else{return Some(HitInput::Cancelled)};
        let event=self.with_plugins(|vm,game|vm.damage_event(game,target,origin,damage,style));
        Some(match event{
            Change::Keep=>HitInput::Vanilla(amount),
            Change::Cancel=>HitInput::Cancelled,
            Change::Replace(damage)=>HitInput::Approved(Box::new(damage)),
        })
    }

    pub(in crate::game) fn apply_player_hit<T>(&mut self,player:ConnectionId,source:&DamageSource,amount:Option<f32>,style:HitStyle,
        block:Option<[i32;3]>,apply:impl FnOnce(&mut PlayListener,&mut Arena,HitInput)->T)->Option<T>{
        let input=match amount{Some(n)=>self.review_hit(player,source,n,style,block)?,None=>HitInput::Cancelled};
        self.player_suffers(player,|player,arena|apply(player,arena,input))
    }

    pub(in crate::game) fn hurt_player(&mut self,player:ConnectionId,source:&DamageSource,amount:f32)->Option<bool>{
        self.apply_player_hit(player,source,Some(amount),HitStyle::Normal,None,|player,arena,input|player.receive_hit(source,input,arena))
    }

    pub(in crate::game) fn entity_hit(&mut self,level:usize,id:i32,source:&DamageSource,amount:f32,style:HitStyle)->Option<f32>{
        if !self.shared.combat_hooks.damage||self.plugins.is_none(){return Some(amount);}
        let entity=self.entities[level].get(id)?;
        if entity.removed{return None;}
        let target=entity.uuid;
        let origin=source.plugin_origin(level,None);
        let damage=Damage::new(amount);
        match self.with_plugins(|vm,game|vm.damage_event(game,target,origin,damage,style)){
            Change::Keep=>Some(amount),
            Change::Cancel=>None,
            Change::Replace(revised)=>Some(revised.base()),
        }
    }
}

impl Combat for Game{
    fn health(&self,target:u128)->Option<calcite_plugins::Health>{
        match self.view(self.target_by_uuid(target)?)?{
            View::Player(player)=>Some(player.plugin_health()),
            View::Entity(_,entity)=>{
                let living=&mob::state(entity)?.living;
                Some(calcite_plugins::Health{current:mob::health(&entity.data),maximum:living.max_health(),absorption:living.absorption})
            }
        }
    }

    fn set_health(&mut self,target:u128,value:calcite_plugins::HealthChange)->bool{
        use calcite_plugins::{HealthChange,Players,PlayerUpdate};
        let Some(member)=self.target_by_uuid(target)else{return false;};
        let Target::Entity(level,id)=member else{
            return Players::update_player(self,target,match value{
                HealthChange::Current(n)=>PlayerUpdate::Health(n),
                HealthChange::Absorption(n)=>PlayerUpdate::Absorption(n),
            });
        };
        let Some(entity)=self.entities[level].get_mut(id)else{return false;};
        let crate::game::entities::Behavior::Mob(state)=&mut entity.behavior else{return false;};
        match value{
            HealthChange::Current(0.)=>{
                let source=DamageSource::of(calcite_data::damage_type_ids::GENERIC_KILL.get());
                return self.hurt_mob(level,id,&source,f32::MAX).is_some();
            }
            HealthChange::Current(n)=>mob::set_health(&mut entity.data,&state.living,n),
            HealthChange::Absorption(n)=>state.living.set_absorption(n),
        }
        true
    }

    fn preview_damage(&mut self,uuid:u128,origin:DamageOrigin,amount:f32)->Damage{
        let result=self.player_by_uuid(uuid).and_then(|id|{
            let source=self.plugin_damage_source(self.player(id)?.level_index(),origin)?;
            self.with_arena(id,&mut Vec::new(),|player,arena|player.preview_modifiers(&source,amount,arena))?
        });
        result.unwrap_or_else(||Damage::new(amount))
    }

    fn deal_damage(&mut self,uuid:u128,origin:DamageOrigin,damage:Damage)->bool{
        let Some(target)=self.target_by_uuid(uuid)else{return false};
        let Some(view)=self.view(target)else{return false;};
        let Some(source)=self.plugin_damage_source(view.level(),origin)else{return false};
        match target{
            Target::Player(id)=>self.player_suffers(id,|player,arena|{
                player.receive_hit(&source,HitInput::Approved(Box::new(damage)),arena)
            }).unwrap_or(false),
            Target::Entity(level,id)=>self.hurt_member(level,Member::Entity(id),&source,damage.base()),
        }
    }

    fn killer(&self,uuid:u128)->Option<u128>{
        match self.view(self.target_by_uuid(uuid)?)?{
            View::Player(player)=>player.player_killer(),
            View::Entity(_,entity)=>mob::state(entity)?.combat.kill_credit().filter(|credit|credit.player).map(|credit|credit.uuid),
        }
    }
}
