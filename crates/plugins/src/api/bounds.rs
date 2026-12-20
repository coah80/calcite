use crate::Aabb;
use crate::java::arg;
use crate::vm::{Data,Execution,Member,Result,Value};
use super::location::{BLOCK,CRAFT_BLOCK,illegal};

pub(super) const BOX:&str="org/bukkit/util/BoundingBox";
pub(super) const SHAPE:&str="org/bukkit/util/VoxelShape";

pub(super) fn dimensions(values:&[Value])->Result<[f64;3]>{
    Ok([arg(values,0)?.number()?,arg(values,1)?.number()?,arg(values,2)?.number()?])
}

fn bounds_data(area:Aabb)->Result<Data>{
    if area.min.into_iter().chain(area.max).any(|n|!n.is_finite()){
        return Err(illegal("non-finite bounding box"));
    }
    Ok(Data::Values(area.min.into_iter().chain(area.max).map(Value::Double).collect()))
}

impl Execution<'_>{
    pub(super) fn bounding_box(&mut self,area:Aabb)->Result<Value>{
        self.allocate(BOX,bounds_data(area)?)
    }

    pub(super) fn voxel_shape(&mut self,areas:Vec<Aabb>)->Result<Value>{
        let boxes=areas.into_iter().map(|area|self.bounding_box(area)).collect::<Result<_>>()?;
        self.allocate(SHAPE,Data::Values(boxes))
    }

    pub(super) fn bounds_of(&self,obj:Value)->Result<Aabb>{
        let values=self.vm.heap.values(obj)?;
        Ok(Aabb{min:dimensions(&values)?,max:dimensions(values.get(3..).ok_or_else(||illegal("invalid bounding box"))?)?})
    }

    fn bounds_point(&self,args:&[Value])->Result<[f64;3]>{
        if args.len()==1{self.coordinates(args[0])}else{dimensions(args)}
    }

    fn bounds_at(&self,args:&[Value])->Result<Aabb>{
        Ok(match args{
            []=>Aabb::new([0.;3],[0.;3]),
            [v] if self.vm.heap.class(*v)?==BOX=>self.bounds_of(*v)?,
            [v]=>{
                let pos=self.coordinates(*v)?;
                let end=if matches!(self.vm.heap.class(*v)?,BLOCK|CRAFT_BLOCK){pos.map(|n|n+1.)}else{pos};
                Aabb::new(pos,end)
            }
            [a,b]=>{
                let mut area=Aabb::new(self.coordinates(*a)?,self.coordinates(*b)?);
                if matches!(self.vm.heap.class(*a)?,BLOCK|CRAFT_BLOCK){area.max=area.max.map(|n|n+1.);}
                area
            }
            [point,extent @ ..] if extent.len()==3=>{
                let p=self.coordinates(*point)?;
                Aabb::new(p,p).inflate(dimensions(extent)?)
            }
            _ if args.len()==6=>Aabb::new(dimensions(args)?,dimensions(&args[3..])?),
            _=>return Err(illegal("invalid bounding box corners")),
        })
    }

    pub(super) fn bounds_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Double,Null};
        if m.class==SHAPE{
            return Ok(Some(match m.name{
                "getBoundingBoxes"=>{
                    let mut boxes=Vec::new();
                    for value in self.vm.heap.values(this)?.to_vec(){
                        boxes.push(self.bounding_box(self.bounds_of(value)?)?);
                    }
                    self.list(boxes)?
                }
                "overlaps"=>{
                    let other=self.bounds_of(arg(args,0)?)?;
                    self.vm.heap.values(this)?.iter().any(|&v|self.bounds_of(v).is_ok_and(|area|area.intersects(&other))).into()
                }
                _=>return Ok(None)
            }));
        }
        if matches!(m.name,"<init>"|"of"|"resize"|"copy"){
            let area=self.bounds_at(args)?;
            if m.name=="of"{return self.bounding_box(area).map(Some);}
            self.object_mut(this)?.data=bounds_data(area)?;
            return Ok(Some(if m.name=="<init>"{Null}else{this}));
        }
        let area=self.bounds_of(this)?;
        let value=match m.name{
            "getMin"=>self.vector(area.min)?,
            "getMax"=>self.vector(area.max)?,
            "getCenter"=>self.vector(area.center())?,
            "getMinX"|"getMinY"|"getMinZ"|"getMaxX"|"getMaxY"|"getMaxZ"|
            "getCenterX"|"getCenterY"|"getCenterZ"|"getWidthX"|"getWidthZ"|"getHeight"=>{
                let axis=if m.name.ends_with('X'){0}else if m.name.ends_with('Z'){2}else{1};
                Double(if m.name.starts_with("getMin"){area.min[axis]}else if m.name.starts_with("getMax"){area.max[axis]}
                    else if m.name.starts_with("getCenter"){area.center()[axis]}else{area.size_along(axis)})
            }
            "getVolume"=>Double((0..3).map(|i|area.size_along(i)).product()),
            "overlaps"=>area.intersects(&self.bounds_at(args)?).into(),
            "contains" if args.len()==1&&self.vm.heap.class(args[0])?==BOX=>{
                let other=self.bounds_of(args[0])?;
                (0..3).all(|i|area.min[i]<=other.min[i]&&area.max[i]>=other.max[i]).into()
            }
            "contains"=>area.contains(self.bounds_point(args)?).into(),
            "clone"=>self.bounding_box(area)?,
            "union"|"intersection"|"shift"|"expand"|"expandDirectional"=>{
                let updated=match m.name{
                    "union" if args.len()==3=>{let point=dimensions(args)?;area.minmax(&Aabb::new(point,point))}
                    "union"=>area.minmax(&self.bounds_at(args)?),
                    "intersection"=>{
                        let other=self.bounds_at(args)?;
                        if !area.intersects(&other){return Err(illegal("bounding boxes do not overlap"));}
                        area.intersect(&other)
                    }
                    "shift"=>area.moved(self.bounds_point(args)?),
                    "expandDirectional"=>area.expand_towards(self.bounds_point(args)?),
                    _=>{
                        let (minus,plus)=match args{
                            [v] if matches!(v,Double(_))=>([v.number()?;3],[v.number()?;3]),
                            [..] if args.len()==6=>(dimensions(args)?,dimensions(&args[3..])?),
                            _=>{let delta=self.bounds_point(args)?;(delta,delta)}
                        };
                        let mut result=area;
                        for i in 0..3{
                            let low=area.min[i]-minus[i];
                            let high=area.max[i]+plus[i];
                            if low>high{
                                let center=area.center()[i].clamp(high,low);
                                result.min[i]=center;
                                result.max[i]=center;
                            }else{result.min[i]=low;result.max[i]=high;}
                        }
                        result
                    }
                };
                self.object_mut(this)?.data=bounds_data(updated)?;
                this
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }
}
