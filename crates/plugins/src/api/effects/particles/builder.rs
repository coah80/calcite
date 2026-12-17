use super::{BUILDER,COLOR,DUST,Emission,PARTICLE,RANDOMIZATION,SPELL,TRANSITION,particle_data};
use crate::{Location,Sender};
use crate::api::{color,location::{LOCATION,illegal}};
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

const SPEED:[&str;3]=["speedX","speedY","speedZ"];
const SPREAD:[&str;3]=["offsetX","offsetY","offsetZ"];

impl Execution<'_>{
    fn init_particle_builder(&mut self,builder:Value,particle:Value)->Result<()>{
        if self.vm.heap.class(particle)?!=PARTICLE{return Err(illegal("invalid particle"));}
        self.put(builder,"particle",particle)?;
        self.put(builder,"count",Value::Int(1))?;
        self.put(builder,"force",true.into())?;
        for key in SPEED{self.put(builder,key,Value::Double(1.))?;}
        for key in SPREAD{self.put(builder,key,Value::Double(0.))?;}
        let default=self.enum_value(RANDOMIZATION,"DEFAULT")?;
        self.put(builder,"randomizationType",default)
    }

    pub(in crate::api) fn particle_builder(&mut self,particle:Value)->Result<Value>{
        let builder=self.new_object(BUILDER)?;
        self.init_particle_builder(builder,particle)?;
        Ok(builder)
    }

    fn particle_location(&mut self,builder:Value)->Result<Location>{
        let location=self.field(builder,"location");
        if location==Value::Null{return Err(Fault::new("java/lang/IllegalStateException","particle location is required"));}
        self.location(location)
    }

    fn particle_receivers(&mut self,builder:Value,descriptor:&str,args:&[Value])->Result<Value>{
        let first=arg(args,0)?;
        if first==Value::Null{return Ok(Value::Null);}
        if !matches!(first,Value::Int(_)){
            let items=self.iterable_items(first)?;
            return self.list(items);
        }
        let origin=self.particle_location(builder)?;
        let by_distance=descriptor.contains("Z)");
        let axes=args.len()-usize::from(by_distance);
        let radial=by_distance&&args[axes].truth();
        let x=first.int()? as f64;
        let y=if axes>1{args[1].int()? as f64}else{x};
        let z=if axes>2{args[2].int()? as f64}else{x};
        let mut players=Vec::new();
        for id in self.server()?.online(){
            let Some(at)=self.server()?.location(id)else{continue};
            if at.world!=origin.world{continue;}
            let [dx,dy,dz]:[f64;3]=std::array::from_fn(|i|(at.position[i]-origin.position[i]).abs());
            if dx>x||dy>y||dz>z{continue;}
            if radial&&dx*dx+dz*dz+if axes==1{dy*dy}else{0.}>x*x{continue;}
            players.push(self.sender(Sender::Player(id))?);
        }
        self.list(players)
    }

    fn particle_color(&mut self,args:&[Value])->Result<Value>{
        if let [value@Value::Ref(_)]=args&&self.vm.heap.class(*value)?==COLOR{return Ok(*value);}
        let constructor=if matches!(args,[Value::Int(n)] if *n as u32>=1<<24)||args.len()==4{"fromARGB"}else{"fromRGB"};
        self.color(color::decode(constructor,args)?)
    }

    fn colored_particle(&mut self,builder:Value,transition:bool,args:&[Value])->Result<Value>{
        let kind=particle_data(self.text(self.field(builder,"particle"))?);
        let (components,scale)=match args{
            [components @ ..,Value::Float(value)]=>(components,Some(*value)),
            _=>(args,None),
        };
        if transition!=(kind==TRANSITION)||!matches!(kind,TRANSITION|COLOR|DUST|SPELL){
            return Err(illegal("particle does not support the requested color type"));
        }
        if kind==COLOR{
            if scale.is_some(){return Err(illegal("particle has no color size or power"));}
            return self.particle_color(components);
        }
        let data=self.new_object(kind)?;
        if transition{
            let (from,to)=components.split_at(components.len()/2);
            let from=self.particle_color(from)?;
            let to=self.particle_color(to)?;
            self.put(data,"color",from)?;
            self.put(data,"to",to)?;
        }else{
            let value=self.particle_color(components)?;
            self.put(data,"color",value)?;
        }
        self.put(data,if kind==SPELL{"power"}else{"size"},Value::Float(scale.unwrap_or(1.)))?;
        Ok(data)
    }

    fn spawn_built_particle(&mut self,builder:Value)->Result<()>{
        let origin=self.particle_location(builder)?;
        let get=|key|self.field(builder,key);
        let vector=|keys:[&'static str;3]|->Result<[f32;3]>{
            let [x,y,z]=keys.map(|key|get(key).double());
            Ok([x? as f32,y? as f32,z? as f32])
        };
        let emission=Emission{
            particle:get("particle"),
            receivers:get("receivers"),
            source:get("source"),
            position:origin.position,
            count:get("count").int()?,
            spread:vector(SPREAD)?,
            speed:vector(SPEED)?,
            data:get("data"),
            force:get("force").truth(),
            randomization:self.field(get("randomizationType"),"ordinal").int()?,
        };
        self.emit_particles(origin.world,None,emission)
    }

    pub(super) fn particle_builder_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        match m.name{
            "<init>"=>{
                self.init_particle_builder(this,arg(args,0)?)?;
                return Ok(Some(Value::Null));
            }
            "clone"=>{
                let copy=self.copy_object(this,BUILDER)?;
                for key in ["location","receivers"]{
                    let original=self.field(this,key);
                    if original==Value::Null{continue;}
                    let value=if key=="location"{self.copy_object(original,LOCATION)?}else{
                        let receivers=self.iterable_items(original)?;
                        self.list(receivers)?
                    };
                    self.put(copy,key,value)?;
                }
                return Ok(Some(copy));
            }
            "spawn"=>self.spawn_built_particle(this)?,
            "allPlayers"=>self.put(this,"receivers",Value::Null)?,
            "hasReceivers"=>{
                let receivers=self.field(this,"receivers");
                let any=if receivers==Value::Null{
                    let world=self.particle_location(this)?.world;
                    let game=self.server()?;
                    game.online().into_iter().any(|id|game.location(id).is_some_and(|l|l.world==world))
                }else{!self.iterable_items(receivers)?.is_empty()};
                return Ok(Some(any.into()));
            }
            "particle"|"location"|"receivers"|"source"|"count"|"data"|"force"|"randomizationType"|
            "speedX"|"speedY"|"speedZ"|"offsetX"|"offsetY"|"offsetZ"|"extra" if args.is_empty()=>{
                return Ok(Some(self.field(this,if m.name=="extra"{"speedX"}else{m.name})));
            }
            "particle"|"source"|"count"|"data"|"force"|"randomizationType"=>self.put(this,m.name,arg(args,0)?)?,
            "location"=>{
                let location=match args{
                    [world,x,y,z]=>self.location_object(Location{
                        world:self.level_index(*world)?,
                        position:[x.double()?,y.double()?,z.double()?],
                        rotation:[0.;2],
                    },None)?,
                    [location]=>*location,
                    _=>return Err(illegal("invalid particle location")),
                };
                self.put(this,"location",location)?;
            }
            "receivers"=>{
                let receivers=self.particle_receivers(this,m.descriptor,args)?;
                self.put(this,"receivers",receivers)?;
            }
            "speed"|"offset"|"extra"=>{
                let fields=if m.name=="offset"{SPREAD}else{SPEED};
                for (index,key) in fields.into_iter().enumerate(){self.put(this,key,arg(args,if args.len()==1{0}else{index})?)?;}
            }
            "color"|"colorTransition"=>{
                let data=self.colored_particle(this,m.name=="colorTransition",args)?;
                self.put(this,"data",data)?;
            }
            _=>return Ok(None),
        }
        Ok(Some(this))
    }
}
