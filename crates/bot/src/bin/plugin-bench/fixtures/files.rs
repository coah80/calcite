use std::path::Path;
use ristretto_classfile::attributes::Instruction::*;
use super::class::{Build,Class,PLUGIN};
use super::super::Server;

const MANAGER:&str="org/bukkit/plugin/PluginManager";
const FILE:&str="java/io/File";
const API:&str="org/bukkit/plugin/Plugin";

pub fn run(dir:&Path)->Build<()>{
    let mut owner=Class::new("example/Owner",PLUGIN,&[])?;
    owner.constructor(PLUGIN)?;
    let owner=owner.jar(dir,"plugin.yml","name: Owner\nmain: example.Owner\nversion: '1'\napi-version: '1.21'\n")?;
    let mut reader=Class::new("example/Reader",PLUGIN,&[])?;
    reader.constructor(PLUGIN)?;
    reader.method("onEnable","()V",None,|b|{
        b.new_object(FILE)?;
        b.static_call("org/bukkit/Bukkit","getPluginManager",&format!("()L{MANAGER};"))?;
        b.text("Owner")?;
        b.interface(MANAGER,"getPlugin",&format!("(Ljava/lang/String;)L{API};"),2)?;
        b.interface(API,"getDataFolder","()Ljava/io/File;",1)?;
        b.text("shared.txt")?;
        b.init(FILE,"(Ljava/io/File;Ljava/lang/String;)V")?;
        b.op(Astore_1);
        b.console(|b|{
            b.op(Aload_1);
            b.invoke(FILE,"toPath","()Ljava/nio/file/Path;")?;
            b.static_call("java/nio/file/Files","readString","(Ljava/nio/file/Path;)Ljava/lang/String;")
        })?;
        for (label,method) in [("Shared writable ","canWrite"),("Server readable ","canRead")]{
            b.console(|b|{
                b.text(label)?;
                if method=="canWrite"{b.op(Aload_1);}else{
                    b.new_object(FILE)?;
                    b.text("server.properties")?;
                    b.init(FILE,"(Ljava/lang/String;)V")?;
                }
                b.invoke(FILE,method,"()Z")?;
                b.static_call("java/lang/Boolean","toString","(Z)Ljava/lang/String;")?;
                b.invoke("java/lang/String","concat","(Ljava/lang/String;)Ljava/lang/String;")
            })?;
        }
        b.op(Return);
        Ok(())
    })?;
    let reader=reader.jar(dir,"plugin.yml","name: Reader\nmain: example.Reader\nversion: '1'\napi-version: '1.21'\ndepend: [Owner]\n")?;
    let mut server=Server::start(&[owner,reader],&[],&["seed Owner/shared.txt shared document"])?;
    server.validate()?;
    for message in ["shared document","Shared writable false","Server readable false"]{
        if server.message_suffix(message).is_none(){return Err(format!("missing {message}").into());}
    }
    server.stop()?;
    server.validate()?;
    println!("fixture\tfiles\tpass");
    Ok(())
}
