use calcite_plugins::{Death,Item,Plugins,Sound};
use crate::game::Game;
use crate::game::entities::{Effect,Entity,mob};
use crate::game::play::{DamageSource,body::Footstep};
use crate::game::sounds::SOUND_EVENTS;

fn death_sound((step,category):(Footstep,i32))->Option<Sound>{
    let name=match step.sound{
        calcite_data::SoundEvent::Registered(id)=>calcite_data::registry(SOUND_EVENTS)?.name_of(id as usize)?,
        calcite_data::SoundEvent::Direct(name,_)=>name,
    };
    Some(Sound{name:name.into(),source:category,volume:step.volume,pitch:step.pitch,seed:None})
}

fn stack(effect:&Effect)->Option<&calcite_items::ItemStack>{
    match effect{
        Effect::Drop(item)|Effect::DropLasting(item)|Effect::DropAt(item,_)|Effect::Loose(item,_)|Effect::StruckDrop(item,_)=>Some(item),
        _=>None
    }
}

impl Game{
    fn resolve_mob_drops(&mut self,level:usize,id:i32,plan:&mut mob::DeathPlan,death:&mut Death)->Vec<Effect>{
        let mut drops=Vec::new();
        let mut push=|effect:Effect|{
            if let Some(item)=stack(&effect).and_then(Item::from_stack){death.drops.push(item);}
            drops.push(effect);
        };
        for effect in std::mem::take(&mut plan.effects){
            match effect{
                Effect::Loot(mut loot)=>{
                    self.complete_own_facts(level,id,&mut loot.this);
                    let stacks=match self.roll_death_loot(level,&loot){
                        Ok(items)=>items,
                        Err(error) if self.loot_trap.armed=>{
                            self.loot_trap.thrown=Some(error);
                            break;
                        }
                        Err(error)=>crate::uncaught::uncaught(Err(error))
                    };
                    for item in stacks{push(Effect::Drop(item));}
                }
                Effect::Experience(_,amount)=>death.experience=death.experience.saturating_add(amount),
                drop if stack(&drop).is_some()=>push(drop),
                other=>plan.effects.push(other),
            }
        }
        drops
    }

    pub(super) fn finish_mob_death(&mut self,vm:&mut Plugins,level:usize,id:i32,source:&DamageSource,voice:Option<(Footstep,i32)>,notify:bool){
        let Some(entity)=self.entities[level].get_mut(id)else{return;};
        let place=mob::Place{world:&self.shared.world,level,store:None};
        let Some(mut plan)=mob::DeathPlan::prepare(entity,source,&place)else{return;};
        let uuid=entity.uuid;
        let Some(state)=mob::state(entity)else{return;};
        let mut death=Death{
            revive_health:state.living.max_health(),player:None,cancelled:false,
            experience:0,drops:Vec::new(),play_sound:voice.is_some(),sound:voice.and_then(death_sound),
        };
        let drops=self.resolve_mob_drops(level,id,&mut plan,&mut death);
        let original=death.drops.clone();
        if notify{vm.death_event(self,uuid,source.plugin_origin(level,None),&mut death);}
        let Some(entity)=self.entities[level].get_mut(id).filter(|e|e.uuid==uuid&&!e.removed)else{return;};
        if death.cancelled{
            let Entity{data,behavior,..}=entity;
            if let crate::game::entities::Behavior::Mob(state)=behavior{
                mob::set_health(data,&state.living,death.revive_health);
            }
            return;
        }
        let position=entity.body.position;
        if original==death.drops{
            plan.effects.extend(drops);
        }else{
            plan.effects.extend(death.drops.iter().filter_map(Item::stack).map(Effect::Drop));
        }
        if death.experience>0{plan.effects.push(Effect::Experience((position,[0.;3]),death.experience));}
        let mut effects=Vec::new();
        if death.play_sound&&let Some(sound)=death.sound&&let Some(id)=calcite_data::entry_id(SOUND_EVENTS,&sound.name){
            effects.push(Effect::Sound(Footstep{sound:id.into(),volume:sound.volume,pitch:sound.pitch,position},sound.source));
        }
        let place=mob::Place{world:&self.shared.world,level,store:None};
        plan.finish(entity,source,&place,&mut effects);
        self.apply_entity_effects(level,id,position,effects);
    }
}
