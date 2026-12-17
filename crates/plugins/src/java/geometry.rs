use i_overlay::core::{fill_rule::FillRule,overlay_rule::OverlayRule};
use i_overlay::float::single::SingleFloatOverlay;
use super::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const AREA:&str="java/awt/geom/Area";
const RECT:&str="java/awt/Rectangle";
const POLY:&str="java/awt/Polygon";
const LINE:&str="java/awt/geom/Line2D";
const DOUBLE:&str="java/awt/geom/Line2D$Double";
const FLOAT:&str="java/awt/geom/Line2D$Float";
const SHAPE:&str="java/awt/Shape";
const MAX_VERTICES:usize=2048;
type Point=[f64;2];
type Paths=Vec<Vec<Point>>;

pub(super) fn native(name:&str)->bool{matches!(name,AREA|RECT|POLY|LINE|DOUBLE|FLOAT|SHAPE)}
pub(super) fn assignable(name:&str,target:&str)->bool{
    target==SHAPE&&native(name)||target==LINE&&matches!(name,DOUBLE|FLOAT)
}

fn invalid()->Fault{Fault::new("java/lang/IllegalArgumentException","invalid or excessive geometry")}

fn point(args:&[Value],offset:usize)->Result<Point>{
    let point=[arg(args,offset)?.number()?,arg(args,offset+1)?.number()?];
    if !point.iter().all(|x|x.is_finite()&&x.abs()<1e12){return Err(invalid());}
    Ok(point)
}

fn rectangle(args:&[Value])->Result<Paths>{
    let [x,y]=if args.len()==4{point(args,0)?}else{[0.,0.]};
    let [w,h]=if args.is_empty(){[0.,0.]}else{point(args,args.len().saturating_sub(2))?};
    if w<=0.||h<=0.{return Ok(Vec::new());}
    Ok(vec![vec![[x,y],[x+w,y],[x+w,y+h],[x,y+h]]])
}

fn side(a:Point,b:Point,p:Point)->i32{
    let [x,y]=[b[0]-a[0],b[1]-a[1]];
    let [u,v]=[p[0]-a[0],p[1]-a[1]];
    let cross=u*y-v*x;
    if cross>0. {1}else if cross<0. {-1}
    else if u*x+v*y<0. {-1}
    else if (u-x)*x+(v-y)*y>0. {1}
    else {0}
}

fn lines_intersect([a,b]:[Point;2],[c,d]:[Point;2])->bool{
    side(a,b,c)*side(a,b,d)<=0 && side(c,d,a)*side(c,d,b)<=0
}

fn contains(paths:&Paths,[x,y]:Point)->bool{
    let mut inside=false;
    for path in paths{
        for (&[ax,ay],&[bx,by]) in path.iter().zip(path.iter().cycle().skip(1)){
            if (ay>y)!=(by>y) && x < (bx-ax)*(y-ay)/(by-ay)+ax{inside=!inside;}
        }
    }
    inside
}

fn overlay(a:&Paths,b:&Paths,op:OverlayRule)->Paths{
    a.overlay_as::<i64>(b,op,FillRule::EvenOdd).into_iter().flatten().collect()
}

impl Execution<'_>{
    fn paths(&self,this:Value)->Result<&Paths>{
        if let Data::Paths(paths)=&self.object(this)?.data{Ok(paths)}else{Err(invalid())}
    }
    fn save_paths(&mut self,this:Value,paths:Paths)->Result<Value>{
        let count=paths.iter().map(Vec::len).sum::<usize>();
        if count>MAX_VERTICES{return Err(invalid());}
        self.vm.heap.reserve(count*size_of::<Point>()+paths.len()*size_of::<Vec<Point>>())?;
        self.object_mut(this)?.data=Data::Paths(paths);
        Ok(Value::Null)
    }
    pub(super) fn geometry(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (RECT,"<init>"|"setBounds"|"setRect")=>{
                let paths=if args.len()==1{self.paths(first()?)?.clone()}else{rectangle(args)?};
                self.save_paths(this,paths)?
            }
            (POLY,"<init>")=>{
                let mut points=Vec::new();
                if !args.is_empty(){
                    let n=arg(args,2)?.int()? as usize;
                    if n>MAX_VERTICES{return Err(invalid());}
                    let xs=self.vm.heap.values(first()?)?;
                    let ys=self.vm.heap.values(arg(args,1)?)?;
                    for i in 0..n{points.push([arg(&xs,i)?.number()?,arg(&ys,i)?.number()?]);}
                }
                self.save_paths(this,vec![points])?
            }
            (POLY,"addPoint")=>{
                let mut paths=self.paths(this)?.clone();
                if paths.is_empty(){paths.push(Vec::new());}
                paths[0].push(point(args,0)?);
                self.save_paths(this,paths)?
            }
            (LINE|DOUBLE|FLOAT,"<init>"|"setLine")=>{
                let segment=if args.is_empty(){vec![[0.,0.];2]}else{vec![point(args,0)?,point(args,2)?]};
                self.save_paths(this,vec![segment])?
            }
            (LINE|DOUBLE|FLOAT,"intersectsLine"|"linesIntersect")=>{
                let line=|v|self.paths(v)?.first().and_then(|p|p.as_slice().try_into().ok()).ok_or_else(invalid);
                let (a,b)=match args.len(){
                    1=>(line(this)?,line(first()?)?),
                    4=>(line(this)?,[point(args,0)?,point(args,2)?]),
                    8=>([point(args,0)?,point(args,2)?],[point(args,4)?,point(args,6)?]),
                    _=>return Err(invalid()),
                };
                lines_intersect(a,b).into()
            }
            (AREA,"<init>")=>{
                let paths=if args.is_empty(){Vec::new()}else{
                    let paths=self.paths(first()?)?;
                    if paths.iter().all(|p|p.len()<3){Vec::new()}else{overlay(paths,&Vec::new(),OverlayRule::Subject)}
                };
                self.save_paths(this,paths)?
            }
            (AREA,"intersect"|"add"|"subtract"|"exclusiveOr")=>{
                let op=match m.name{"add"=>OverlayRule::Union,"subtract"=>OverlayRule::Difference,"exclusiveOr"=>OverlayRule::Xor,_=>OverlayRule::Intersect};
                let a=self.paths(this)?;
                let b=self.paths(first()?)?;
                let work=a.iter().map(Vec::len).sum::<usize>()*b.iter().map(Vec::len).sum::<usize>();
                self.charge(work)?;
                let next=overlay(self.paths(this)?,self.paths(first()?)?,op);
                self.save_paths(this,next)?
            }
            (_,"contains") if args.len()==2=>contains(self.paths(this)?,point(args,0)?).into(),
            (_,"contains"|"intersects")=>{
                let rect=if args.len()==1{self.paths(first()?)?.clone()}else{rectangle(args)?};
                if rect.is_empty(){false.into()}else if m.name=="contains"{
                    overlay(&rect,self.paths(this)?,OverlayRule::Difference).is_empty().into()
                }else{(!overlay(&rect,self.paths(this)?,OverlayRule::Intersect).is_empty()).into()}
            }
            (_,"isEmpty")=>self.paths(this)?.iter().all(|p|p.len()<3).into(),
            (_,"reset")=>self.save_paths(this,Vec::new())?,
            (_,"clone")=>self.copy_object(this,m.class)?,
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn disjoint_touching_and_overlapping_regions(){
        let square=|x|rectangle(&[Value::Int(x),Value::Int(0),Value::Int(4),Value::Int(4)]).unwrap();
        let origin=square(0);
        for x in [4,5,-4,-8]{
            assert!(overlay(&origin,&square(x),OverlayRule::Intersect).is_empty());
        }
        let overlap=overlay(&origin,&square(2),OverlayRule::Intersect);
        assert!(contains(&overlap,[2.,1.]));
        assert!(!contains(&overlap,[1.,1.]));
        assert!(!contains(&overlap,[4.,1.]));
        assert!(lines_intersect([[0.,0.],[1.,1.]],[[0.,1.],[1.,0.]]));
        assert!(!lines_intersect([[0.,0.],[1.,0.]],[[2.,0.],[3.,0.]]));
        assert!(lines_intersect([[0.,0.],[1.,0.]],[[1.,0.],[3.,0.]]));
    }
}
