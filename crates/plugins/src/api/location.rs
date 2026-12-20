use crate::java::arg;
use crate::vm::{Execution, Fault, Member, Result, Value};
use crate::Location;

pub(super) const LOCATION: &str = "org/bukkit/Location";
pub(super) const VECTOR: &str = "org/bukkit/util/Vector";
pub(super) const BLOCK_VECTOR: &str = "org/bukkit/util/BlockVector";
pub(super) const CRAFT_BLOCK:&str="org/bukkit/craftbukkit/block/CraftBlock";
pub(super) const BLOCK: &str = "org/bukkit/block/Block";
pub(super) const CHUNK: &str = "org/bukkit/Chunk";
const AXES: [&str; 3] = ["x", "y", "z"];

pub(super) fn illegal(what: impl Into<String>) -> Fault {
    Fault::new("java/lang/IllegalArgumentException", what)
}

fn cross([x, y, z]: [f64; 3], [ox, oy, oz]: [f64; 3]) -> [f64; 3] {
    [y*oz - oy*z, z*ox - oz*x, x*oy - ox*y]
}

fn vector_angle(a: [f64; 3], b: [f64; 3]) -> f32 {
    let dot = (0..3).map(|i| a[i]*b[i]).sum::<f64>();
    let length = |v: [f64; 3]| v.iter().map(|n| n*n).sum::<f64>().sqrt();
    (dot / (length(a)*length(b))).clamp(-1., 1.).acos() as f32
}

fn rotate([x, y, z]: [f64; 3], axis: u8, angle: f64) -> [f64; 3] {
    let (sin, cos) = angle.sin_cos();
    match axis {
        b'X' => [x, cos*y - sin*z, sin*y + cos*z],
        b'Y' => [cos*x + sin*z, y, -sin*x + cos*z],
        _ => [cos*x - sin*y, sin*x + cos*y, z],
    }
}

fn rotate_axis([x, y, z]: [f64; 3], [ax, ay, az]: [f64; 3], angle: f64) -> [f64; 3] {
    let (sin, cos) = angle.sin_cos();
    let dot = x*ax + y*ay + z*az;
    [
        ax*dot*(1. - cos) + x*cos + (-az*y + ay*z)*sin,
        ay*dot*(1. - cos) + y*cos + (az*x - ax*z)*sin,
        az*dot*(1. - cos) + z*cos + (-ay*x + ax*y)*sin,
    ]
}

impl Execution<'_> {
    pub(crate) fn position_key(&self,value:Value)->Option<[u64;6]>{
        let class=self.vm.heap.class(value).ok()?;
        if !matches!(class,LOCATION|VECTOR|BLOCK_VECTOR|CRAFT_BLOCK|CHUNK){return None;}
        let mut data=[0u64;6];
        data[0]=self.field(self.field(value,"world"),"index").int().unwrap_or(-1) as u64;
        for (i,key) in AXES.iter().enumerate(){
            if class==CHUNK&&*key=="y"{continue;}
            let n=self.field(value,key).number().ok()?;
            data[i+1]=if n.is_nan(){f64::NAN.to_bits()}else{n.to_bits()};
        }
        if class==LOCATION{
            for (i,key) in ["yaw","pitch"].iter().enumerate(){
                let n=self.field(value,key).float().ok()?;
                data[i+4]=u64::from(if n.is_nan(){f32::NAN.to_bits()}else{n.to_bits()});
            }
        }
        Some(data)
    }

    pub(super) fn level_index(&self, world: Value) -> Result<usize> {
        let index = self.field(world, "index").int()? as usize;
        if index >= self.loaded_world_count()? || !self.server()?.world_loaded(index) { return Err(illegal("unknown world")); }
        Ok(index)
    }

    pub(super) fn coordinates(&self, obj: Value) -> Result<[f64; 3]> {
        let [x, y, z] = AXES.map(|axis| self.field(obj, axis).number());
        Ok([x?, y?, z?])
    }

    pub(super) fn set_coordinates(&mut self, obj: Value, pos: [f64; 3]) -> Result<()> {
        for (key, value) in AXES.into_iter().zip(pos) { self.put(obj, key, Value::Double(value))?; }
        Ok(())
    }

    pub(super) fn vector(&mut self, pos: [f64;3]) -> Result<Value> {
        let obj = self.new_object(VECTOR)?;
        self.set_coordinates(obj, pos)?;
        Ok(obj)
    }

    pub(super) fn position_from(&self, args: &[Value]) -> Result<[i32; 3]> {
        if args.len() >= 3 {
            return Ok([args[0].int()?, args[1].int()?, args[2].int()?]);
        }
        Ok(self.coordinates(arg(args, 0)?)?.map(|c| c.floor() as i32))
    }

    pub(super) fn location(&mut self, obj: Value) -> Result<Location> {
        let reference=if self.vm.heap.class(obj)?!=LOCATION&&self.is_instance(obj,LOCATION)?{
            self.override_call(obj,"getWorld","()Lorg/bukkit/World;",&[])?
        }else{None};
        let world = self.level_index(reference.unwrap_or_else(||self.field(obj,"world")))?;
        let position = self.coordinates(obj)?;
        let rotation = ["yaw", "pitch"].map(|axis| self.field(obj, axis).float().unwrap_or_default());
        Ok(Location { world, position, rotation })
    }

    pub(super) fn location_object(&mut self, loc: Location, out: Option<Value>) -> Result<Value> {
        let obj = match out { Some(Value::Null) => return Ok(Value::Null), Some(obj) => obj, None => self.new_object(LOCATION)? };
        let world = self.world_value(loc.world)?;
        self.put(obj, "world", world)?;
        self.set_coordinates(obj, loc.position)?;
        self.put(obj, "yaw", Value::Float(loc.rotation[0]))?;
        self.put(obj, "pitch", Value::Float(loc.rotation[1]))?;
        Ok(obj)
    }

    pub(super) fn block_object(&mut self, world: Value, pos: [i32; 3]) -> Result<Value> {
        let obj = self.new_object(CRAFT_BLOCK)?;
        self.put(obj, "world", world)?;
        self.set_coordinates(obj, pos.map(f64::from))?;
        Ok(obj)
    }

    pub(super) fn chunk_object(&mut self, world: Value, x: i32, z: i32) -> Result<Value> {
        self.chunk_handle(CHUNK,world,x,z)
    }

    pub(super) fn chunk_handle(&mut self,class:&str,world:Value,x:i32,z:i32)->Result<Value>{
        let obj = self.new_object(class)?;
        self.put(obj, "world", world)?;
        self.put(obj, "x", Value::Int(x))?;
        self.put(obj, "z", Value::Int(z))?;
        Ok(obj)
    }

    pub(super) fn location_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Double, Float, Null};
        let first = || arg(args, 0);
        let world = self.field(this, "world");
        let class = if matches!(m.class,LOCATION|VECTOR){m.class}else{self.vm.heap.class(this).unwrap_or(m.class)};
        let result = match m.name {
            "<init>" => {
                let mut input = args;
                let block = class == BLOCK_VECTOR && args.len() == 1;
                if class == LOCATION {
                    self.put(this, "world", first()?)?;
                    input = &args[1..];
                    self.put(this, "yaw", input.get(3).copied().unwrap_or(Float(0.)))?;
                    self.put(this, "pitch", input.get(4).copied().unwrap_or(Float(0.)))?;
                }
                let pos = if input.is_empty() { [0.; 3] } else if block { self.coordinates(first()?)? } else {
                    [arg(input,0)?.number()?, arg(input,1)?.number()?, arg(input,2)?.number()?]
                };
                self.set_coordinates(this, pos)?;
                Null
            }
            "x"|"y"|"z"|"blockX"|"blockY"|"blockZ"|"isBlock"|"toBlock"|"toCenter"|"isFinite" if args.is_empty() =>
                return self.math_position(m,this,args),
            "getWorld" => world,
            "setWorld" => { self.put(this, "world", first()?)?; Null }
            "isWorldLoaded" => self.level_index(world).is_ok().into(),
            "getX" | "getY" | "getZ" | "getBlockX" | "getBlockY" | "getBlockZ" |
            "getChunkX" | "getChunkZ" | "getYaw" | "getPitch" => {
                let key = match m.name {
                    "getYaw" => "yaw", "getPitch" => "pitch",
                    s if s.ends_with('X') => "x", s if s.ends_with('Z') => "z", _ => "y",
                };
                let value = self.field(this, key);
                match m.result() {
                    "I" => {
                        let n = value.number()?.floor() as i32;
                        Int(if m.name.starts_with("getChunk") { n >> 4 } else { n })
                    }
                    "F" => Float(value.float().unwrap_or_default()),
                    _ => Double(value.number()?),
                }
            }
            "setX" | "setY" | "setZ" | "setYaw" | "setPitch" => {
                let key = m.name[3..].to_ascii_lowercase();
                let value = if key.len() == 1 { Double(first()?.number()?) } else { first()? };
                self.put(this, &key, value)?;
                if m.result() == "V" { Null } else { this }
            }
            "getDirection" if class == LOCATION => {
                let rotation=["yaw","pitch"].map(|key|self.field(this,key).float().unwrap_or_default());
                self.vector(Location::direction(rotation))?
            }
            "setDirection" if class == LOCATION => {
                let [x,y,z]=self.coordinates(first()?)?;
                let pitch=if x==0.0 && z==0.0 {
                    if y>0.0 {-90.0} else {90.0}
                }else{
                    let yaw=(-x).atan2(z).to_degrees().rem_euclid(360.0);
                    self.put(this,"yaw",Float(yaw as f32))?;
                    (-y).atan2(x.hypot(z)).to_degrees() as f32
                };
                self.put(this,"pitch",Float(pitch))?;
                this
            }
            "getBlock" if class == LOCATION => {
                let pos = self.position_from(&[this])?;
                self.block_object(world, pos)?
            }
            "getChunk" => {
                let [x, _, z] = self.position_from(&[this])?;
                self.chunk_object(world, x >> 4, z >> 4)?
            }
            "getLocation" => {let loc=self.location(this)?;self.location_object(loc,args.first().copied())?}
            "toVector" | "toLocation" => {
                let pos = self.coordinates(this)?;
                if m.name == "toVector" {
                    self.vector(pos)?
                } else {
                    let world = self.level_index(first()?)?;
                    let rotation = [1, 2].map(|i| args.get(i).and_then(|v| v.float().ok()).unwrap_or_default());
                    self.location_object(Location { world, position: pos, rotation }, None)?
                }
            }
            "rotateAroundX" | "rotateAroundY" | "rotateAroundZ" if class != LOCATION => {
                let [x,y,z]=self.coordinates(this)?;
                let (sin,cos)=first()?.number()?.sin_cos();
                self.set_coordinates(this,match m.name {
                    "rotateAroundX"=>[x,y*cos-z*sin,y*sin+z*cos],
                    "rotateAroundY"=>[x*cos+z*sin,y,z*cos-x*sin],
                    _=>[x*cos-y*sin,x*sin+y*cos,z],
                })?;
                this
            }
            "distance" | "distanceSquared" | "length" | "lengthSquared" | "dot" => {
                let a = self.coordinates(this)?;
                let b = if args.is_empty() { [0.;3] } else {
                    if class == LOCATION && self.field(first()?, "world") != world { return Err(illegal("different worlds")); }
                    self.coordinates(first()?)?
                };
                if m.name == "dot" { Double((0..3).map(|i| a[i]*b[i]).sum()) } else {
                    let squared = (0..3).map(|i| (a[i]-b[i]).powi(2)).sum::<f64>();
                    Double(if m.name.ends_with("Squared") { squared } else { squared.sqrt() })
                }
            }
            "add" | "subtract" | "multiply" | "zero" | "normalize" | "toCenterLocation" | "toBlockLocation" => {
                let origin = self.coordinates(this)?;
                let length = origin.iter().map(|n| n*n).sum::<f64>().sqrt();
                let other = match args {
                    [] => [0.; 3],
                    [value @ Value::Ref(_)] => self.coordinates(*value)?,
                    [value] => [value.number()?; 3],
                    [x, y, z] => [x.number()?, y.number()?, z.number()?],
                    _ => return Err(Fault::missing(&m)),
                };
                let position = [0,1,2].map(|i| match m.name {
                    "add" => origin[i] + other[i],
                    "subtract" => origin[i] - other[i],
                    "multiply" => origin[i] * other[i],
                    "normalize" => origin[i] / length,
                    "toBlockLocation" => origin[i].floor(),
                    "toCenterLocation" => origin[i].floor() + 0.5,
                    _ => 0.,
                });
                let target = if m.name.starts_with("to") { let loc=self.location(this)?;self.location_object(loc,None)? } else { this };
                self.set_coordinates(target, position)?;
                target
            }
            "crossProduct" | "getCrossProduct" | "midpoint" | "getMidpoint" | "rotateAroundX" | "rotateAroundY" | "rotateAroundZ" |
            "rotateAroundAxis" | "rotateAroundNonUnitAxis" | "angle" if class == VECTOR => {
                let a = self.coordinates(this)?;
                let position = match m.name {
                    "rotateAroundX" | "rotateAroundY" | "rotateAroundZ" => rotate(a, m.name.as_bytes()[m.name.len()-1], first()?.number()?),
                    name => {
                        let operand = first()?;
                        if operand == Null { return Err(illegal("vector cannot be null")); }
                        let mut b = self.coordinates(operand)?;
                        match name {
                            "angle" => return Ok(Some(Float(vector_angle(a, b)))),
                            "crossProduct" | "getCrossProduct" => cross(a, b),
                            "midpoint" | "getMidpoint" => [0,1,2].map(|i| (a[i]+b[i]) / 2.),
                            _ => {
                                if name == "rotateAroundAxis" {
                                    let squared = b.iter().map(|n| n*n).sum::<f64>();
                                    if (squared - 1.).abs() >= 1e-6 {
                                        let length = squared.sqrt();
                                        b = b.map(|n| n / length);
                                    }
                                }
                                rotate_axis(a, b, arg(args,1)?.number()?)
                            }
                        }
                    }
                };
                if m.name.starts_with("get") { self.vector(position)? } else { self.set_coordinates(this, position)?; this }
            }
            "checkFinite" => {
                if !self.coordinates(this)?.into_iter().all(f64::is_finite) { return Err(illegal("non-finite coordinates")); }
                Null
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
