use std::fs::File;
use std::io::Write;
use std::path::{Path,PathBuf};

use ristretto_classfile::{ClassAccessFlags,ClassFile,ConstantPool,JAVA_25,Method,MethodAccessFlags};
use ristretto_classfile::attributes::{Annotation,Attribute,Instruction,StackFrame};
use zip::{ZipWriter,write::SimpleFileOptions};

pub const PLUGIN:&str="org/bukkit/plugin/java/JavaPlugin";
pub const PLAYER:&str="org/bukkit/entity/Player";
const LISTENER:&str="org/bukkit/event/Listener";
const MANAGER:&str="org/bukkit/plugin/PluginManager";

pub type Build<T> = Result<T,Box<dyn std::error::Error>>;

pub struct Class(ClassFile<'static>);

pub struct Code<'a>{
    pool:&'a mut ConstantPool<'static>,
    instructions:Vec<Instruction>,
    frames:Vec<StackFrame>,
    previous_frame:Option<usize>,
}

impl Class{
    pub fn new(name:&str,parent:&str,interfaces:&[&str])->Build<Self>{
        let mut class=ClassFile{
            access_flags:ClassAccessFlags::PUBLIC|ClassAccessFlags::SUPER,
            version:JAVA_25,
            ..Default::default()
        };
        class.this_class=class.constant_pool.add_class(name)?;
        class.super_class=class.constant_pool.add_class(parent)?;
        for interface in interfaces{
            class.interfaces.push(class.constant_pool.add_class(interface)?);
        }
        Ok(Self(class))
    }

    pub fn method(&mut self,name:&str,descriptor:&str,annotation:Option<&str>,build:impl FnOnce(&mut Code<'_>)->Build<()>)->Build<()>{
        let pool=&mut self.0.constant_pool;
        let mut body=Code{pool,instructions:Vec::new(),frames:Vec::new(),previous_frame:None};
        build(&mut body)?;
        let attributes=if body.frames.is_empty(){Vec::new()}else{
            vec![Attribute::StackMapTable{name_index:body.pool.add_utf8("StackMapTable")?,frames:body.frames}]
        };
        let mut attributes=vec![Attribute::Code{
            name_index:body.pool.add_utf8("Code")?,
            max_stack:16,
            max_locals:8,
            code:body.instructions,
            exception_table:Vec::new(),
            attributes,
        }];
        if let Some(ty)=annotation{
            attributes.push(Attribute::RuntimeVisibleAnnotations{
                name_index:pool.add_utf8("RuntimeVisibleAnnotations")?,
                annotations:vec![Annotation{type_index:pool.add_utf8(format!("L{ty};"))?,elements:Vec::new()}]
            });
        }
        self.0.methods.push(Method{
            access_flags:MethodAccessFlags::PUBLIC,
            name_index:pool.add_utf8(name)?,
            descriptor_index:pool.add_utf8(descriptor)?,
            attributes,
        });
        Ok(())
    }

    pub fn listener(name:&str)->Build<Self>{
        let mut class=Class::new(name,PLUGIN,&[LISTENER])?;
        class.constructor(PLUGIN)?;
        class.method("onEnable","()V",None,|body|{
            body.static_call("org/bukkit/Bukkit","getPluginManager",&format!("()L{MANAGER};"))?;
            body.op(Instruction::Aload_0);
            body.op(Instruction::Aload_0);
            body.interface(MANAGER,"registerEvents",&format!("(L{LISTENER};Lorg/bukkit/plugin/Plugin;)V"),3)?;
            body.op(Instruction::Return);
            Ok(())
        })?;
        Ok(class)
    }

    pub fn handler(&mut self,event:&str,build:impl FnOnce(&mut Code<'_>)->Build<()>)->Build<()>{
        let name=event.rsplit('/').next().ok_or("invalid event class")?;
        self.method(&format!("on{name}"),&format!("(L{event};)V"),Some("org/bukkit/event/EventHandler"),|body|{
            build(body)?;
            body.op(Instruction::Return);
            Ok(())
        })
    }

    pub fn constructor(&mut self,parent:&str)->Build<()>{
        self.method("<init>","()V",None,|body|{
            body.op(Instruction::Aload_0);
            body.init(parent,"()V")?;
            body.op(Instruction::Return);
            Ok(())
        })
    }

    pub fn jar(self,dir:&Path,descriptor:&str,metadata:&str)->Build<PathBuf>{
        self.jar_with(dir,descriptor,metadata,Vec::new())
    }

    pub fn jar_with(self,dir:&Path,descriptor:&str,metadata:&str,others:Vec<Class>)->Build<PathBuf>{
        let name=self.0.class_name()?.to_string();
        let path=dir.join(format!("{}.jar",name.rsplit('/').next().ok_or("missing class name")?));
        let mut archive=ZipWriter::new(File::create(&path)?);
        let options=SimpleFileOptions::default();
        archive.start_file(descriptor,options)?;
        archive.write_all(metadata.as_bytes())?;
        for class in std::iter::once(self).chain(others){
            class.0.verify()?;
            let mut bytes=Vec::new();
            class.0.to_bytes(&mut bytes)?;
            archive.start_file(format!("{}.class",class.0.class_name()?),options)?;
            archive.write_all(&bytes)?;
        }
        archive.finish()?;
        Ok(path)
    }
}

impl Code<'_>{
    pub fn get_static(&mut self,class:&str,name:&str,descriptor:&str)->Build<()>{
        let owner=self.pool.add_class(class)?;
        let index=self.pool.add_field_ref(owner,name,descriptor)?;
        self.op(Instruction::Getstatic(index));
        Ok(())
    }

    pub fn op(&mut self,instruction:Instruction){
        self.instructions.push(instruction);
    }

    pub fn if_equal(&mut self,branch:impl FnOnce(&mut Self)->Build<()>)->Build<()>{
        let jump=self.instructions.len();
        self.op(Instruction::Nop);
        branch(self)?;
        let end=self.instructions.len();
        self.instructions[jump]=Instruction::If_icmpne(end.try_into()?);
        let offset_delta=(end-self.previous_frame.map_or(0,|p|p+1)).try_into()?;
        self.frames.push(StackFrame::SameFrameExtended{frame_type:251,offset_delta});
        self.previous_frame=Some(end);
        Ok(())
    }

    pub fn console(&mut self,write:impl FnOnce(&mut Self)->Build<()>)->Build<()>{
        self.get_static("java/lang/System","out","Ljava/io/PrintStream;")?;
        write(self)?;
        self.invoke("java/io/PrintStream","println","(Ljava/lang/String;)V")
    }

    pub fn log(&mut self,message:&str)->Build<()>{
        self.console(|body|body.text(message))
    }

    pub fn cancel(&mut self)->Build<()>{
        self.op(Instruction::Aload_1);
        self.op(Instruction::Iconst_1);
        self.interface("org/bukkit/event/Cancellable","setCancelled","(Z)V",2)
    }

    pub fn static_interface(&mut self,class:&str,name:&str,descriptor:&str)->Build<()>{
        let owner=self.pool.add_class(class)?;
        let index=self.pool.add_interface_method_ref(owner,name,descriptor)?;
        self.op(Instruction::Invokestatic(index));
        Ok(())
    }

    pub fn text(&mut self,value:&str)->Build<()>{
        let index=self.pool.add_string(value)?;
        self.op(Instruction::Ldc_w(index));
        Ok(())
    }

    pub fn cast(&mut self,class:&str)->Build<()>{
        let index=self.pool.add_class(class)?;
        self.op(Instruction::Checkcast(index));
        Ok(())
    }

    pub fn array(&mut self,class:&str)->Build<()>{
        let index=self.pool.add_class(class)?;
        self.op(Instruction::Anewarray(index));
        Ok(())
    }

    pub fn new_object(&mut self,class:&str)->Build<()>{
        let index=self.pool.add_class(class)?;
        self.op(Instruction::New(index));
        self.op(Instruction::Dup);
        Ok(())
    }

    fn method(&mut self,class:&str,name:&str,descriptor:&str)->Build<u16>{
        let owner=self.pool.add_class(class)?;
        Ok(self.pool.add_method_ref(owner,name,descriptor)?)
    }

    pub fn init(&mut self,class:&str,descriptor:&str)->Build<()>{
        let index=self.method(class,"<init>",descriptor)?;
        self.op(Instruction::Invokespecial(index));
        Ok(())
    }

    pub fn invoke(&mut self,class:&str,name:&str,descriptor:&str)->Build<()>{
        let index=self.method(class,name,descriptor)?;
        self.op(Instruction::Invokevirtual(index));
        Ok(())
    }

    pub fn static_call(&mut self,class:&str,name:&str,descriptor:&str)->Build<()>{
        let index=self.method(class,name,descriptor)?;
        self.op(Instruction::Invokestatic(index));
        Ok(())
    }

    pub fn interface(&mut self,class:&str,name:&str,descriptor:&str,slots:u8)->Build<()>{
        let owner=self.pool.add_class(class)?;
        let index=self.pool.add_interface_method_ref(owner,name,descriptor)?;
        self.op(Instruction::Invokeinterface(index,slots));
        Ok(())
    }
}
