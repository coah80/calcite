use std::io::Cursor;
use image::{DynamicImage,ImageFormat,ImageReader,Limits,RgbaImage};
use super::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const IO:&str="javax/imageio/ImageIO";
pub(super) const IMAGE:&str="java/awt/image/BufferedImage";
pub(super) const MODEL:&str="java/awt/image/ColorModel";
const MAX_PIXELS:usize=4_194_304;

fn bounds()->Fault{
    Fault::new("java/lang/ArrayIndexOutOfBoundsException","pixel outside image")
}

fn invalid(e:impl ToString)->Fault{
    Fault::new("javax/imageio/IIOException",e.to_string())
}

fn pixels(width:u32,height:u32)->Result<usize>{
    if width==0||height==0||width>8192||height>8192||width as usize*height as usize>MAX_PIXELS{
        return Err(invalid("image dimensions outside limits"));
    }
    Ok(width as usize*height as usize)
}

fn decode(input:&[u8])->Result<Option<RgbaImage>>{
    let Some(format)=image::guess_format(input).ok().filter(ImageFormat::reading_enabled)else{return Ok(None)};
    let reader=||ImageReader::with_format(Cursor::new(input),format);
    let (width,height)=reader().into_dimensions().map_err(invalid)?;
    pixels(width,height)?;
    let mut decoder=reader();
    let mut limits=Limits::default();
    limits.max_image_width=Some(8192);
    limits.max_image_height=Some(8192);
    limits.max_alloc=Some(32<<20);
    decoder.limits(limits);
    Ok(Some(decoder.decode().map_err(invalid)?.into_rgba8()))
}

fn encode(image:RgbaImage,format:ImageFormat)->Result<Vec<u8>>{
    let mut cursor=Cursor::new(Vec::new());
    let image=if format==ImageFormat::Jpeg{
        DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(image).into_rgb8())
    }else{DynamicImage::ImageRgba8(image)};
    image.write_to(&mut cursor,format).map_err(invalid)?;
    Ok(cursor.into_inner())
}

impl Execution<'_>{
    pub(crate) fn icon_data(&self,image:Value)->Result<String>{
        let width=self.field(image,"width").int()?;
        let height=self.field(image,"height").int()?;
        if (width,height)!=(64,64){return Err(Fault::new("java/lang/IllegalArgumentException","server icons must be 64x64"));}
        let raw=RgbaImage::from_raw(64,64,self.bytes(image)?.to_vec()).ok_or_else(bounds)?;
        let bytes=encode(raw,ImageFormat::Png)?;
        Ok(format!("data:image/png;base64,{}",calcite_java_core::base64::encode(&bytes)))
    }

    fn set_image_size(&mut self,image:Value,width:u32,height:u32,kind:i32)->Result<()>{
        self.put(image,"width",Value::Int(width as i32))?;
        self.put(image,"height",Value::Int(height as i32))?;
        let model=self.named(MODEL,&kind.to_string())?;
        self.put(model,"imageType",Value::Int(kind))?;
        self.put(image,"colorModel",model)?;
        self.put(image,"imageType",Value::Int(kind))
    }

    fn opaque_image(&self,image:Value)->bool{
        matches!(self.field(image,"imageType"),Value::Int(1|4|5|8|9|10|11|12|13))
    }

    fn pixel(&mut self,image:Value,x:i32,y:i32,replace:Option<i32>)->Result<i32>{
        let w=self.field(image,"width").int()?;
        let h=self.field(image,"height").int()?;
        if !(0..w).contains(&x)||!(0..h).contains(&y){return Err(bounds());}
        let offset=(y as usize*w as usize+x as usize)*4;
        let no_alpha=self.opaque_image(image);
        let Data::Bytes(bytes)=&mut self.object_mut(image)?.data else{return Err(bounds())};
        let pixel=bytes.get_mut(offset..offset+4).ok_or_else(bounds)?;
        if let Some(value)=replace{
            let [a,r,g,b]=value.to_be_bytes();
            pixel.copy_from_slice(&[r,g,b,if no_alpha{255}else{a}]);
        }
        Ok(i32::from_be_bytes([if no_alpha{255}else{pixel[3]},pixel[0],pixel[1],pixel[2]]))
    }

    pub(super) fn image_io(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let first=||arg(args,0);
        let int=|i|arg(args,i)?.int();
        let value=match (m.class,m.name){
            (IO,"setUseCache"|"getUseCache")=>{
                let state=self.named(IO,"options")?;
                if m.name=="setUseCache"{self.put(state,"useCache",first()?)?;Null}else{(self.field(state,"useCache")!=Int(0)).into()}
            }
            (IO,"getReaderFileSuffixes"|"getWriterFileSuffixes"|"getReaderFormatNames"|"getWriterFormatNames"
                |"getReaderMIMETypes"|"getWriterMIMETypes")=>{
                let mut names=Vec::new();
                for format in ImageFormat::all().filter(|f|if m.name.starts_with("getReader"){f.reading_enabled()}else{f.writing_enabled()}){
                    if m.name.ends_with("MIMETypes"){names.push(format.to_mime_type().to_owned());}
                    else{
                        for name in format.extensions_str(){
                            names.push((*name).into());
                            if m.name.ends_with("FormatNames"){names.push(name.to_ascii_uppercase());}
                        }
                    }
                }
                self.strings_array(names)?
            }
            (IO,"read")=>{
                let input=first()?;
                let bytes=match self.vm.heap.class(input)?{
                    "java/io/File"=>self.read_file(&self.file_path(input)?)?,
                    "java/net/URL"=>{
                        let stream=self.virtual_call(input,"openStream","()Ljava/io/InputStream;",&[])?;
                        self.remaining_bytes(stream)?
                    }
                    _=>self.remaining_bytes(input)?,
                };
                self.charge(bytes.len()/8)?;
                let Some(image)=decode(&bytes)?else{return Ok(Some(Null))};
                let (w,h)=image.dimensions();
                self.charge(pixels(w,h)?/4)?;
                let object=self.allocate(IMAGE,Data::Bytes(image.into_raw()))?;
                self.set_image_size(object,w,h,2)?;
                object
            }
            (IO,"write")=>{
                let image=first()?;
                let Some(format)=ImageFormat::from_extension(self.text(arg(args,1)?)?).filter(ImageFormat::writing_enabled)else{return Ok(Some(false.into()))};
                let width=self.field(image,"width").int()? as u32;
                let height=self.field(image,"height").int()? as u32;
                self.charge(pixels(width,height)?/4)?;
                let raw=RgbaImage::from_raw(width,height,self.bytes(image)?.to_vec()).ok_or_else(bounds)?;
                let bytes=encode(raw,format)?;
                let output=arg(args,2)?;
                if self.vm.heap.class(output)?=="java/io/File"{self.write_file(&self.file_path(output)?,&bytes)?;}
                else{self.stream_write(output,&bytes)?;}
                true.into()
            }
            (IMAGE,"<init>")=>{
                let (w,h)=(int(0)? as u32,int(1)? as u32);
                let size=pixels(w,h)?*4;
                self.vm.heap.reserve(size)?;
                self.object_mut(this)?.data=Data::Bytes(vec![0;size]);
                self.set_image_size(this,w,h,int(2)?)?;
                Null
            }
            (_,"getWidth")=>self.field(this,"width"),
            (_,"getHeight")=>self.field(this,"height"),
            (IMAGE,"getColorModel")=>self.field(this,"colorModel"),
            (MODEL,"hasAlpha")=>(!self.opaque_image(this)).into(),
            (MODEL|IMAGE,"isAlphaPremultiplied")=>matches!(self.field(this,"imageType"),Int(3|7)).into(),
            (IMAGE|MODEL,"getTransparency")=>Int(if self.opaque_image(this){1}else{3}),
            (IMAGE,"getType")=>self.field(this,"imageType"),
            (IMAGE,"getRGB"|"setRGB") if args.len()==7=>{
                let (x,y,w,h)=(int(0)?,int(1)?,int(2)?,int(3)?);
                let (offset,stride)=(int(5)?,int(6)?);
                self.charge(pixels(w as u32,h as u32)?)?;
                let set=m.name=="setRGB";
                let mut array=arg(args,4)?;
                if !set&&array==Null{
                    let size=h.checked_mul(stride).and_then(|n|n.checked_add(offset)).ok_or_else(bounds)?;
                    array=self.array("[I",&[Int(size)])?;
                }
                for row in 0..h{
                    for col in 0..w{
                        let index=(i64::from(offset)+i64::from(row)*i64::from(stride)+i64::from(col)) as usize;
                        let input=if set{Some(self.vm.heap.values(array)?.get(index).ok_or_else(bounds)?.int()?)}else{None};
                        let value=self.pixel(this,x.saturating_add(col),y.saturating_add(row),input)?;
                        if !set{*self.vm.heap.values_mut(array)?.get_mut(index).ok_or_else(bounds)?=Int(value);}
                    }
                }
                if set{Null}else{array}
            }
            (IMAGE,"getRGB")=>Int(self.pixel(this,int(0)?,int(1)?,None)?),
            (IMAGE,"setRGB")=>{self.pixel(this,int(0)?,int(1)?,Some(int(2)?))?;Null}
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn rgba_png_round_trip_and_limits(){
        let image=RgbaImage::from_raw(2,1,vec![4,5,6,7,255,0,0,200]).unwrap();
        let png=encode(image.clone(),ImageFormat::Png).unwrap();
        assert_eq!(decode(&png).unwrap(),Some(image));
        assert!(pixels(4096,4096).is_err());
        assert!(decode(b"not image data").unwrap().is_none());
    }
}
