use calcite_data::Direction;
use crate::{ClipBlock,ClipFluid,Location,java::arg};
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use super::location::{LOCATION,illegal};
use super::worlds::FACE;

pub(super) const ITERATOR:&str="org/bukkit/util/BlockIterator";
const MAX_DISTANCE:f64=4096.;

const RESULT:&str="org/bukkit/util/RayTraceResult";
const BLOCK_INFO:&str="com/destroystokyo/paper/block/TargetBlockInfo";
const ENTITY_INFO:&str="com/destroystokyo/paper/entity/TargetEntityInfo";

pub(super) fn native(class:&str)->bool{matches!(class,ITERATOR|RESULT|BLOCK_INFO|ENTITY_INFO)}

pub(super) fn applies(m:Member<'_>)->bool{
    native(m.class)||matches!(m.name,"getFacing"|"getTargetBlock"|"getLineOfSight"|"getLastTwoTargetBlocks"|
        "getTargetBlockExact"|"getTargetBlockFace"|"getTargetBlockInfo"|"rayTraceBlocks"|"rayTraceEntities"|
        "getTargetEntity"|"getTargetEntityInfo"|"rayTrace"|"hasLineOfSight")
}

fn squared(a:[f64;3],b:[f64;3])->f64{
    a.into_iter().zip(b).map(|(a,b)|(a-b)*(a-b)).sum()
}

#[derive(Clone,Copy)]
struct Hit{
    point:[f64;3],
    face:Option<Direction>,
    entity:Option<u128>,
    block:Option<[i32;3]>,
}

struct Ray{
    level:usize,
    from:[f64;3],
    to:[f64;3],
    source:Option<u128>,
}

impl Ray{
    fn hit_box(&self,bounds:crate::Aabb)->Option<Hit>{
        let (point,face)=if bounds.contains(self.from){
            (self.from,None)
        }else{
            let (at,face)=bounds.clip_face(self.from,self.to)?;
            (at,Some(face))
        };
        Some(Hit{point,face,block:None,entity:None})
    }
}

fn endpoint(start:[f64;3],direction:[f64;3],distance:f64)->Result<[f64;3]>{
    if !distance.is_finite()||!(0.0..=MAX_DISTANCE).contains(&distance)||!start.iter().all(|axis|axis.is_finite()&&axis.abs()<=30_000_000.){
        return Err(illegal("ray is outside the supported world or distance"));
    }
    let length=direction[0].hypot(direction[1]).hypot(direction[2]);
    if !length.is_finite()||length==0.{return Err(illegal("ray direction must be finite and nonzero"));}
    Ok(std::array::from_fn(|i|start[i]+direction[i]/length*distance))
}

fn traversed(start:[f64;3],direction:[f64;3],distance:i32)->Result<Vec<[i32;3]>>{
    let distance=if distance==0{MAX_DISTANCE}else{f64::from(distance)};
    let end=endpoint(start,direction,distance)?;
    let mut result=Vec::new();
    calcite_physics::traverse_blocks(start,end,|point|{
        result.push(point);
        None::<()>
    });
    Ok(result)
}

impl Execution<'_>{
    fn eye_location(&self,entity:Value)->Result<Location>{
        let id=self.id(entity)?;
        let mut location=self.server()?.location(id).ok_or_else(||illegal("entity unavailable"))?;
        location.position[1]+=self.server()?.entity(id).ok_or_else(||illegal("entity unavailable"))?.eye_height;
        Ok(location)
    }

    fn block_iterator(&mut self,this:Value,args:&[Value])->Result<()>{
        let input=arg(args,0)?;
        let (world,from,dir,limit)=if args.len()==5{
            let mut start=self.coordinates(arg(args,1)?)?;
            start[1]+=arg(args,3)?.double()?;
            (input,start,self.coordinates(arg(args,2)?)?,arg(args,4)?.int()?)
        }else{
            let (location,limit)=if self.is_instance(input,LOCATION)?{
                let mut location=self.location(input)?;
                if let Some(offset)=args.get(1){location.position[1]+=offset.double()?;}
                (location,args.get(2))
            }else{(self.eye_location(input)?,args.get(1))};
            (self.world_value(location.world)?,location.position,Location::direction(location.rotation),limit.copied().map(Value::int).transpose()?.unwrap_or(0))
        };
        let positions=traversed(from,dir,limit)?;
        self.charge(positions.len()*16)?;
        let mut blocks=Vec::with_capacity(positions.len());
        self.vm.heap.reserve(positions.len()*size_of::<Value>())?;
        for pos in positions{blocks.push(self.block_object(world,pos)?);}
        self.object_mut(this)?.data=Data::Values(blocks);
        self.put(this,"cursor",Value::Int(0))
    }

    fn line_of_sight(&mut self,entity:Value,method:&str,args:&[Value])->Result<Value>{
        let location=self.eye_location(entity)?;
        let world=self.world_value(location.world)?;
        let max=arg(args,1)?.int()?.clamp(1,120);
        let transparent=arg(args,0)?;
        let allowed=if transparent!=Value::Null{
            self.iterable_items(transparent)?.into_iter().map(|item|self.text(item).map(crate::items::material_id)).collect::<Result<Vec<_>>>()?
        }else{Vec::new()};
        let mut blocks=Vec::new();
        for pos in traversed(location.position,Location::direction(location.rotation),max)?{
            self.charge(16)?;
            let Some(block)=self.visible_block(location.world,pos)?else{break};
            blocks.push(self.block_object(world,pos)?);
            let pass=if transparent==Value::Null{matches!(block.kind,"minecraft:air"|"minecraft:cave_air"|"minecraft:void_air")}
                else{allowed.iter().any(|key|key==block.kind)};
            if !pass{break;}
        }
        if method=="getTargetBlock"{return Ok(blocks.pop().unwrap_or_default());}
        if method=="getLastTwoTargetBlocks"&&blocks.len()>2{blocks.drain(..blocks.len()-2);}
        self.list(blocks)
    }

    pub(super) fn ray_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        if m.class==ITERATOR{
            if m.name=="<init>"{self.block_iterator(this,args)?;return Ok(Some(Value::Null));}
            if m.name=="remove"{return Err(Fault::new("java/lang/UnsupportedOperationException","block iterators are read only"));}
            return self.library(Member::new("java/util/Iterator",m.name,m.descriptor),this,args);
        }
        if matches!(m.class,RESULT|BLOCK_INFO|ENTITY_INFO){return self.ray_result(m,this,args);}
        if m.class==super::bounds::BOX&&m.name=="rayTrace"{
            let start=self.coordinates(arg(args,0)?)?;
            let dir=self.coordinates(arg(args,1)?)?;
            let to=endpoint(start,dir,arg(args,2)?.double()?)?;
            let ray=Ray{level:0,from:start,to,source:None};
            let hit=ray.hit_box(self.bounds_of(this)?);
            return self.ray_value(m.name,&ray,hit).map(Some);
        }
        if m.class.starts_with("org/bukkit/entity/"){
            if m.name=="getFacing"{
                let yaw=self.eye_location(this)?.rotation[0];
                let name=["SOUTH","WEST","NORTH","EAST"][((yaw/90.+0.5).floor() as i32).rem_euclid(4) as usize];
                return self.enum_value(FACE,name).map(Some);
            }
            if m.name=="hasLineOfSight"&&args.len()==1{
                let to=arg(args,0)?;
                let target=if self.is_instance(to,LOCATION)?{self.location(to)?}else{self.eye_location(to)?};
                let eye=self.eye_location(this)?;
                let sees=eye.world==target.world&&squared(eye.position,target.position)<=128.*128.
                    &&self.server()?.clip_blocks(eye.world,eye.position,target.position,ClipBlock::Collider,ClipFluid::None,None).is_none();
                return Ok(Some(sees.into()));
            }
            if matches!(m.name,"getTargetBlock"|"getLineOfSight"|"getLastTwoTargetBlocks")&&m.descriptor.starts_with("(Ljava/util/"){
                return self.line_of_sight(this,m.name,args).map(Some);
            }
            if matches!(m.name,"getTargetBlock"|"getTargetBlockExact"|"getTargetBlockFace"|"getTargetBlockInfo"|"rayTraceBlocks"|"rayTraceEntities"|"getTargetEntity"|"getTargetEntityInfo"){
                let start=self.eye_location(this)?;
                let ray=Ray{level:start.world,from:start.position,to:endpoint(start.position,Location::direction(start.rotation),arg(args,0)?.number()?)?,source:Some(self.id(this)?)};
                let entities=matches!(m.name,"getTargetEntity"|"getTargetEntityInfo"|"rayTraceEntities");
                let ignore=entities&&args.get(1).is_some_and(|value|value.truth());
                let fluid=if entities{ClipFluid::None}else{self.ray_fluid(args.get(1).copied())?};
                let hit=if ignore{None}else{self.first_block(&ray,fluid,false,None)?};
                let hit=if entities{self.first_entity(&ray,hit,0.,Value::Null)?}else{hit};
                return self.ray_value(m.name,&ray,hit).map(Some);
            }
        }
        if matches!(m.class,super::worlds::WORLD|super::worlds::WORLD_API|super::location::BLOCK|super::location::CRAFT_BLOCK)
            &&matches!(m.name,"rayTrace"|"rayTraceBlocks"|"rayTraceEntities")&&args.len()>=3{
            let block=matches!(m.class,super::location::BLOCK|super::location::CRAFT_BLOCK);
            let level=self.level_index(if block{self.field(this,"world")}else{this})?;
            let start=self.location(arg(args,0)?)?;
            if level!=start.world{return Err(illegal("ray origin belongs to a different world"));}
            let direction=self.coordinates(arg(args,1)?)?;
            let to=endpoint(start.position,direction,arg(args,2)?.number()?)?;
            let ray=Ray{level,from:start.position,to,source:None};
            let mut hit=None;
            if m.name!="rayTraceEntities"{
                let fluid=self.ray_fluid(args.get(3).copied())?;
                let colliders=args.get(4).is_some_and(|v|v.truth());
                let only=if block{Some(self.position_from(&[this])?)}else{None};
                hit=self.first_block(&ray,fluid,colliders,only)?;
            }
            if m.name!="rayTraceBlocks"&&!block{
                let mut tail=&args[if m.name=="rayTraceEntities"{3}else{5.min(args.len())}..];
                let size=if let Some(Value::Double(size))=tail.first(){tail=&tail[1..];*size}else{0.};
                let filter=tail.first().copied().unwrap_or_default();
                hit=self.first_entity(&ray,hit,size,filter)?.or(hit);
            }
            return self.ray_value(m.name,&ray,hit).map(Some);
        }
        Ok(None)
    }

    fn ray_fluid(&self,mode:Option<Value>)->Result<ClipFluid>{
        match mode.map(|value|self.text(value)).transpose()?{
            Some("NEVER")|None=>Ok(ClipFluid::None),
            Some("SOURCE_ONLY")=>Ok(ClipFluid::SourceOnly),
            Some("ALWAYS")=>Ok(ClipFluid::Any),
            _=>Err(illegal("unknown fluid collision mode")),
        }
    }

    fn first_block(&mut self,ray:&Ray,fluid:ClipFluid,colliders:bool,only:Option<[i32;3]>)->Result<Option<Hit>>{
        self.charge(32*(1+squared(ray.from,ray.to).sqrt() as usize))?;
        let block=if colliders{ClipBlock::Collider}else{ClipBlock::Outline};
        Ok(self.server()?.clip_blocks(ray.level,ray.from,ray.to,block,fluid,only).map(|hit|Hit{
            point:hit.location,face:Some(hit.direction),block:Some(hit.pos),entity:None,
        }))
    }

    fn first_entity(&mut self,ray:&Ray,block:Option<Hit>,size:f64,filter:Value)->Result<Option<Hit>>{
        if !size.is_finite(){return Err(illegal("invalid ray size"));}
        let mut distance=block.map_or(f64::INFINITY,|hit|squared(ray.from,hit.point));
        let mut closest=None;
        for id in self.server()?.entities(ray.level){
            self.charge(24)?;
            if Some(id)==ray.source{continue;}
            let Some(entity)=self.server()?.entity(id)else{continue};
            if !entity.alive{continue;}
            let Some(mut hit)=ray.hit_box(entity.bounds.inflate([size;3]))else{continue};
            let range=squared(ray.from,hit.point);
            if range>=distance{continue;}
            if let Some(source)=ray.source&&!self.server()?.can_see(source,id){continue;}
            if filter!=Value::Null{
                let value=self.entity_value(id)?;
                if !self.virtual_call(filter,"test","(Ljava/lang/Object;)Z",&[value])?.truth(){continue;}
            }
            distance=range;
            hit.entity=Some(id);
            closest=Some(hit);
        }
        Ok(closest)
    }

    fn ray_value(&mut self,method:&str,ray:&Ray,hit:Option<Hit>)->Result<Value>{
        let Some(hit)=hit else{return Ok(Value::Null);};
        let class=match method{"getTargetBlockInfo"=>BLOCK_INFO,"getTargetEntityInfo"=>ENTITY_INFO,_=>RESULT};
        let block=if let Some(pos)=hit.block{
            let world=self.world_value(ray.level)?;
            self.block_object(world,pos)?
        }else{Value::Null};
        let entity=if let Some(id)=hit.entity{self.entity_value(id)?}else{Value::Null};
        let face=if let Some(direction)=hit.face{self.face(direction.offset())?}else{Value::Null};
        match method{
            "getTargetBlock"|"getTargetBlockExact"=>return Ok(block),
            "getTargetBlockFace"=>return Ok(face),
            "getTargetEntity"=>return Ok(entity),
            _=>{}
        }
        let value=self.new_object(class)?;
        let point=self.vector(hit.point)?;
        for (key,v) in [("point",point),("entity",entity),("block",block),("face",face)]{self.put(value,key,v)?;}
        Ok(value)
    }

    fn ray_result(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let result=match m.name{
            "<init>"=>{
                for &value in args{
                    if value==Value::Null{continue;}
                    let key=match self.vm.heap.class(value)?{
                        super::location::VECTOR=>"point",
                        super::location::BLOCK|super::location::CRAFT_BLOCK=>"block",
                        FACE=>"face",
                        _=>"entity",
                    };
                    let value=if key=="point"{self.vector(self.coordinates(value)?)?}else{value};
                    self.put(this,key,value)?;
                }
                Value::Null
            }
            "getBlock"|"getHitBlock"=>self.field(this,"block"),
            "getEntity"|"getHitEntity"=>self.field(this,"entity"),
            "getHitBlockFace"|"getBlockFace"=>self.field(this,"face"),
            "getHitPosition"|"getHitVector"=>self.vector(self.coordinates(self.field(this,"point"))?)?,
            "getRelativeBlock"=>{
                let block=self.field(this,"block");
                self.virtual_call(block,"getRelative","(Lorg/bukkit/block/BlockFace;)Lorg/bukkit/block/Block;",&[self.field(this,"face")])?
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn grid_ray_visits_each_crossing(){
        assert_eq!(traversed([0.5,2.25,-0.5],[0.,0.,-3.],3).unwrap(),[[0,2,-1],[0,2,-2],[0,2,-3],[0,2,-4]]);
        assert!(endpoint([0.;3],[0.;3],20.).is_err());
        assert!(endpoint([0.;3],[0.,f64::INFINITY,1.],2.).is_err());
    }
}
