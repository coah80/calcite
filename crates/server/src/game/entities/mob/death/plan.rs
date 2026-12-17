use calcite_items::{EquipmentSlot,ItemStack};
use calcite_nbt::Tag;
use super::{DamageSource,Effect,Entity,LOOT_TABLE,MobKind,Place,death_event,drop_all_death_loot,finish_death,mob_mut};
use super::super::{equine::chest,hostile,nether::Nether,simple_container::SimpleContainer,state};

enum Storage{
    None,
    Allay(Option<ItemStack>),
    Piglin(SimpleContainer),
    Chest(bool),
}

pub struct DeathPlan{
    pub effects:Vec<Effect>,
    inventory:Storage,
    table:Option<Tag>,
    equipment:Vec<(EquipmentSlot,Option<ItemStack>)>,
    consumed:bool,
}

impl DeathPlan{
    pub fn prepare(entity:&mut Entity,source:&DamageSource,place:&Place)->Option<Self>{
        let mob=state(entity)?;
        if mob.combat.dead||entity.removed||super::super::health(&entity.data)>0.{return None;}
        let inventory=match &mob.kind{
            MobKind::Allay(allay)=>Storage::Allay(allay.inventory.clone()),
            MobKind::Nether(Nether::Piglin(piglin))=>Storage::Piglin(piglin.inventory.clone()),
            MobKind::Equine(equine) if equine.breed.carries_chests()=>Storage::Chest(chest::has_chest(&entity.data)),
            _=>Storage::None,
        };
        let equipment=EquipmentSlot::VALUES.into_iter().filter_map(|slot|{
            Some((slot,Some(mob.equipment.get(slot)?.clone())))
        }).collect();
        let mut plan=Self{
            effects:Vec::new(),equipment,inventory,
            table:mob.living.kept.get(LOOT_TABLE).map(Tag::copy),
            consumed:mob.living.experience_consumed,
        };
        let (event,consumed)=death_event(entity,Some(source),place);
        plan.effects.push(event);
        drop_all_death_loot(entity,source,place,consumed,&mut plan.effects);
        plan.exchange(entity);
        plan.equipment.retain(|(_,stack)|stack.is_none());
        Some(plan)
    }

    fn exchange(&mut self,entity:&mut Entity){
        let mob=mob_mut(&mut entity.behavior);
        std::mem::swap(&mut mob.living.experience_consumed,&mut self.consumed);
        let table=mob.living.kept.remove(LOOT_TABLE);
        if let Some(value)=self.table.take(){mob.living.kept.insert(LOOT_TABLE.into(),value);}
        self.table=table;
        for (slot,stack) in &mut self.equipment{*stack=mob.equipment.set(*slot,stack.take());}
        if !self.equipment.is_empty(){hostile::reassess_weapon_goal(mob);}
        match (&mut self.inventory,&mut mob.kind){
            (Storage::Allay(saved),MobKind::Allay(allay))=>std::mem::swap(saved,&mut allay.inventory),
            (Storage::Piglin(saved),MobKind::Nether(Nether::Piglin(piglin)))=>std::mem::swap(saved,&mut piglin.inventory),
            (Storage::Chest(saved),MobKind::Equine(_))=>{
                let current=chest::has_chest(&entity.data);
                if *saved!=current{chest::set_chest(&mut entity.data,*saved);}
                *saved=current;
            }
            _=>{}
        }
    }

    pub(super) fn apply(mut self,entity:&mut Entity,effects:&mut Vec<Effect>){
        self.exchange(entity);
        effects.extend(self.effects);
    }

    pub fn finish(self,entity:&mut Entity,source:&DamageSource,place:&Place,effects:&mut Vec<Effect>){
        finish_death(entity,source,place,effects,Some(self));
    }
}
