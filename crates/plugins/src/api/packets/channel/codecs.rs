use super::{Execution,Member,Result,Value,IN_ADAPTER,OUT_ADAPTER,ADAPTER,HANDLER,INBOUND,OUTBOUND,DUPLEX,arg};

pub(super) const BYTES_IN:&str="io/netty/handler/codec/ByteToMessageDecoder";
pub(super) const BYTES_OUT:&str="io/netty/handler/codec/MessageToByteEncoder";
pub(super) const MESSAGE_IN:&str="io/netty/handler/codec/MessageToMessageDecoder";
pub(super) const MESSAGE_OUT:&str="io/netty/handler/codec/MessageToMessageEncoder";
const CODEC_EXCEPTION:&str="io/netty/handler/codec/CodecException";
const ENCODER_EXCEPTION:&str="io/netty/handler/codec/EncoderException";
const DECODER_EXCEPTION:&str="io/netty/handler/codec/DecoderException";
pub(super) fn exception(class:&str)->bool{
    matches!(class,CODEC_EXCEPTION|ENCODER_EXCEPTION|DECODER_EXCEPTION|"io/netty/handler/codec/CorruptedFrameException"|"io/netty/handler/codec/TooLongFrameException")
}
pub(super) const BOTH:&str="io/netty/handler/codec/MessageToMessageCodec";
pub(super) const BYTE_CODEC:&str="io/netty/handler/codec/ByteToMessageCodec";
const MC_IN:&str="net/minecraft/network/PacketDecoder";
const MC_OUT:&str="net/minecraft/network/PacketEncoder";

pub(super) fn native(class:&str)->bool{
    matches!(class,BYTES_IN|BYTES_OUT|MESSAGE_IN|MESSAGE_OUT|BOTH|BYTE_CODEC|MC_IN|MC_OUT)
}

pub(super) fn assignable(class:&str,target:&str)->bool{
    match class{
        _ if exception(class)=>matches!(target,"java/lang/RuntimeException"|CODEC_EXCEPTION)||target==DECODER_EXCEPTION&&class!=ENCODER_EXCEPTION&&class!=CODEC_EXCEPTION,
        MC_IN|BYTES_IN|MESSAGE_IN=>matches!(target,HANDLER|INBOUND|ADAPTER|IN_ADAPTER)||class==MC_IN&&target==BYTES_IN,
        MC_OUT|BYTES_OUT|MESSAGE_OUT=>matches!(target,HANDLER|OUTBOUND|ADAPTER|OUT_ADAPTER)||class==MC_OUT&&target==BYTES_OUT,
        BOTH|BYTE_CODEC=>matches!(target,HANDLER|INBOUND|OUTBOUND|ADAPTER|IN_ADAPTER|DUPLEX),
        _=>false
    }
}

impl Execution<'_>{
    pub(super) fn channel_codec_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        Ok(Some(match m.name{
            "<init>"=>{
                for inbound in [true,false]{
                    if !matches!((inbound,m.class),(true,MESSAGE_IN|BOTH)|(false,BYTES_OUT|MESSAGE_OUT|BOTH|BYTE_CODEC)){continue;}
                    let index=usize::from(!inbound&&m.class==BOTH);
                    let variable=match (m.class,inbound){
                        (BOTH,true)=>"INBOUND_IN",
                        (BOTH,false)=>"OUTBOUND_IN",
                        _=>"I"
                    };
                    let class=match args.get(index){
                        Some(&class) if self.vm.heap.class(class).ok()==Some("java/lang/Class")=>class,
                        _=>self.netty_parameter(this,m.class,variable)?
                    };
                    self.put(this,if inbound{"inboundType"}else{"outboundType"},class)?;
                }
                Value::Null
            }
            "handlerAdded"|"handlerRemoved"=>Value::Null,
            "exceptionCaught"=>return Err(self.throwable(arg(args,1)?)?),
            "acceptInboundMessage"|"acceptOutboundMessage"=>{
                let class=self.field(this,if m.name=="acceptInboundMessage"{"inboundType"}else{"outboundType"});
                (class==Value::Null||self.is_instance(arg(args,0)?,&self.text(class)?.to_owned())?).into()
            }
            "isSharable"=>false.into(),
            _=>return Ok(None)
        }))
    }
}
