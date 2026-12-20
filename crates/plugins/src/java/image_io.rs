mod gif;
mod reader;
mod raster;

use std::io::Cursor;
use image::{DynamicImage,ImageFormat,ImageReader,Limits,RgbaImage};
use super::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const IO:&str="javax/imageio/ImageIO";
pub(super) const IMAGE:&str="java/awt/image/BufferedImage";
pub(super) const MODEL:&str="java/awt/image/ColorModel";
const GRAPHICS:&str="java/awt/Graphics2D";
const REGISTRY:&str="javax/imageio/spi/IIORegistry";
const SPI:&str="javax/imageio/spi/ImageReaderSpi";
const SPI_FIELDS:[&str;18]=["VendorName","Version","FormatNames","FileSuffixes","MIMETypes","PluginClassName","InputTypes","ImageWriterSpiNames","StandardStreamMetadataFormatSupported","NativeStreamMetadataFormatName","NativeStreamMetadataFormatClassName","ExtraStreamMetadataFormatNames","ExtraStreamMetadataFormatClassNames","StandardImageMetadataFormatSupported","NativeImageMetadataFormatName","NativeImageMetadataFormatClassName","ExtraImageMetadataFormatNames","ExtraImageMetadataFormatClassNames"];
const READER:&str="javax/imageio/ImageReader";
pub(super) const IN_STREAM:&str="javax/imageio/stream/ImageInputStream";
pub(super) const WRITER:&str="javax/imageio/ImageWriter";
pub(super) const WRITE_PARAM:&str="javax/imageio/ImageWriteParam";
pub(super) const IIO_IMAGE:&str="javax/imageio/IIOImage";
pub(super) const OUT_STREAM:&str="javax/imageio/stream/ImageOutputStream";
const MAX_PIXELS:usize=4_194_304;

pub(super) fn native(class:&str)->bool{
    raster::native(class)||matches!(class,"java/awt/Point"|"java/awt/Composite"|"java/awt/AlphaComposite"|reader::PARAM|reader::METADATA|IN_STREAM|GRAPHICS|"java/awt/Graphics"|"java/awt/RenderingHints"|"java/awt/RenderingHints$Key"|SPI|"javax/imageio/spi/ImageReaderWriterSpi"|"javax/imageio/spi/IIOServiceProvider"|REGISTRY|IO|IMAGE|MODEL|READER|WRITER|WRITE_PARAM|IIO_IMAGE|OUT_STREAM)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    raster::assignable(name,target)||matches!((name,target),("java/awt/AlphaComposite","java/awt/Composite")|(GRAPHICS,"java/awt/Graphics")|(SPI,"javax/imageio/spi/ImageReaderWriterSpi"|"javax/imageio/spi/IIOServiceProvider")|(IMAGE,"java/awt/Image"|"java/awt/image/RenderedImage")|(OUT_STREAM|IN_STREAM,"java/io/Closeable"|"java/lang/AutoCloseable"))
}

pub(super) fn rgb_hsb(r:i32,g:i32,b:i32)->[f32;3]{
    let high=r.max(g).max(b);
    let low=r.min(g).min(b);
    let brightness=high as f32/255.0;
    if high==0||high==low{return [0.0,0.0,brightness];}
    let delta=(i64::from(high)-i64::from(low)) as f32;
    let distance=|channel| (i64::from(high)-i64::from(channel)) as f32/delta;
    let hue=if high==r{distance(b)-distance(g)}else if high==g{2.0+distance(r)-distance(b)}else{4.0+distance(g)-distance(r)};
    let hue=hue/6.0;
    [if hue<0.0{hue+1.0}else{hue},delta/high as f32,brightness]
}

pub(super) fn hsb_rgb(hue:f32,saturation:f32,brightness:f32)->i32{
    let h=(hue-hue.floor())*6.0;
    let f=h-h.floor();
    let p=brightness*(1.0-saturation);
    let q=brightness*(1.0-saturation*f);
    let t=brightness*(1.0-saturation*(1.0-f));
    let (r,g,b)=match h as i32{
        0=>(brightness,t,p),1=>(q,brightness,p),2=>(p,brightness,t),
        3=>(p,q,brightness),4=>(t,p,brightness),_=>(brightness,p,q)
    };
    let channel=|c:f32|(c*255.0+0.5) as i32;
    -16777216|(channel(r)<<16)|(channel(g)<<8)|channel(b)
}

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
    let Some(format)=image::guess_format(input).ok().filter(reader::supported)else{return Ok(None)};
    if format==ImageFormat::Gif{return Ok(gif::decode_frames(input,true)?.frames.pop().map(|frame|frame.image));}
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
        let raw=self.image_pixels(image,64,64)?;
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

    fn image_layout(&self,image:Value)->Result<(Value,usize,usize)>{
        let root=match self.field(image,"raster"){Value::Null=>image,root=>root};
        let offset=self.field(image,"offset").int().unwrap_or_default() as usize;
        Ok((root,offset,self.field(root,"width").int()? as usize))
    }

    pub(crate) fn image_pixels(&self,image:Value,width:u32,height:u32)->Result<RgbaImage>{
        let (root,start,stride)=self.image_layout(image)?;
        let mut data=Vec::with_capacity(pixels(width,height)?*4);
        let array=self.field(root,"argb");
        if array==Value::Null{
            let source=self.bytes(root)?;
            for row in 0..height as usize{
                let at=(start+row*stride)*4;
                data.extend_from_slice(source.get(at..at+width as usize*4).ok_or_else(bounds)?);
            }
        }else{
            let source=&self.object(array)?.data;
            let opaque=self.opaque_image(image);
            for row in 0..height as usize{
                let at=start+row*stride;
                for index in at..at+width as usize{
                    let [a,r,g,b]=source.array_get(index)?.int()?.to_be_bytes();
                    data.extend_from_slice(&[r,g,b,if opaque{255}else{a}]);
                }
            }
        }
        RgbaImage::from_raw(width,height,data).ok_or_else(bounds)
    }

    fn pixel(&mut self,image:Value,x:i32,y:i32,replace:Option<i32>)->Result<i32>{
        let w=self.field(image,"width").int()?;
        let h=self.field(image,"height").int()?;
        if !(0..w).contains(&x)||!(0..h).contains(&y){return Err(bounds());}
        let (root,start,stride)=self.image_layout(image)?;
        let index=start+y as usize*stride+x as usize;
        let no_alpha=self.opaque_image(image);
        let array=self.field(root,"argb");
        if array!=Value::Null{
            let data=&mut self.object_mut(array)?.data;
            if let Some(value)=replace{data.array_set(index,Value::Int(value))?;}
            let value=data.array_get(index)?.int()?;
            return Ok(if no_alpha{value|!0xffffff}else{value});
        }
        let offset=index*4;
        let Data::Bytes(bytes)=&mut self.object_mut(root)?.data else{return Err(bounds())};
        let pixel=bytes.get_mut(offset..offset+4).ok_or_else(bounds)?;
        if let Some(value)=replace{
            let [a,r,g,b]=value.to_be_bytes();
            pixel.copy_from_slice(&[r,g,b,if no_alpha{255}else{a}]);
        }
        Ok(i32::from_be_bytes([if no_alpha{255}else{pixel[3]},pixel[0],pixel[1],pixel[2]]))
    }

    fn encode_buffered(&mut self,image:Value,format:ImageFormat)->Result<Vec<u8>>{
        let width=self.field(image,"width").int()? as u32;
        let height=self.field(image,"height").int()? as u32;
        self.charge(pixels(width,height)?/4)?;
        let raw=self.image_pixels(image,width,height)?;
        encode(raw,format)
    }

    fn write_image_bytes(&mut self,output:Value,bytes:&[u8])->Result<()>{
        let target=if self.vm.heap.class(output).ok()==Some(OUT_STREAM){self.field(output,"target")}else{output};
        if self.vm.heap.class(target)?=="java/io/File"{self.write_file(&self.file_path(target)?,bytes)?;}
        else{self.stream_write(target,bytes)?;}
        Ok(())
    }

    pub(crate) fn resize_map_image(&mut self,source:Value)->Result<Value>{
        self.scale_image(source,128,128,1)
    }

    fn scale_image(&mut self,source:Value,width:i32,height:i32,hints:i32)->Result<Value>{
        let sw=self.field(source,"width").int()?;
        let sh=self.field(source,"height").int()?;
        let scaled=|n:i32,num:i32,den:i32| (i64::from(n)*i64::from(num)/i64::from(den)).max(1) as u32;
        let (w,h)=match (width,height){
            (..0,..0)=>(sw as u32,sh as u32),
            (..0,h)=>(scaled(h,sw,sh),h as u32),
            (w,..0)=>(w as u32,scaled(w,sh,sw)),
            (w,h)=>(w as u32,h as u32),
        };
        self.charge(pixels(w,h)?+pixels(sw as u32,sh as u32)?)?;
        let mut image=self.image_pixels(source,sw as u32,sh as u32)?;
        if self.opaque_image(source){for pixel in image.pixels_mut(){pixel[3]=255;}}
        if (w,h)!=image.dimensions(){
            image=if hints&(4|16)!=0{
                self.charge((w as usize*sh as usize+sw as usize*h as usize)/4)?;
                raster::area_average(&image,w,h)
            }else{
                image::imageops::resize(&image,w,h,image::imageops::FilterType::Nearest)
            };
        }
        let result=self.allocate(IMAGE,Data::Bytes(image.into_raw()))?;
        self.set_image_size(result,w,h,2)?;
        Ok(result)
    }

    fn draw_buffered(&mut self,graphics:Value,args:&[Value])->Result<Value>{
        let target=self.field(graphics,"image");
        let source=arg(args,0)?;
        if source==Value::Null||target==Value::Null{return Ok(false.into());}
        let (mut x,mut y)=(arg(args,1)?.int()?,arg(args,2)?.int()?);
        let dimensions=|image|->Result<(u32,u32)>{Ok((self.field(image,"width").int()? as u32,self.field(image,"height").int()? as u32))};
        let (sw,sh)=dimensions(source)?;
        let (tw,th)=dimensions(target)?;
        let (mut left,mut top,mut right,mut bottom)=(0,0,sw as i32,sh as i32);
        let (dx,dy)=match args.len(){
            10=>{
                (left,top,right,bottom)=(args[5].int()?,args[6].int()?,args[7].int()?,args[8].int()?);
                (args[3].int()?,args[4].int()?)
            }
            6=>(x.saturating_add(args[3].int()?),y.saturating_add(args[4].int()?)),
            _=>(x.saturating_add(sw as i32),y.saturating_add(sh as i32))
        };
        let (width,height)=(x.abs_diff(dx),y.abs_diff(dy));
        let (crop_w,crop_h)=(left.abs_diff(right),top.abs_diff(bottom));
        if crop_w==0||crop_h==0{return Ok(true.into());}
        if width==0||height==0{return Ok(true.into());}
        let count=pixels(width,height)?;
        if self.text(self.field(graphics,"composite")).is_ok_and(|rule|rule=="Clear"){
            self.fill_rect(target,[x.min(dx),y.min(dy),width as i32,height as i32],0,false)?;
            return Ok(true.into());
        }
        self.charge(count+pixels(sw,sh)?+pixels(tw,th)?)?;
        let mut src=self.image_pixels(source,sw,sh)?;
        if self.opaque_image(source){for pixel in src.pixels_mut(){pixel[3]=255;}}
        if args.len()==10{
            self.charge(pixels(crop_w,crop_h)?)?;
            let mut cropped=RgbaImage::new(crop_w,crop_h);
            image::imageops::overlay(&mut cropped,&src,-i64::from(left.min(right)),-i64::from(top.min(bottom)));
            src=cropped;
        }
        if (left>right)!=(x>dx){image::imageops::flip_horizontal_in_place(&mut src);}
        if (top>bottom)!=(y>dy){image::imageops::flip_vertical_in_place(&mut src);}
        x=x.min(dx);
        y=y.min(dy);
        if width!=crop_w||height!=crop_h{
            let filter=match self.text(self.field(graphics,"KEY_INTERPOLATION")).unwrap_or_default(){
                "VALUE_INTERPOLATION_BICUBIC"=>image::imageops::FilterType::CatmullRom,
                "VALUE_INTERPOLATION_BILINEAR"=>image::imageops::FilterType::Triangle,
                _=>image::imageops::FilterType::Nearest
            };
            src=image::imageops::resize(&src,width,height,filter);
        }
        let mut dest=self.image_pixels(target,tw,th)?;
        if self.opaque_image(target){for pixel in dest.pixels_mut(){pixel[3]=255;}}
        match self.text(self.field(graphics,"composite")).unwrap_or_default(){
            "Src"=>image::imageops::replace(&mut dest,&src,i64::from(x),i64::from(y)),
            _=>image::imageops::overlay(&mut dest,&src,i64::from(x),i64::from(y)),
        }
        self.write_pixels(target,&dest)?;
        Ok(true.into())
    }

    pub(super) fn image_io(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let first=||arg(args,0);
        let int=|i|arg(args,i)?.int();
        if (raster::native(m.class)||matches!(m.class,IMAGE|GRAPHICS|"java/awt/Graphics"))
            &&let Some(value)=self.raster_api(m,this,args)?{return Ok(Some(value));}
        let value=match (m.class,m.name){
            (SPI,"<init>")=>{
                if !args.is_empty(){
                    for i in [0,1,2,5,6]{
                        let v=arg(args,i)?;
                        if v==Null||matches!(i,2|6)&&self.vm.heap.values(v)?.is_empty(){
                            return Err(Fault::new("java/lang/IllegalArgumentException",SPI_FIELDS[i]));
                        }
                    }
                    for (key,&v) in SPI_FIELDS.into_iter().zip(args){self.put(this,key,v)?;}
                }
                Null
            }
            (SPI|"javax/imageio/spi/ImageReaderWriterSpi"|"javax/imageio/spi/IIOServiceProvider",name)
                if let Some(key)=name.strip_prefix("get").or_else(||name.strip_prefix("is"))&&SPI_FIELDS.contains(&key)=>self.field(this,key),
            (REGISTRY,"getDefaultInstance")=>self.named(REGISTRY,"default")?,
            (REGISTRY,"registerServiceProvider"|"deregisterServiceProvider")=>{
                let provider=first()?;
                let class=self.vm.heap.class(provider)?.to_owned();
                let old=self.field(this,&class);
                let register=m.name=="registerServiceProvider";
                if register||old==provider{self.put(this,&class,if register{provider}else{Null})?;}
                if m.result()=="V"{Null}else{(if register{old==Null}else{old==provider}).into()}
            }
            (REGISTRY,"getServiceProviderByClass")=>self.field(this,self.text(first()?)?),
            (IO,"setUseCache"|"getUseCache")=>{
                let state=self.named(IO,"options")?;
                if m.name=="setUseCache"{self.put(state,"useCache",first()?)?;Null}else{(self.field(state,"useCache")!=Int(0)).into()}
            }
            (READER|reader::PARAM|reader::METADATA|IN_STREAM|"java/awt/Point",_)=>return self.image_reader_api(m,this,args),
            (_,"close") if self.vm.heap.class(this).ok()==Some(IN_STREAM)=>return self.image_reader_api(Member::new(IN_STREAM,m.name,m.descriptor),this,args),
            (IO,"createImageInputStream")=>{
                let bytes=self.image_input(first()?)?;
                self.stream(IN_STREAM,bytes)?
            }
            (IO,"getImageReaders")=>self.image_readers(first()?)?,
            (IO,"getImageReadersByFormatName"|"getImageWritersByFormatName")=>{
                let name=self.text(first()?)?.to_ascii_lowercase();
                let mut items=Vec::new();
                let reading=m.name=="getImageReadersByFormatName";
                if ImageFormat::from_extension(&name).is_some_and(|f|if reading{reader::supported(&f)}else{f.writing_enabled()}){
                    items.push(self.allocate(if reading{READER}else{WRITER},Data::Text(name))?);
                }
                self.iterator_of(items)?
            }
            (IO,"createImageOutputStream")=>{
                let stream=self.new_object(OUT_STREAM)?;
                self.put(stream,"target",first()?)?;
                stream
            }
            (IO,"getReaderFileSuffixes"|"getWriterFileSuffixes"|"getReaderFormatNames"|"getWriterFormatNames"
                |"getReaderMIMETypes"|"getWriterMIMETypes")=>{
                let mut names=Vec::new();
                for format in ImageFormat::all().filter(|f|if m.name.starts_with("getReader"){reader::supported(f)}else{f.writing_enabled()}){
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
                let bytes=self.image_input(first()?)?;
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
                let bytes=self.encode_buffered(image,format)?;
                self.write_image_bytes(arg(args,2)?,&bytes)?;
                true.into()
            }
            (IIO_IMAGE,"<init>")=>{self.put(this,"image",first()?)?;Null}
            (IIO_IMAGE,"getRenderedImage")=>self.field(this,"image"),
            (WRITER,"setOutput")=>{self.put(this,"output",first()?)?;Null}
            (WRITER,"getOutput")=>self.field(this,"output"),
            (WRITER,"dispose"|"reset")=>Null,
            (WRITER,"getDefaultWriteParam")=>{
                let param=self.new_object(WRITE_PARAM)?;
                self.put(param,"compressionMode",Int(1))?;
                self.put(param,"compressionQuality",Value::Float(1.0))?;
                let default_ty=if matches!(self.text(this)?.to_ascii_lowercase().as_str(),"jpg"|"jpeg"){"JPEG"}else{"Deflate"};
                let ty=self.string(default_ty)?;
                self.put(param,"compressionType",ty)?;
                param
            }
            (WRITER,"write")=>{
                let iio=if args.len()==1{first()?}else{arg(args,1)?};
                let image=if self.vm.heap.class(iio).ok()==Some(IIO_IMAGE){self.field(iio,"image")}else{iio};
                let format_name=self.text(this)?.to_ascii_lowercase();
                let format=ImageFormat::from_extension(&format_name).filter(ImageFormat::writing_enabled).ok_or_else(||invalid("unsupported image format"))?;
                let bytes=self.encode_buffered(image,format)?;
                self.write_image_bytes(self.field(this,"output"),&bytes)?;
                Null
            }
            (WRITE_PARAM,"canWriteCompressed")=>true.into(),
            (WRITE_PARAM,"getCompressionTypes")=>{
                let ty=match self.object(this)?.get("compressionType"){
                    Some(v) if v!=Null=>self.text(v)?.to_owned(),
                    _=>"Deflate".into(),
                };
                self.strings_array(vec![ty])?
            }
            (WRITE_PARAM,"getCompressionType")=>self.object(this)?.get("compressionType").unwrap_or(Null),
            (WRITE_PARAM,"setCompressionType")=>{self.put(this,"compressionType",first()?)?;Null}
            (WRITE_PARAM,"setCompressionMode")=>{self.put(this,"compressionMode",first()?)?;Null}
            (WRITE_PARAM,"getCompressionMode")=>self.field(this,"compressionMode"),
            (WRITE_PARAM,"setCompressionQuality")=>{self.put(this,"compressionQuality",first()?)?;Null}
            (WRITE_PARAM,"getCompressionQuality")=>self.field(this,"compressionQuality"),
            (_,"close"|"flush") if self.vm.heap.class(this).ok()==Some(OUT_STREAM)=>{
                let target=self.field(this,"target");
                if target!=Null&&self.vm.heap.class(target).ok()!=Some("java/io/File"){
                    self.virtual_call(target,m.name,"()V",&[])?;
                }
                Null
            }
            (IMAGE,"createGraphics"|"getGraphics")=>{
                let graphics=self.new_object(GRAPHICS)?;
                self.put(graphics,"image",this)?;
                graphics
            }
            (IMAGE|"java/awt/Image","getScaledInstance")=>self.scale_image(this,int(0)?,int(1)?,int(2)?)?,
            (IMAGE|"java/awt/Image","flush")=>Null,
            (GRAPHICS,"setComposite")=>{self.put(this,"composite",first()?)?;Null}
            (GRAPHICS,"getComposite")=>{
                let composite=self.field(this,"composite");
                if composite==Null{self.named("java/awt/AlphaComposite","SrcOver")?}else{composite}
            }
            (GRAPHICS,"setRenderingHint")=>{
                let key=self.text(first()?)?.to_owned();
                self.put(this,&key,arg(args,1)?)?;
                Null
            }
            (GRAPHICS|"java/awt/Graphics","drawImage") if matches!(args.len(),4|6|10)=>self.draw_buffered(this,args)?,
            (GRAPHICS|"java/awt/Graphics","dispose")=>{self.put(this,"image",Null)?;Null}
            (IMAGE,"getSubimage")=>{
                let (x,y,w,h)=(int(0)?,int(1)?,int(2)?,int(3)?);
                if x<0||y<0||w<=0||h<=0||x>self.field(this,"width").int()?-w||y>self.field(this,"height").int()?-h{
                    return Err(Fault::new("java/awt/image/RasterFormatException","subimage outside raster"));
                }
                let (root,start,stride)=self.image_layout(this)?;
                let image=self.new_object(IMAGE)?;
                self.set_image_size(image,w as u32,h as u32,self.field(this,"imageType").int()?)?;
                self.put(image,"raster",root)?;
                self.put(image,"offset",Int((start+y as usize*stride+x as usize) as i32))?;
                image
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
                        let input=if set{Some(self.object(array)?.data.array_get(index)?.int()?)}else{None};
                        let value=self.pixel(this,x.saturating_add(col),y.saturating_add(row),input)?;
                        if !set{self.object_mut(array)?.data.array_set(index,Int(value))?;}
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
