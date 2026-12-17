mod builder;

use calcite_nbt::{Compound,Tag};
use crate::api::{PLAYER,worlds::WORLD,location::illegal,registry::particle_data,block_data::BLOCK_DATA,inventory::STACK,color::COLOR};
use crate::java::arg;
use crate::vm::{Execution,Member,Result,Value};

const DUST:&str="org/bukkit/Particle$DustOptions";
const TRANSITION:&str="org/bukkit/Particle$DustTransition";
const TRAIL:&str="org/bukkit/Particle$Trail";
const SPELL:&str="org/bukkit/Particle$Spell";

const PARTICLE:&str="org/bukkit/Particle";
const CRAFT:&str="org/bukkit/craftbukkit/CraftParticle";
const OPTIONS:&str="net/minecraft/core/particles/ParticleOptions";
const TYPE:&str="net/minecraft/core/particles/ParticleType";
const RANDOMIZATION:&str="org/bukkit/Particle$RandomizationType";
const BUILDER:&str="com/destroystokyo/paper/ParticleBuilder";

struct Emission{
    particle:Value,
    receivers:Value,
    source:Value,
    position:[f64;3],
    count:i32,
    spread:[f32;3],
    speed:[f32;3],
    data:Value,
    force:bool,
    randomization:i32,
}

pub(in crate::api) fn native(class:&str)->bool{
    matches!(class,DUST|TRANSITION|TRAIL|SPELL|BUILDER|CRAFT|OPTIONS|TYPE)
}

impl Execution<'_>{
    fn native_particle_type(&mut self,particle:Value)->Result<Value>{
        let name=self.text(particle)?.to_owned();
        let ty=self.named(TYPE,&name)?;
        self.put(ty,"particle",particle)?;
        Ok(ty)
    }

    fn particle_option(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        match (m.class,m.name){
            (CRAFT,"minecraftToBukkit")=>return Ok(Some(self.field(arg(args,0)?,"particle"))),
            (CRAFT,"bukkitToMinecraft")=>return self.native_particle_type(arg(args,0)?).map(Some),
            (OPTIONS,"getType")=>return self.native_particle_type(self.field(this,"particle")).map(Some),
            (CRAFT,"createParticleParam")=>{
                let particle=arg(args,0)?;
                let data=arg(args,1)?;
                let options=self.particle_options(self.text(particle)?,data)?;
                let tag=self.native_tag(&Tag::Compound(options))?;
                let result=self.new_object(OPTIONS)?;
                self.put(result,"particle",particle)?;
                self.put(result,"options",tag)?;
                return Ok(Some(result));
            }
            _=>{}
        }
        let keys:&[&str]=match m.class{
            DUST=>&["color","size"],
            TRANSITION=>&["color","to","size"],
            TRAIL=>&["target","color","duration"],
            SPELL=>&["color","power"],
            _=>return Ok(None),
        };
        let value=match m.name{
            "<init>"=>{
                for (i,&key) in keys.iter().enumerate(){self.put(this,key,arg(args,i)?)?;}
                Value::Null
            }
            "getColor"=>self.field(this,"color"),
            "getSize"=>self.field(this,"size"),
            "getToColor"=>self.field(this,"to"),
            "getPower"=>self.field(this,"power"),
            "getTarget"=>self.field(this,"target"),
            "getDuration"=>self.field(this,"duration"),
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    fn particle_options(&self,name:&str,data:Value)->Result<Compound>{
        let mut options=Compound::new();
        let mut insert=|k:&str,v:Tag|{options.insert(k.to_owned(),v);};
        let color=|v|self.field(v,"value").int().map(Tag::Int);
        let invalid=||illegal(format!("invalid data for particle {name}"));
        let expected=particle_data(name);
        if data==Value::Null&&expected!="java/lang/Void"{return Err(invalid());}
        match expected{
            BLOCK_DATA=>{
                let state=calcite_data::BlockState::from_id(self.state_id(data)?).ok_or_else(invalid)?;
                let mut map=Compound::new();
                map.insert("id".into(),Tag::String(state.block().name().into()));
                let mut properties=Compound::new();
                for prop in state.block().properties(){
                    if let Some(index)=state.value(prop){
                        properties.insert(prop.name().into(),Tag::String(prop.values()[index].into()));
                    }
                }
                map.insert("properties".into(),Tag::Compound(properties));
                insert("block_state",Tag::Compound(map));
            }
            COLOR=>insert("color",color(data)?),
            STACK=>insert("item",self.item_data(data)?.stack().ok_or_else(invalid)?.encode_template()),
            DUST|TRANSITION=>{
                let key=if expected==DUST{"color"}else{"from_color"};
                insert(key,color(self.field(data,"color"))?);
                insert("scale",Tag::Float(self.field(data,"size").float()?));
                if expected==TRANSITION{insert("to_color",color(self.field(data,"to"))?);}
            }
            TRAIL=>{
                let position=self.coordinates(self.field(data,"target"))?;
                insert("target",Tag::List(position.map(Tag::Double).to_vec()));
                insert("color",color(self.field(data,"color"))?);
                insert("duration",Tag::Int(self.field(data,"duration").int()?));
            }
            SPELL=>{
                insert("color",color(self.field(data,"color"))?);
                insert("power",Tag::Float(self.field(data,"power").float()?));
            }
            "java/lang/Float"=>insert(if name=="SCULK_CHARGE"{"roll"}else{"power"},Tag::Float(self.field(data,"value").float()?)),
            "java/lang/Integer"=>insert("delay",Tag::Int(self.field(data,"value").int()?)),
            "java/lang/Void"=>{}
            _=>return Err(invalid()),
        }
        Ok(options)
    }


    fn encode_particles(&self,particle:Value,options:Compound,position:[f64;3],spread:[f32;3],speed:[f32;3])->Result<Vec<u8>>{
        let ty=self.field(particle,"ordinal").int()?;
        if (self.vm.environment.registry)("minecraft:particle_type").get(ty as usize).is_none(){return Err(illegal("unknown particle"));}
        if !position.into_iter().all(f64::is_finite)||!spread.into_iter().chain(speed).all(f32::is_finite){return Err(illegal("non-finite particle coordinates"));}
        let tag=Tag::Compound(options);
        let options=calcite_items::decode_particle(&calcite_items::Stored,ty as u32,&tag).into_result().map_err(|e|illegal(e.to_string()))?;
        let mut encoded=Vec::new();
        calcite_items::write_particle(ty as u32,&options,&mut encoded);
        Ok(encoded)
    }

    pub(in crate::api) fn send_level_particles(&mut self,level:Value,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        let index=usize::from(m.descriptor.starts_with("(Lnet/minecraft/server/level/ServerPlayer;"));
        if args.len()!=index+11 || !m.descriptor.contains("ParticleOptions;ZZDDDIDDDD)"){return Ok(None);}
        let viewer=if index==1{Some(self.id(args[0])?)}else{None};
        let args=&args[index..];
        let particle=self.field(args[0],"particle");
        let options=self.native_compound(self.field(args[0],"options"))?;
        let position=[args[3].double()?,args[4].double()?,args[5].double()?];
        let spread=[args[7].double()? as f32,args[8].double()? as f32,args[9].double()? as f32];
        let speed=[args[10].double()? as f32;3];
        let encoded=self.encode_particles(particle,options,position,spread,speed)?;
        let packet=calcite_protocol::play::Particles{
            position,particle:&encoded,spread,speed,count:args[6].int()?,randomization:0,
            override_limiter:args[1].truth(),always_show:args[2].truth(),
        };
        let reached=self.server()?.level_particles(viewer,self.level_index(level)?,&packet);
        Ok(Some(Value::Int(reached)))
    }

    fn emit_particles(&mut self,world:usize,viewer:Option<u128>,emission:Emission)->Result<()>{
        let Emission{particle,receivers,source,position,count,spread,speed,data,force,randomization}=emission;
        let options=self.particle_options(self.text(particle)?,data)?;
        let encoded=self.encode_particles(particle,options,position,spread,speed)?;
        let packet=calcite_protocol::play::Particles{
            position,particle:&encoded,spread,speed,count,randomization,override_limiter:force,always_show:false
        };
        if viewer.is_some()||receivers==Value::Null&&source==Value::Null{
            self.server()?.particles(viewer,world,&packet);
            return Ok(());
        }
        let targets=if receivers==Value::Null{self.server()?.online()}else{
            self.iterable_items(receivers)?.into_iter().map(|p|self.id(p)).collect::<Result<Vec<_>>>()?
        };
        let source=if source==Value::Null{None}else{Some(self.id(source)?)};
        let game=self.server()?;
        for id in targets{
            if source.is_some_and(|origin|!game.can_see(id,origin)){continue;}
            if game.location(id).is_some_and(|at|at.world==world){
                game.particles(Some(id),world,&packet);
            }
        }
        Ok(())
    }

    pub(in crate::api) fn particles_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if m.class==BUILDER{return self.particle_builder_api(m,this,args);}
        if native(m.class){return self.particle_option(m,this,args);}
        let (viewer,world)=match self.vm.heap.class(this)?{
            WORLD=>(None,self.level_index(this)?),
            PLAYER=>{
                let id=self.id(this)?;
                (Some(id),self.server()?.location(id).ok_or_else(||illegal("player offline"))?.world)
            }
            _=>return Ok(None),
        };
        let particle=arg(args,0)?;
        let (receivers,source,i)=if m.descriptor.contains("Ljava/util/List;"){
            (arg(args,1)?,arg(args,2)?,3)
        }else{(Value::Null,Value::Null,1)};
        let (position,i)=if m.descriptor.contains("Lorg/bukkit/Location;"){
            (self.coordinates(arg(args,i)?)?,i+1)
        }else{
            ([arg(args,i)?.double()?,arg(args,i+1)?.double()?,arg(args,i+2)?.double()?],i+3)
        };
        let count=arg(args,i)?.int()?;
        let mut data=Value::Null;
        let mut force=false;
        let mut randomization=0;
        let mut parameters=[0f32,0.,0.,1.,1.,1.];
        let mut doubles=0;
        for &v in &args[i+1..]{
            match v{
                Value::Double(n)=>{
                    *parameters.get_mut(doubles).ok_or_else(||illegal("invalid particle offsets"))?=n as f32;
                    doubles+=1;
                }
                Value::Int(n)=>force=n!=0,
                Value::Ref(_) if self.vm.heap.class(v)?==RANDOMIZATION=>randomization=self.field(v,"ordinal").int()?,
                _=>data=v,
            }
        }
        let [x,y,z,sx,sy,sz]=parameters;
        let speed=if doubles<=4{[sx;3]}else{[sx,sy,sz]};
        self.emit_particles(world,viewer,Emission{particle,receivers,source,position,count,spread:[x,y,z],speed,data,force,randomization})?;
        Ok(Some(Value::Null))
    }
}
