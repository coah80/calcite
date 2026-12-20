use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const FONT:&str="org/bukkit/map/MinecraftFont";
const MAP_FONT:&str="org/bukkit/map/MapFont";
const SPRITE:&str="org/bukkit/map/MapFont$CharacterSprite";
const SPACE:usize=3;
const HEIGHT:i32=8;
const CHARS:&str=" !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_'abcdefghijklmnopqrstuvwxyz{|}~\u{7f}\u{c7}\u{fc}\u{e9}\u{e2}\u{e4}\u{e0}\u{e5}\u{e7}\u{ea}\u{eb}\u{e8}\u{ef}\u{ee}\u{ec}\u{c4}\u{c5}\u{c9}\u{e6}\u{c6}\u{f4}\u{f6}\u{f2}\u{fb}\u{f9}\u{ff}\u{d6}\u{dc}\u{f8}\u{a3}\u{d8}\u{d7}\u{191}\u{e1}\u{ed}\u{f3}\u{fa}\u{f1}\u{d1}\u{aa}\u{ba}\u{bf}\u{ae}\u{ac}\u{bd}\u{bc}\u{a1}\u{ab}\u{bb}";
const GLYPHS:[[u8;8];256]=[
    [0,0,0,0,0,0,0,0],[126,129,165,129,189,153,129,126],[126,255,219,255,195,231,255,126],[54,127,127,127,62,28,8,0],[8,28,62,127,62,28,8,0],[28,62,28,127,127,62,28,62],[8,8,28,62,127,62,28,62],[0,0,24,60,60,24,0,0],
    [255,255,231,195,195,231,255,255],[0,60,102,66,66,102,60,0],[255,195,153,189,189,153,195,255],[240,224,240,190,51,51,51,30],[60,102,102,102,60,24,126,24],[252,204,252,12,12,14,15,7],[254,198,254,198,198,230,103,3],[153,90,60,231,231,60,90,153],
    [1,7,31,127,31,7,1,0],[64,112,124,127,124,112,64,0],[24,60,126,24,24,126,60,24],[102,102,102,102,102,0,102,0],[254,219,219,222,216,216,216,0],[124,198,28,54,54,28,51,30],[0,0,0,0,126,126,126,0],[24,60,126,24,126,60,24,255],
    [24,60,126,24,24,24,24,0],[24,24,24,24,126,60,24,0],[0,24,48,127,48,24,0,0],[0,12,6,127,6,12,0,0],[0,0,3,3,3,127,0,0],[0,36,102,255,102,36,0,0],[0,24,60,126,255,255,0,0],[0,255,255,126,60,24,0,0],
    [0,0,0,0,0,0,0,0],[1,1,1,1,1,0,1,0],[10,10,5,0,0,0,0,0],[10,10,31,10,31,10,10,0],[4,30,1,14,16,15,4,0],[17,9,8,4,2,18,17,0],[4,10,4,22,13,9,22,0],[2,2,1,0,0,0,0,0],
    [12,2,1,1,1,2,12,0],[3,4,8,8,8,4,3,0],[0,0,9,6,9,0,0,0],[0,4,4,31,4,4,0,0],[0,0,0,0,0,1,1,1],[0,0,0,31,0,0,0,0],[0,0,0,0,0,1,1,0],[16,8,8,4,2,2,1,0],
    [14,17,25,21,19,17,14,0],[4,6,4,4,4,4,31,0],[14,17,16,12,2,17,31,0],[14,17,16,12,16,17,14,0],[24,20,18,17,31,16,16,0],[31,1,15,16,16,17,14,0],[12,2,1,15,17,17,14,0],[31,17,16,8,4,4,4,0],
    [14,17,17,14,17,17,14,0],[14,17,17,30,16,8,6,0],[0,1,1,0,0,1,1,0],[0,1,1,0,0,1,1,1],[8,4,2,1,2,4,8,0],[0,0,31,0,0,31,0,0],[1,2,4,8,4,2,1,0],[14,17,16,8,4,0,4,0],
    [30,33,45,45,61,1,30,0],[14,17,31,17,17,17,17,0],[15,17,15,17,17,17,15,0],[14,17,1,1,1,17,14,0],[15,17,17,17,17,17,15,0],[31,1,7,1,1,1,31,0],[31,1,7,1,1,1,1,0],[30,1,25,17,17,17,14,0],
    [17,17,31,17,17,17,17,0],[7,2,2,2,2,2,7,0],[16,16,16,16,16,17,14,0],[17,9,7,9,17,17,17,0],[1,1,1,1,1,1,31,0],[17,27,21,17,17,17,17,0],[17,19,21,25,17,17,17,0],[14,17,17,17,17,17,14,0],
    [15,17,15,1,1,1,1,0],[14,17,17,17,17,9,22,0],[15,17,15,17,17,17,17,0],[30,1,14,16,16,17,14,0],[31,4,4,4,4,4,4,0],[17,17,17,17,17,17,14,0],[17,17,17,17,10,10,4,0],[17,17,17,17,21,27,17,0],
    [17,10,4,10,17,17,17,0],[17,10,4,4,4,4,4,0],[31,16,8,4,2,1,31,0],[7,1,1,1,1,1,7,0],[1,2,2,4,8,8,16,0],[7,4,4,4,4,4,7,0],[4,10,17,0,0,0,0,0],[0,0,0,0,0,0,0,31],
    [1,1,2,0,0,0,0,0],[0,0,14,16,30,17,30,0],[1,1,13,19,17,17,15,0],[0,0,14,17,1,17,14,0],[16,16,22,25,17,17,30,0],[0,0,14,17,31,1,30,0],[12,2,15,2,2,2,2,0],[0,0,30,17,17,30,16,15],
    [1,1,13,19,17,17,17,0],[1,0,1,1,1,1,1,0],[16,0,16,16,16,17,17,14],[1,1,9,5,3,5,9,0],[1,1,1,1,1,1,2,0],[0,0,11,21,21,17,17,0],[0,0,15,17,17,17,17,0],[0,0,14,17,17,17,14,0],
    [0,0,13,19,17,15,1,1],[0,0,22,25,17,30,16,16],[0,0,13,19,1,1,1,0],[0,0,30,1,14,16,15,0],[2,2,7,2,2,2,4,0],[0,0,17,17,17,17,30,0],[0,0,17,17,17,10,4,0],[0,0,17,17,21,21,30,0],
    [0,0,17,10,4,10,17,0],[0,0,17,17,17,30,16,15],[0,0,31,8,4,2,31,0],[12,2,2,1,2,2,12,0],[1,1,1,0,1,1,1,0],[3,4,4,8,4,4,3,0],[38,25,0,0,0,0,0,0],[0,0,4,10,17,17,31,0],
    [14,17,1,1,17,14,16,12],[10,0,17,17,17,17,30,0],[24,0,14,17,31,1,30,0],[14,17,14,16,30,17,30,0],[10,0,14,16,30,17,30,0],[3,0,14,16,30,17,30,0],[4,0,14,16,30,17,30,0],[0,14,17,1,17,14,16,12],
    [14,17,14,17,31,1,30,0],[10,0,14,17,31,1,30,0],[3,0,14,17,31,1,30,0],[5,0,2,2,2,2,2,0],[14,17,4,4,4,4,4,0],[3,0,2,2,2,2,2,0],[17,14,17,31,17,17,17,0],[4,0,14,17,31,17,17,0],
    [24,0,31,1,7,1,31,0],[0,0,10,20,30,5,30,0],[30,5,15,5,5,5,29,0],[14,17,14,17,17,17,14,0],[10,0,14,17,17,17,14,0],[3,0,14,17,17,17,14,0],[14,17,0,17,17,17,30,0],[3,0,17,17,17,17,30,0],
    [10,0,17,17,17,30,16,15],[17,14,17,17,17,17,14,0],[17,0,17,17,17,17,14,0],[0,0,14,25,21,19,14,4],[12,18,2,15,2,2,31,0],[14,17,25,21,19,17,14,0],[0,0,5,2,5,0,0,0],[8,20,4,14,4,4,5,2],
    [24,0,14,16,30,17,30,0],[3,0,1,1,1,1,1,0],[24,0,14,17,17,17,14,0],[24,0,17,17,17,17,30,0],[31,0,15,17,17,17,17,0],[31,0,17,19,21,25,17,0],[14,16,31,30,0,31,0,0],[14,17,17,14,0,31,0,0],
    [4,0,4,2,1,17,14,0],[0,30,45,37,43,30,0,0],[0,0,0,31,16,16,0,0],[17,9,8,4,18,10,25,0],[17,9,8,4,26,26,17,0],[0,1,0,1,1,1,1,0],[0,20,10,5,10,20,0,0],[0,5,10,20,10,5,0,0],
    [68,17,68,17,68,17,68,17],[170,85,170,85,170,85,170,85],[219,238,219,119,219,238,219,119],[24,24,24,24,24,24,24,24],[24,24,24,24,31,24,24,24],[24,24,31,24,31,24,24,24],[108,108,108,108,111,108,108,108],[0,0,0,0,127,108,108,108],
    [0,0,31,24,31,24,24,24],[108,108,111,96,111,108,108,108],[108,108,108,108,108,108,108,108],[0,0,127,96,111,108,108,108],[108,108,111,96,127,0,0,0],[108,108,108,108,127,0,0,0],[24,24,31,24,31,0,0,0],[0,0,0,0,31,24,24,24],
    [24,24,24,24,248,0,0,0],[24,24,24,24,255,0,0,0],[0,0,0,0,255,24,24,24],[24,24,24,24,248,24,24,24],[0,0,0,0,255,0,0,0],[24,24,24,24,255,24,24,24],[24,24,248,24,248,24,24,24],[108,108,108,108,236,108,108,108],
    [108,108,236,12,252,0,0,0],[0,0,252,12,236,108,108,108],[108,108,239,0,255,0,0,0],[0,0,255,0,239,108,108,108],[108,108,236,12,236,108,108,108],[0,0,255,0,255,0,0,0],[108,108,239,0,239,108,108,108],[24,24,255,0,255,0,0,0],
    [108,108,108,108,255,0,0,0],[0,0,255,0,255,24,24,24],[0,0,0,0,255,108,108,108],[108,108,108,108,252,0,0,0],[24,24,248,24,248,0,0,0],[0,0,248,24,248,24,24,24],[0,0,0,0,252,108,108,108],[108,108,108,108,255,108,108,108],
    [24,24,255,24,255,24,24,24],[24,24,24,24,31,0,0,0],[0,0,0,0,248,24,24,24],[255,255,255,255,255,255,255,255],[0,0,0,0,255,255,255,255],[15,15,15,15,15,15,15,15],[240,240,240,240,240,240,240,240],[255,255,255,255,0,0,0,0],
    [0,0,110,59,19,59,110,0],[0,30,51,31,51,31,3,3],[0,63,51,3,3,3,3,0],[0,127,54,54,54,54,54,0],[63,51,6,12,6,51,63,0],[0,0,126,27,27,27,14,0],[0,102,102,102,102,62,6,3],[0,110,59,24,24,24,24,0],
    [63,12,30,51,51,30,12,63],[28,54,99,127,99,54,28,0],[28,54,99,99,54,54,119,0],[56,12,24,62,51,51,30,0],[0,0,126,219,219,126,0,0],[96,48,126,219,219,126,6,3],[28,6,3,31,3,6,28,0],[30,51,51,51,51,51,51,0],
    [0,63,0,63,0,63,0,0],[12,12,63,12,12,0,63,0],[6,12,24,12,6,0,63,0],[24,12,6,12,24,0,63,0],[112,216,216,24,24,24,24,24],[24,24,24,24,24,27,27,14],[12,12,0,63,0,12,12,0],[0,110,59,0,110,59,0,0],
    [28,54,54,28,0,0,0,0],[0,0,0,24,24,0,0,0],[0,0,0,0,24,0,0,0],[240,48,48,48,55,54,60,56],[30,54,54,54,54,0,0,0],[14,24,12,6,30,0,0,0],[0,0,60,60,60,60,0,0],[0,0,0,0,0,0,0,0],
];

pub(super) fn native(class:&str)->bool{matches!(class,FONT|MAP_FONT|SPRITE)}

pub(super) fn assignable(name:&str,target:&str)->bool{name==FONT&&target==MAP_FONT}

fn glyph_char(index:usize)->char{
    if (32..32+CHARS.chars().count()).contains(&index){CHARS.chars().nth(index-32).unwrap_or(' ')}
    else{char::from_u32(index as u32).unwrap_or('\0')}
}

fn glyph(ch:char)->Option<(usize,Vec<bool>)>{
    let index=(1..GLYPHS.len()).rev().find(|&index|glyph_char(index)==ch)?;
    if ch==' '{return Some((SPACE,vec![false;SPACE*8]));}
    let rows=GLYPHS[index];
    let width=rows.iter().flat_map(|row|(0..8).filter(move|column|row&(1<<column)!=0)).max().unwrap_or(0)+1;
    let data=rows.iter().flat_map(|row|(0..width).map(move|column|row&(1<<column)!=0)).collect();
    Some((width,data))
}

fn invalid(message:&str)->Fault{Fault::new("java/lang/IllegalArgumentException",message)}

impl Execution<'_>{
    pub(super) fn font_field(&mut self,field:Member<'_>)->Result<Option<Value>>{
        if field.class!=FONT||field.name!="Font"{return Ok(None);}
        let font=self.named(FONT,"Font")?;
        if self.field(font,"builtIn")==Value::Null{
            self.object_mut(font)?.data=Data::Map(Vec::new());
            self.put(font,"builtIn",true.into())?;
            self.put(font,"malleable",false.into())?;
        }
        Ok(Some(font))
    }

    fn sprite(&mut self,width:usize,data:Vec<bool>)->Result<Value>{
        let pixels=self.allocate("[Z",Data::Values(data.into_iter().map(|pixel|Value::Int(pixel.into())).collect()))?;
        let sprite=self.allocate(SPRITE,Data::Empty)?;
        self.put(sprite,"width",Value::Int(width as i32))?;
        self.put(sprite,"height",Value::Int(HEIGHT))?;
        self.put(sprite,"data",pixels)?;
        Ok(sprite)
    }

    pub(super) fn font_char(&mut self,font:Value,ch:char)->Result<Value>{
        let key=Value::Int(ch as i32);
        if let Data::Map(entries)=&self.object(font)?.data&&let Some((_,sprite))=entries.iter().find(|(k,_)|*k==key){return Ok(*sprite);}
        if !self.field(font,"builtIn").truth(){return Ok(Value::Null);}
        let Some((width,data))=glyph(ch) else{return Ok(Value::Null)};
        let sprite=self.sprite(width,data)?;
        if let Data::Map(entries)=&mut self.object_mut(font)?.data{entries.push((key,sprite));}
        Ok(sprite)
    }

    fn font_valid(&mut self,font:Value,text:&str)->Result<bool>{
        for ch in text.chars(){
            if ch=='§'||ch=='\n'{continue;}
            if self.font_char(font,ch)?==Value::Null{return Ok(false);}
        }
        Ok(true)
    }

    fn font_width(&mut self,font:Value,text:&str)->Result<i32>{
        if !self.font_valid(font,text)?{return Err(invalid("text contains invalid characters"));}
        let chars:Vec<char>=text.chars().collect();
        if chars.is_empty(){return Ok(0);}
        let mut width=0;
        let mut index=0;
        while index<chars.len(){
            if chars[index]=='§'{
                index=chars[index..].iter().position(|&c|c==';').map(|end|index+end)
                    .ok_or_else(||invalid("Text contains unterminated color string"))?+1;
                continue;
            }
            let sprite=self.font_char(font,chars[index])?;
            width+=self.field(sprite,"width").int()?;
            index+=1;
        }
        Ok(width+text.encode_utf16().count() as i32-1)
    }

    pub(super) fn font_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        let value=match (m.class,m.name){
            (SPRITE,"<init>")=>{
                let (width,height,data)=(first()?.int()?,arg(args,1)?.int()?,arg(args,2)?);
                if usize::try_from(width*height).ok()!=Some(self.object(data)?.data.array_len()?){
                    return Err(invalid("size of data does not match dimensions"));
                }
                self.put(this,"width",Value::Int(width))?;
                self.put(this,"height",Value::Int(height))?;
                self.put(this,"data",data)?;
                Value::Null
            }
            (SPRITE,"getWidth"|"getHeight")=>self.field(this,if m.name=="getWidth"{"width"}else{"height"}),
            (SPRITE,"get")=>{
                let (row,column)=(first()?.int()?,arg(args,1)?.int()?);
                let (width,height)=(self.field(this,"width").int()?,self.field(this,"height").int()?);
                if row<0||column<0||row>=height||column>=width{false.into()}
                else{self.object(self.field(this,"data"))?.data.array_get((row*width+column) as usize)?}
            }
            (FONT|MAP_FONT,"<init>")=>{
                self.object_mut(this)?.data=Data::Map(Vec::new());
                self.put(this,"builtIn",(m.class==FONT).into())?;
                self.put(this,"malleable",true.into())?;
                Value::Null
            }
            (_,"setChar")=>{
                if !self.field(this,"malleable").truth(){return Err(Fault::new("java/lang/IllegalStateException","this font is not malleable"));}
                let key=Value::Int(first()?.int()?);
                let sprite=arg(args,1)?;
                if let Data::Map(entries)=&mut self.object_mut(this)?.data{
                    entries.retain(|(k,_)|*k!=key);
                    entries.push((key,sprite));
                }
                Value::Null
            }
            (_,"getChar")=>{
                let ch=char::from_u32(first()?.int()? as u32).unwrap_or('\0');
                self.font_char(this,ch)?
            }
            (_,"getHeight")=>{
                let custom=match &self.object(this)?.data{Data::Map(entries)=>entries.iter().map(|(_,sprite)|*sprite).collect(),_=>Vec::new()};
                let mut height=if self.field(this,"builtIn").truth(){HEIGHT}else{0};
                for sprite in custom{height=height.max(self.field(sprite,"height").int()?);}
                Value::Int(height)
            }
            (_,"isValid"|"getWidth")=>{
                let text=self.text(first()?)?.to_owned();
                if m.name=="isValid"{self.font_valid(this,&text)?.into()}else{Value::Int(self.font_width(this,&text)?)}
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
