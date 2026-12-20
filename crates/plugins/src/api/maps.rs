use calcite_nbt::{Compound, Tag};

use super::location::illegal;
use super::registry::blocks::map_base_color;
use crate::java::arg;
use crate::vm::{Execution, Fault, Member, Result, Value};

mod canvas;
mod storage;
pub(super) use storage::{INDEX,SAVED_MAP};
mod render;
pub(super) const RENDERER:&str="org/bukkit/map/MapRenderer";
pub(super) const DEFAULT:&str="org/bukkit/craftbukkit/map/CraftMapRenderer";
pub(super) const CANVAS:&str="org/bukkit/craftbukkit/map/CraftMapCanvas";
pub(super) const RENDER_DATA:&str="org/bukkit/craftbukkit/map/RenderData";
const CURSOR:&str="org/bukkit/map/MapCursor";
const CURSORS:&str="org/bukkit/map/MapCursorCollection";
const TYPE:&str="org/bukkit/map/MapCursor$Type";
pub(super) const DECORATIONS:&str="minecraft:map_decoration_type";
const PIXELS:usize=128*128;
pub(super) const VIEW:&str="org/bukkit/map/MapView";
pub(super) const CRAFT_VIEW:&str="org/bukkit/craftbukkit/map/CraftMapView";
pub(super) const SCALE:&str="org/bukkit/map/MapView$Scale";
pub(super) const SCALES:[&str;5]=["CLOSEST","CLOSE","NORMAL","FAR","FARTHEST"];
const PALETTE:&str="org/bukkit/map/MapPalette";
const SHADES:[i32;4]=[180,220,255,135];

pub(super) fn native(class:&str)->bool{matches!(class,RENDERER|DEFAULT|VIEW|CRAFT_VIEW|PALETTE|RENDER_DATA|SAVED_MAP|INDEX|CANVAS|"org/bukkit/map/MapCanvas"|CURSOR|CURSORS)}

fn palette_color(index:usize)->Option<[i32;3]>{
    let base=map_base_color(index/4)?;
    let shade=SHADES[index%4];
    Some([16,8,0].map(|shift|((base>>shift)&255)*shade/255))
}

fn distance([r1,g1,b1]:[i32;3],[r2,g2,b2]:[i32;3])->f64{
    let mean=f64::from(r1+r2)/2.0;
    let [r,g,b]=[r1-r2,g1-g2,b1-b2].map(f64::from);
    (2.0+mean/256.0)*r*r+4.0*g*g+(2.0+(255.0-mean)/256.0)*b*b
}

fn match_color(rgb:[i32;3])->i8{
    let mut best=(f64::INFINITY,0usize);
    let mut index=4;
    while let Some(color)=palette_color(index){
        let d=distance(rgb,color);
        if d<best.0{best=(d,index);}
        index+=1;
    }
    best.1 as u8 as i8
}

impl Execution<'_>{
    pub(super) fn map_view_value(&mut self,id:i32)->Result<Value>{
        if self.server()?.map_view(id).is_none(){return Ok(Value::Null);}
        let view=self.named(CRAFT_VIEW,&id.to_string())?;
        self.put(view,"id",Value::Int(id))?;
        Ok(view)
    }

    fn view_data(&self,view:Value)->Result<(i32,Compound)>{
        let id=self.field(view,"id").int()?;
        let data=self.server()?.map_view(id).ok_or_else(||illegal("map no longer exists"))?;
        Ok((id,data))
    }

    fn change_view(&mut self,view:Value,key:&str,tag:Tag)->Result<Value>{
        let (id,mut data)=self.view_data(view)?;
        data.insert(key.to_owned(),tag);
        self.server_mut()?.update_map_view(id,&data);
        Ok(Value::Null)
    }

    fn view_renderers(&mut self,view:Value)->Result<Value>{
        let list=self.field(view,"renderers");
        if list!=Value::Null{return Ok(list);}
        let default=self.new_object(DEFAULT)?;
        let list=self.list(vec![default])?;
        self.put(view,"renderers",list)?;
        Ok(list)
    }

    pub(super) fn map_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        if matches!(m.class,INDEX|SAVED_MAP){return self.saved_map_api(m,this,args);}
        if matches!(m.class,RENDERER|DEFAULT){return self.map_renderer(m,this,args);}
        if matches!(m.class,CANVAS|"org/bukkit/map/MapCanvas"|CURSOR|CURSORS){return self.canvas_api(m,this,args);}
        let value=match (m.class,m.name){
            (PALETTE,"resizeImage")=>self.resize_map_image(first()?)?,
            (PALETTE,"imageToBytes")=>{
                let (_,colors)=self.map_image_colors(first()?)?;
                self.allocate("[B",crate::vm::Data::Bytes(colors))?
            }
            (CRAFT_VIEW,"render")=>self.render_data(this,first()?)?,
            (PALETTE,"matchColor")=>{
                let rgb=match args{
                    [r,g,b]=>[r.int()?,g.int()?,b.int()?],
                    [color]=>{
                        if self.virtual_call(*color,"getAlpha","()I",&[])?.int()?<128{return Ok(Some(Value::Int(0)));}
                        let mut rgb=[0;3];
                        for (value,name) in rgb.iter_mut().zip(["getRed","getGreen","getBlue"]){*value=self.virtual_call(*color,name,"()I",&[])?.int()?;}
                        rgb
                    }
                    _=>return Ok(None),
                };
                Value::Int(match_color(rgb).into())
            }
            (PALETTE,"getColor")=>{
                let index=first()?.int()? as u8 as usize;
                let [r,g,b]=palette_color(index).ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException",index.to_string()))?;
                let alpha=if index<4{0}else{255};
                let color=self.new_object(super::color::AWT)?;
                self.invoke(Member::new(super::color::AWT,"<init>","(IIII)V"),Some(color),&[Value::Int(r),Value::Int(g),Value::Int(b),Value::Int(alpha)],true)?;
                color
            }
            (_,"createMap")=>{
                let world=self.level_index(first()?)?;
                let id=self.server_mut()?.create_map(world).ok_or_else(||illegal("map could not be created"))?;
                self.map_view_value(id)?
            }
            (_,"getMap")=>self.map_view_value(first()?.int()?)?,
            (_,"getId")=>self.field(this,"id"),
            (_,"isVirtual"|"isContextual")=>{
                let list=self.view_renderers(this)?;
                let items=self.iterable_items(list)?;
                if m.name=="isVirtual"{items.first().is_some_and(|r|self.vm.heap.class(*r).ok()!=Some(DEFAULT)).into()}
                else{items.iter().any(|r|self.field(*r,"contextual").truth()).into()}
            }
            (_,"getScale")=>{
                let scale=self.view_data(this)?.1.byte("scale").unwrap_or(0);
                self.enum_value(SCALE,SCALES.get(scale as usize).copied().unwrap_or("NORMAL"))?
            }
            (_,"setScale")=>{
                let scale=self.field(first()?,"ordinal").int()?;
                self.change_view(this,"scale",Tag::Byte(scale as i8))?
            }
            (_,"getCenterX"|"getCenterZ")=>{
                let key=if m.name=="getCenterX"{"xCenter"}else{"zCenter"};
                Value::Int(self.view_data(this)?.1.int(key).unwrap_or(0))
            }
            (_,"setCenterX"|"setCenterZ")=>{
                let key=if m.name=="setCenterX"{"xCenter"}else{"zCenter"};
                self.change_view(this,key,Tag::Int(first()?.int()?))?
            }
            (_,"getWorld")=>{
                let dimension=self.view_data(this)?.1.string("dimension").unwrap_or_default().to_owned();
                let lookup=self.string(dimension)?;
                self.find_world(lookup)?
            }
            (_,"setWorld")=>{
                let world=self.server()?.world(self.level_index(first()?)?).ok_or_else(||illegal("unknown world"))?;
                self.change_view(this,"dimension",Tag::String(world.key))?
            }
            (_,"isTrackingPosition"|"isUnlimitedTracking"|"isLocked")=>{
                let key=match m.name{"isTrackingPosition"=>"trackingPosition","isUnlimitedTracking"=>"unlimitedTracking",_=>"locked"};
                self.view_data(this)?.1.boolean(key).unwrap_or(false).into()
            }
            (_,"setTrackingPosition"|"setUnlimitedTracking"|"setLocked")=>{
                let key=match m.name{"setTrackingPosition"=>"trackingPosition","setUnlimitedTracking"=>"unlimitedTracking",_=>"locked"};
                self.change_view(this,key,Tag::Byte(first()?.truth().into()))?
            }
            (_,"getRenderers")=>{
                let list=self.view_renderers(this)?;
                let items=self.iterable_items(list)?;
                self.list(items)?
            }
            (_,"addRenderer")=>{
                let renderer=first()?;
                let list=self.view_renderers(this)?;
                let mut items=self.iterable_items(list)?;
                if !items.contains(&renderer){
                    items.push(renderer);
                    self.vm.bindings.rendered_maps.insert(self.field(this,"id").int()?,(self.owner,this));
                    let list=self.list(items)?;
                    self.put(this,"renderers",list)?;
                    self.virtual_call(renderer,"initialize","(Lorg/bukkit/map/MapView;)V",&[this])?;
                }
                Value::Null
            }
            (_,"removeRenderer")=>{
                let list=self.view_renderers(this)?;
                let mut items=self.iterable_items(list)?;
                let before=items.len();
                items.retain(|&item|item!=first().unwrap_or_default());
                let removed=items.len()!=before;
                if removed{
                    let id=self.field(this,"id").int()?;
                    self.vm.bindings.rendered_maps.insert(id,(self.owner,this));
                    self.put(first()?,&format!("map:{id}"),Value::Null)?;
                }
                let list=self.list(items)?;
                self.put(this,"renderers",list)?;
                removed.into()
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    fn map_renderer(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let value=match m.name{
            "<init>"=>{
                let contextual=args.first().is_some_and(|flag|flag.truth());
                self.put(this,"contextual",contextual.into())?;
                Value::Null
            }
            "isContextual"=>self.field(this,"contextual").truth().into(),
            "initialize"=>Value::Null,
            "render" if self.vm.heap.class(this)?==DEFAULT=>{
                self.default_canvas(arg(args,0)?,arg(args,1)?)?;
                Value::Null
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
