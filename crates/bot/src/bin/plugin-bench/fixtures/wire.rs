use std::path::Path;
use ristretto_classfile::attributes::Instruction::*;
use super::class::{Build,Class,PLUGIN};

const LISTENER:&str="io/papermc/paper/network/ChannelInitializeListener";
const HOLDER:&str="io/papermc/paper/network/ChannelInitializeListenerHolder";
const KEY:&str="net/kyori/adventure/key/Key";
const CODEC:&str="io/netty/handler/codec/MessageToMessageCodec";
const CHANNEL:&str="io/netty/channel/Channel";
const PIPELINE:&str="io/netty/channel/ChannelPipeline";
const BUF:&str="io/netty/buffer/ByteBuf";
const HANDLER:&str="example/AdjustPing";

fn codec()->Build<Class>{
    let mut class=Class::new(HANDLER,CODEC,&[])?;
    class.constructor(CODEC)?;
    for (name,increment) in [("decode",3),("encode",7)]{
        class.method(name,"(Lio/netty/channel/ChannelHandlerContext;Ljava/lang/Object;Ljava/util/List;)V",None,|b|{
            b.op(Aload_2);
            b.cast(BUF)?;
            b.invoke(BUF,"readableBytes","()I")?;
            b.op(Bipush(9));
            b.if_equal(|b|{
                b.op(Aload_2);
                b.cast(BUF)?;
                b.invoke(BUF,"duplicate","()Lio/netty/buffer/ByteBuf;")?;
                b.op(Bipush(8));
                b.op(Dup2);
                b.invoke(BUF,"getUnsignedByte","(I)S")?;
                b.op(Bipush(increment));
                b.op(Iadd);
                b.invoke(BUF,"setByte","(II)Lio/netty/buffer/ByteBuf;")?;
                b.op(Pop);
                Ok(())
            })?;
            b.op(Aload_3);
            b.op(Aload_2);
            b.cast(BUF)?;
            b.op(Dup);
            b.invoke(BUF,"readableBytes","()I")?;
            b.invoke(BUF,"readRetainedSlice","(I)Lio/netty/buffer/ByteBuf;")?;
            b.interface("java/util/List","add","(Ljava/lang/Object;)Z",2)?;
            b.op(Pop);
            b.op(Return);
            Ok(())
        })?;
    }
    Ok(class)
}

pub fn run(dir:&Path)->Build<()>{
    let mut class=Class::new("example/Wire",PLUGIN,&[LISTENER])?;
    class.constructor(PLUGIN)?;
    class.method("onEnable","()V",None,|b|{
        b.text("test:wire")?;
        b.static_interface(KEY,"key",&format!("(Ljava/lang/String;)L{KEY};"))?;
        b.op(Aload_0);
        b.static_call(HOLDER,"addListener",&format!("(L{KEY};L{LISTENER};)V"))?;
        b.op(Return);
        Ok(())
    })?;
    class.method("afterInitChannel",&format!("(L{CHANNEL};)V"),None,|b|{
        b.op(Aload_1);
        b.interface(CHANNEL,"pipeline",&format!("()L{PIPELINE};"),1)?;
        b.text("decoder")?;
        b.text("ping")?;
        b.new_object(HANDLER)?;
        b.init(HANDLER,"()V")?;
        b.interface(PIPELINE,"addBefore",&format!("(Ljava/lang/String;Ljava/lang/String;Lio/netty/channel/ChannelHandler;)L{PIPELINE};"),4)?;
        b.op(Pop);
        b.op(Return);
        Ok(())
    })?;
    let jar=class.jar_with(dir,"paper-plugin.yml","name: Wire\nmain: example.Wire\nversion: '1'\napi-version: '1.21'\n",vec![codec()?])?;
    super::super::play(&[jar],&[],&["status example.invalid 761 10","status example.invalid 765 10"])?;
    println!("fixture\twire\tpass");
    Ok(())
}
