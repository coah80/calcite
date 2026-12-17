use crate::GameRule;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const RULE:&str="org/bukkit/GameRule";
pub(super) const RULES:&str="org/bukkit/GameRules";

#[derive(Clone,Copy)]
enum Conversion{Identity,Inverted,Fire,Unbounded}

const ALIASES:&[(&str,&str,Conversion)]=&[
    ("announce_advancements","show_advancement_messages",Conversion::Identity),
    ("command_blocks_enabled","command_blocks_work",Conversion::Identity),
    ("command_modification_block_limit","max_block_modifications",Conversion::Identity),
    ("disable_elytra_movement_check","elytra_movement_check",Conversion::Inverted),
    ("disable_player_movement_check","player_movement_check",Conversion::Inverted),
    ("disable_raids","raids",Conversion::Inverted),
    ("do_daylight_cycle","advance_time",Conversion::Identity),
    ("do_entity_drops","entity_drops",Conversion::Identity),
    ("do_immediate_respawn","immediate_respawn",Conversion::Identity),
    ("do_insomnia","spawn_phantoms",Conversion::Identity),
    ("do_limited_crafting","limited_crafting",Conversion::Identity),
    ("do_mob_loot","mob_drops",Conversion::Identity),
    ("do_mob_spawning","spawn_mobs",Conversion::Identity),
    ("do_patrol_spawning","spawn_patrols",Conversion::Identity),
    ("do_tile_drops","block_drops",Conversion::Identity),
    ("do_trader_spawning","spawn_wandering_traders",Conversion::Identity),
    ("do_vines_spread","spread_vines",Conversion::Identity),
    ("do_warden_spawning","spawn_wardens",Conversion::Identity),
    ("do_weather_cycle","advance_weather",Conversion::Identity),
    ("max_command_chain_length","max_command_sequence_length",Conversion::Identity),
    ("max_command_fork_count","max_command_forks",Conversion::Identity),
    ("minecart_max_speed","max_minecart_speed",Conversion::Identity),
    ("natural_regeneration","natural_health_regeneration",Conversion::Identity),
    ("snow_accumulation_height","max_snow_accumulation_height",Conversion::Identity),
    ("spawn_radius","respawn_radius",Conversion::Identity),
    ("spawner_blocks_enabled","spawner_blocks_work",Conversion::Identity),
    ("do_fire_tick","fire_spread_radius_around_player",Conversion::Fire),
    ("allow_fire_ticks_away_from_player","fire_spread_radius_around_player",Conversion::Unbounded),
];

struct Rule {
    api_name:&'static str,
    rule:GameRule,
    conversion:Conversion,
}

impl Rule{
    fn lookup(rules:&[GameRule],input:&str)->Option<Self>{
        let name=input.strip_prefix("minecraft:").unwrap_or(input);
        let matches=|key:&str|key.eq_ignore_ascii_case(name)||!name.contains('_')&&key.replace('_',"").eq_ignore_ascii_case(name);
        if let Some(&rule)=rules.iter().find(|r|matches(r.name)){
            return Some(Self{api_name:rule.name,rule,conversion:Conversion::Identity});
        }
        let &(legacy,key,conversion)=ALIASES.iter().find(|(name,_,_)|matches(name))?;
        let &rule=rules.iter().find(|r|r.name==key)?;
        Some(Self{api_name:legacy,rule,conversion})
    }

    fn boolean(&self)->bool{self.rule.boolean||!matches!(self.conversion,Conversion::Identity)}
    fn class(&self)->&'static str{if self.boolean(){"java/lang/Boolean"}else{"java/lang/Integer"}}

    fn value(&self,default:bool)->i32{
        let value=if default{self.rule.default}else{self.rule.current};
        match self.conversion{
            Conversion::Identity=>value,
            Conversion::Inverted=>i32::from(value==0),
            Conversion::Fire=>i32::from(value!=0),
            Conversion::Unbounded=>i32::from(value==-1),
        }
    }

    fn setting(&self,value:i32)->i32{
        match self.conversion{
            Conversion::Identity=>value,
            Conversion::Inverted=>i32::from(value==0),
            Conversion::Fire=>if value==0{0}else if self.rule.current==0{self.rule.default}else{self.rule.current},
            Conversion::Unbounded=>if value!=0{-1}else if self.rule.current==-1{self.rule.default}else{self.rule.current},
        }
    }
}

impl Execution<'_>{
    pub(super) fn rule_features(&self,value:Value)->Result<&'static [&'static str]>{
        let Some(entry)=Rule::lookup(&self.server()?.game_rules(),self.text(value)?) else{return Ok(&[]);};
        Ok(calcite_data::game_rules().iter().find(|r|r.name==entry.rule.name).map_or(&[],|r|r.features))
    }

    pub(super) fn rule_constant(&mut self,field:&str)->Result<Value>{
        let rule=Rule::lookup(&self.server()?.game_rules(),field)
            .ok_or_else(||Fault::new("java/lang/NoSuchFieldError",field))?;
        self.named(RULE,rule.api_name)
    }

    pub(super) fn rule_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let rules=self.server()?.game_rules();
        if matches!(m.name,"values"|"getGameRules"){
            let items=rules.into_iter().map(|rule|{
                if m.name=="values"{self.named(RULE,rule.name)}else{self.string(rule.name)}
            }).collect::<Result<_>>()?;
            return self.allocate(m.result(),Data::Values(items)).map(Some)
        }
        let input=if m.class==RULE&&this!=Value::Null{this}else{first()?};
        let Some(entry)=Rule::lookup(&rules,self.text(input)?) else{
            return Ok(Some(if m.result()=="Z"{false.into()}else{Value::Null}));
        };
        let value=match m.name{
            "getByName"=>self.named(RULE,entry.api_name)?,
            "getType"=>self.vm.heap.class_object(0,entry.class())?,
            "getName"=>self.string(entry.api_name)?,
            "getKey"|"key"=>self.key(entry.rule.name)?,
            "isGameRule"=>true.into(),
            "getGameRuleDefault"=>self.boxed(entry.class(),Value::Int(entry.value(true)))?,
            "getGameRuleValue" if m.result()=="Ljava/lang/String;"=>{
                let n=entry.value(false);
                self.string(if entry.boolean(){(n!=0).to_string()}else{n.to_string()})?
            }
            "getGameRuleValue"=>self.boxed(entry.class(),Value::Int(entry.value(false)))?,
            "setGameRule"|"setGameRuleValue"=>{
                let input=arg(args,1)?;
                let n=if m.name=="setGameRuleValue"{
                    let text=self.text(input)?;
                    if entry.boolean(){
                        if text.eq_ignore_ascii_case("true"){1}else if text.eq_ignore_ascii_case("false"){0}else{return Ok(Some(false.into()));}
                    }else if let Ok(value)=text.parse::<i32>(){value}else{return Ok(Some(false.into()));}
                }else{
                    if self.vm.heap.class(input)?!=entry.class(){return Err(Fault::new("java/lang/IllegalArgumentException","wrong game rule type"));}
                    self.field(input,"value").int()?
                };
                self.server_mut()?.change_rule(entry.rule.name,entry.setting(n)).into()
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn rule_aliases_apply_to_the_original_value(){
        let rules=[
            GameRule{name:"advance_time",boolean:true,default:1,current:0},
            GameRule{name:"raids",boolean:true,default:1,current:0},
            GameRule{name:"fire_spread_radius_around_player",boolean:false,default:128,current:0},
        ];
        let time=Rule::lookup(&rules,"doDaylightCycle").unwrap();
        assert_eq!(time.rule.name,"advance_time");
        assert_eq!(time.value(false),0);
        let raids=Rule::lookup(&rules,"DISABLE_RAIDS").unwrap();
        assert_eq!((raids.value(true),raids.value(false),raids.setting(0)),(0,1,1));
        let fire=Rule::lookup(&rules,"doFireTick").unwrap();
        assert!(fire.boolean());
        assert_eq!((fire.value(false),fire.setting(1)),(0,128));
        assert_eq!(Rule::lookup(&rules,"minecraft:fire_spread_radius_around_player").unwrap().value(true),128);
    }
}
