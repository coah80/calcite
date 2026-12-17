use std::path::Path;
use ristretto_classfile::attributes::Instruction::*;
use super::class::{Build,Class,Code,PLUGIN};
use super::super::Server;

const POOL:&str="io/netty/util/internal/ObjectPool";
const CREATOR:&str="io/netty/util/internal/ObjectPool$ObjectCreator";
const HANDLE:&str="io/netty/util/internal/ObjectPool$Handle";
const BUFFER:&str="java/nio/ByteBuffer";
const DEFLATE:&str="java/util/zip/Deflater";
const INFLATE:&str="java/util/zip/Inflater";

fn check(b:&mut Code<'_>,label:&str,value:impl FnOnce(&mut Code<'_>)->Build<()>)->Build<()>{
    b.console(|b|{
        b.text(label)?;
        value(b)?;
        b.static_call("java/lang/Boolean","toString","(Z)Ljava/lang/String;")?;
        b.invoke("java/lang/String","concat","(Ljava/lang/String;)Ljava/lang/String;")
    })
}

fn recycle(b:&mut Code<'_>)->Build<()>{
    b.op(Aload_0);
    b.static_interface(POOL,"newPool",&format!("(L{CREATOR};)L{POOL};"))?;
    b.op(Astore_1);
    b.op(Aload_1);
    b.interface(POOL,"get","()Ljava/lang/Object;",1)?;
    b.cast(HANDLE)?;
    b.op(Astore_2);
    b.op(Aload_2);
    b.op(Aload_2);
    b.interface(HANDLE,"recycle","(Ljava/lang/Object;)V",2)?;
    check(b,"Reused object ",|b|{
        b.op(Aload_2);
        b.op(Aload_1);
        b.interface(POOL,"get","()Ljava/lang/Object;",1)?;
        b.static_call("java/util/Objects","equals","(Ljava/lang/Object;Ljava/lang/Object;)Z")
    })
}

fn ranges(b:&mut Code<'_>)->Build<()>{
    let tree="java/util/TreeMap";
    let sorted="java/util/NavigableMap";
    b.new_object(tree)?;
    b.init(tree,"()V")?;
    b.op(Astore_1);
    b.op(Aload_1);
    b.text("b")?;
    b.op(Iconst_1);
    b.text("d")?;
    b.op(Iconst_0);
    b.invoke(tree,"subMap","(Ljava/lang/Object;ZLjava/lang/Object;Z)Ljava/util/NavigableMap;")?;
    b.op(Astore_2);
    for key in ["d","c","b","a"]{
        b.op(Aload_1);
        b.text(key)?;
        b.text(key)?;
        b.invoke(tree,"put","(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;")?;
        b.op(Pop);
    }
    for (method,label,key) in [("pollFirstEntry","Lower bound ","b"),("pollLastEntry","Upper bound ","c")]{
        check(b,label,|b|{
            b.op(Aload_2);
            b.interface(sorted,method,"()Ljava/util/Map$Entry;",1)?;
            b.interface("java/util/Map$Entry","getKey","()Ljava/lang/Object;",1)?;
            b.text(key)?;
            b.invoke("java/lang/Object","equals","(Ljava/lang/Object;)Z")
        })?;
    }
    check(b,"Range removal ",|b|{
        b.op(Aload_1);
        b.invoke(tree,"keySet","()Ljava/util/Set;")?;
        b.invoke("java/lang/Object","toString","()Ljava/lang/String;")?;
        b.text("[a, d]")?;
        b.invoke("java/lang/String","equals","(Ljava/lang/Object;)Z")
    })
}

fn multimap(b:&mut Code<'_>)->Build<()>{
    let builder="com/google/common/collect/MultimapBuilder";
    let keys=format!("{builder}$MultimapBuilderWithKeys");
    let lists=format!("{builder}$ListMultimapBuilder");
    let map="com/google/common/collect/ListMultimap";
    b.static_call(builder,"hashKeys",&format!("()L{keys};"))?;
    b.invoke(&keys,"arrayListValues",&format!("()L{lists};"))?;
    b.invoke(&lists,"build",&format!("()L{map};"))?;
    b.op(Astore_1);
    for item in ["x","x","y"]{
        b.op(Aload_1);
        b.text("items")?;
        b.text(item)?;
        b.interface(map,"put","(Ljava/lang/Object;Ljava/lang/Object;)Z",3)?;
        b.op(Pop);
    }
    check(b,"Ordered values ",|b|{
        b.op(Aload_1);
        b.text("items")?;
        b.interface(map,"get","(Ljava/lang/Object;)Ljava/util/List;",2)?;
        b.invoke("java/lang/Object","toString","()Ljava/lang/String;")?;
        b.text("[x, x, y]")?;
        b.invoke("java/lang/String","equals","(Ljava/lang/Object;)Z")
    })
}

fn compress(b:&mut Code<'_>)->Build<()>{
    b.text("input for a compressed packet")?;
    b.invoke("java/lang/String","getBytes","()[B")?;
    b.op(Astore_1);
    b.new_object(DEFLATE)?;
    b.op(Iconst_1);
    b.init(DEFLATE,"(I)V")?;
    b.op(Astore_2);
    b.op(Aload_2);
    b.op(Aload_1);
    b.static_call(BUFFER,"wrap","([B)Ljava/nio/ByteBuffer;")?;
    b.invoke(DEFLATE,"setInput","(Ljava/nio/ByteBuffer;)V")?;
    b.op(Aload_2);
    b.invoke(DEFLATE,"finish","()V")?;
    b.op(Bipush(96));
    b.static_call(BUFFER,"allocate","(I)Ljava/nio/ByteBuffer;")?;
    b.op(Astore_3);
    b.op(Aload_2);
    b.op(Aload_3);
    b.invoke(DEFLATE,"deflate","(Ljava/nio/ByteBuffer;)I")?;
    b.op(Pop);
    b.op(Aload_3);
    b.invoke(BUFFER,"flip","()Ljava/nio/ByteBuffer;")?;
    b.op(Pop);
    b.new_object(INFLATE)?;
    b.init(INFLATE,"()V")?;
    b.op(Astore(4));
    b.op(Aload(4));
    b.op(Aload_3);
    b.invoke(INFLATE,"setInput","(Ljava/nio/ByteBuffer;)V")?;
    b.op(Aload_1);
    b.op(Arraylength);
    b.static_call(BUFFER,"allocate","(I)Ljava/nio/ByteBuffer;")?;
    b.op(Astore(5));
    b.op(Aload(4));
    b.op(Aload(5));
    b.invoke(INFLATE,"inflate","(Ljava/nio/ByteBuffer;)I")?;
    b.op(Pop);
    check(b,"Round trip ",|b|{
        b.op(Aload_1);
        b.op(Aload(5));
        b.invoke(BUFFER,"array","()[B")?;
        b.static_call("java/util/Arrays","equals","([B[B)Z")
    })?;
    for (class,index,label) in [(DEFLATE,2,"Deflated "),(INFLATE,4,"Inflated ")]{
        check(b,label,|b|{
            b.op(Aload(index));
            b.invoke(class,"finished","()Z")
        })?;
        for action in ["reset","end"]{
            b.op(Aload(index));
            b.invoke(class,action,"()V")?;
        }
    }
    Ok(())
}

pub fn run(dir:&Path)->Build<()>{
    let kinds=[("Int","I"),("Long","J"),("Double","D")];
    let mappers=kinds.map(|(kind,_)|format!("java/util/stream/{kind}Stream${kind}MapMultiConsumer"));
    let mut plugin=Class::new("example/Primitives",PLUGIN,&[CREATOR,&mappers[0],&mappers[1],&mappers[2]])?;
    for (kind,ty) in kinds {
        let consumer=format!("java/util/function/{kind}Consumer");
        plugin.method("accept",&format!("({ty}L{consumer};)V"),None,|b|{
            for _ in 0..2 {
                b.op(if ty=="I"{Aload_2}else{Aload_3});
                b.op(match ty{"I"=>Iload_1,"J"=>Lload_1,_=>Dload_1});
                b.interface(&consumer,"accept",&format!("({ty})V"),if ty=="I"{2}else{3})?;
            }
            b.op(Return);
            Ok(())
        })?;
    }
    plugin.constructor(PLUGIN)?;
    plugin.method("newObject",&format!("(L{HANDLE};)Ljava/lang/Object;"),None,|b|{
        b.op(Aload_1);
        b.op(Areturn);
        Ok(())
    })?;
    plugin.method("onEnable","()V",None,|b|{
        for ((kind,ty),mapper) in kinds.into_iter().zip(&mappers){
            let stream=format!("java/util/stream/{kind}Stream");
            check(b,&format!("{kind} mapMulti "),|b|{
                b.op(match ty{"I"=>Iconst_1,"J"=>Lconst_1,_=>Dconst_1});
                b.static_interface(&stream,"of",&format!("({ty})L{stream};"))?;
                b.op(Aload_0);
                b.interface(&stream,"mapMulti",&format!("(L{mapper};)L{stream};"),2)?;
                b.interface(&stream,"sum",&format!("(){ty}"),1)?;
                if ty!="I"{b.op(if ty=="J"{L2i}else{D2i});}
                b.static_call("java/lang/Integer","toString","(I)Ljava/lang/String;")?;
                b.text("2")?;
                b.invoke("java/lang/String","equals","(Ljava/lang/Object;)Z")
            })?;
        }
        recycle(b)?;
        ranges(b)?;
        check(b,"Little-endian short ",|b|{
            b.op(Bipush(-128));
            b.static_call("java/lang/Short","reverseBytes","(S)S")?;
            b.static_call("java/lang/Integer","toString","(I)Ljava/lang/String;")?;
            b.text("-32513")?;
            b.invoke("java/lang/String","equals","(Ljava/lang/Object;)Z")
        })?;
        multimap(b)?;
        compress(b)?;
        b.op(Return);
        Ok(())
    })?;
    let jar=plugin.jar(dir,"plugin.yml","name: Primitives\nmain: example.Primitives\nversion: '1'\napi-version: '1.21'\n")?;
    let mut server=Server::start(&[jar],&[],&[])?;
    server.validate()?;
    for label in ["Int mapMulti ","Long mapMulti ","Double mapMulti ","Lower bound ","Upper bound ","Range removal ","Reused object ","Little-endian short ","Ordered values ","Round trip ","Deflated ","Inflated "]{
        if server.message_suffix(label)!=Some("true"){return Err(format!("failed {label}").into());}
    }
    server.stop()?;
    server.validate()?;
    println!("fixture\tprimitives\tpass");
    Ok(())
}
