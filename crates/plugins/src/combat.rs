use crate::Location;

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct DamageOrigin{
    pub kind:&'static str,
    pub causing:Option<u128>,
    pub direct:Option<u128>,
    pub location:Option<Location>,
    pub block:Option<(usize,[i32;3])>,
}

impl DamageOrigin{
    pub fn of(kind:&'static str)->Self{
        Self{kind,causing:None,direct:None,location:None,block:None}
    }
}

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum HitStyle{
    #[default]
    Normal,
    Critical,
    Sweep,
    Poison,
}

#[repr(usize)]
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum DamageModifier{
    Base,
    InvulnerabilityReduction,
    Freezing,
    HardHat,
    Blocking,
    Armor,
    Resistance,
    Magic,
    Absorption,
}

const STEPS:usize=DamageModifier::Absorption as usize+1;

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Damage{
    pub(crate) values:[Option<f64>;STEPS],
    pub(crate) changed:u16,
}

impl Damage{
    pub fn new(base:f32)->Self{
        let mut values=[None;STEPS];
        values[0]=Some(f64::from(base));
        Self{values,changed:0}
    }

    pub fn base(&self)->f32{
        self.values[0].unwrap_or_default() as f32
    }

    pub fn total(&self)->f64{
        self.values.iter().flatten().sum()
    }

    pub fn step(&mut self,modifier:DamageModifier,before:f32,after:f32){
        self.values[modifier as usize]=Some(f64::from(after)-f64::from(before));
    }

    pub fn overrides(&self,modifier:DamageModifier)->bool{
        self.changed&(1<<modifier as usize)!=0
    }

    pub fn adjusted(&self,modifier:DamageModifier,before:f32,after:f32)->f32{
        if self.overrides(modifier){
            (f64::from(before)+self.values[modifier as usize].unwrap_or_default()).clamp(0.,f64::from(f32::MAX)) as f32
        }else{after}
    }

    pub(crate) fn change(&mut self,index:usize,value:f64){
        self.values[index]=Some(value);
        self.changed|=1<<index;
    }

    pub(crate) fn rescale(&mut self,old:&Self,new:&Self){
        self.values[0]=new.values[0];
        for index in 1..STEPS{
            if let (Some(before),Some(after),Some(current))=(old.values[index],new.values[index],self.values[index]){
                let revised=current+(after-before);
                self.values[index]=Some(if current>0.{revised.max(0.)}else{revised.min(0.)});
            }
        }
    }
}

#[derive(Clone,Copy,Debug)]
pub(crate) struct Hit{
    pub target:u128,
    pub source:DamageOrigin,
    pub damage:Damage,
    pub original:Damage,
}

#[derive(Clone,Copy)]
pub struct Health{
    pub current:f32,
    pub maximum:f32,
    pub absorption:f32,
}

#[derive(Clone,Copy)]
pub enum HealthChange{
    Current(f32),
    Absorption(f32),
}

pub trait Combat{
    fn health(&self,target:u128)->Option<Health>;
    fn set_health(&mut self,target:u128,value:HealthChange)->bool;
    fn preview_damage(&mut self,target:u128,source:DamageOrigin,amount:f32)->Damage;
    fn deal_damage(&mut self,target:u128,source:DamageOrigin,damage:Damage)->bool;
    fn killer(&self,target:u128)->Option<u128>;
}

#[derive(Clone,Copy,Default)]
pub struct CombatHooks{
    pub attack:bool,
    pub interact:bool,
    pub damage:bool,
    pub death:bool,
}


#[derive(Debug,Clone,Default,Copy)]
pub struct RespawnState{
    pub keep_inventory:bool,
    pub keep_level:bool,
    pub new_level:i32,
    pub new_total:i32,
    pub new_exp:i32,
}

pub struct PlayerDeath{
    pub show_message:bool,
    pub message:Option<crate::Message>,
    pub screen:Option<crate::Message>,
    pub retain:Vec<crate::Item>,
    pub respawn:RespawnState,
    pub drop_experience:bool,
}

pub struct Death{
    pub drops:Vec<crate::Item>,
    pub experience:i32,
    pub revive_health:f32,
    pub cancelled:bool,
    pub sound:Option<crate::Sound>,
    pub play_sound:bool,
    pub player:Option<PlayerDeath>,
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn recalculation_carries_explicit_adjustments_forward(){
        let mut before=Damage::new(10.);
        before.step(DamageModifier::Armor,10.,7.);
        before.step(DamageModifier::Absorption,7.,5.);
        let mut after=Damage::new(5.);
        after.step(DamageModifier::Armor,5.,3.);
        after.step(DamageModifier::Absorption,3.,1.);
        let mut hit=before;
        hit.change(DamageModifier::Armor as usize,-2.);
        hit.rescale(&before,&after);
        assert_eq!(hit.total(),2.);
        assert_eq!(hit.adjusted(DamageModifier::Armor,5.,3.),4.);
        assert_eq!(hit.adjusted(DamageModifier::Absorption,4.,2.),2.);
    }
}
