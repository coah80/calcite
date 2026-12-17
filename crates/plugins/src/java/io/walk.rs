use super::{Execution,Fault,Member,Result,Value,Data,FILES,PATH,arg};

pub(super) const SIMPLE:&str="java/nio/file/SimpleFileVisitor";
const RESULT:&str="java/nio/file/FileVisitResult";
const BASIC:&str="java/nio/file/attribute/BasicFileAttributes";
const VISIT:&str="(Ljava/lang/Object;Ljava/nio/file/attribute/BasicFileAttributes;)Ljava/nio/file/FileVisitResult;";
const FINISH:&str="(Ljava/lang/Object;Ljava/io/IOException;)Ljava/nio/file/FileVisitResult;";

impl Execution<'_>{
    pub(super) fn walk_files(&mut self,m:Member<'_>,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        if m.class==SIMPLE{
            return match m.name{
                "<init>"=>Ok(Some(Null)),
                "postVisitDirectory"|"visitFileFailed" if arg(args,1)?!=Null=>Err(self.throwable(arg(args,1)?)?),
                "visitFile"|"preVisitDirectory"|"postVisitDirectory"=>self.enum_at(RESULT,0).map(Some),
                _=>Ok(None),
            };
        }
        let root=arg(args,0)?;
        let limit=if args.len()==4{arg(args,2)?.int()?}else{i32::MAX};
        if limit<0{return Err(Fault::new("java/lang/IllegalArgumentException","negative depth"));}
        let visitor=*args.last().ok_or_else(Fault::null)?;
        let attrs=self.vm.heap.class_object(0,BASIC)?;
        let mut stack=vec![(root,0,false,Null)];
        let mut visited=0;
        while let Some((path,depth,post,error))=stack.pop(){
            self.charge(64)?;
            visited+=1;
            if visited>32_768{return Err(Fault::invalid("directory traversal exceeds entry limit"));}
            let input=if post{None}else{
                Some(self.file_attributes(Member::new(FILES,"readAttributes","(Ljava/nio/file/Path;Ljava/lang/Class;[Ljava/nio/file/LinkOption;)Ljava/nio/file/attribute/BasicFileAttributes;"),Null,&[path,attrs,Null]))
            };
            let mut branch=false;
            let decision=match input{
                Some(Ok(Some(attributes)))=>{
                    branch=depth<limit&&self.field(attributes,"isDirectory").truth();
                    self.virtual_call(visitor,if branch{"preVisitDirectory"}else{"visitFile"},VISIT,&[path,attributes])?
                }
                None=>self.virtual_call(visitor,"postVisitDirectory",FINISH,&[path,error])?,
                Some(Err(fault)) if !fault.class.is_empty()=>{
                    let error=self.allocate(&fault.class,Data::Text(fault.message))?;
                    self.virtual_call(visitor,"visitFileFailed",FINISH,&[path,error])?
                }
                Some(Err(fault))=>return Err(fault),
                Some(Ok(None))=>return Err(Fault::missing(&m)),
            };
            match self.text(decision)?{
                "TERMINATE"=>break,
                "SKIP_SIBLINGS" if !post=>while stack.last().is_some_and(|(_,d,_,_)|*d==depth){stack.pop();},
                "CONTINUE" if branch=>{
                    let entries=self.directory_entries(path,1,false,PATH);
                    match entries{
                        Ok(entries)=>{
                            stack.push((path,depth,true,Null));
                            stack.extend(entries.into_iter().map(|child|(child,depth+1,false,Null)));
                        }
                        Err(fault) if !fault.class.is_empty()=>{
                            let error=self.allocate(&fault.class,Data::Text(fault.message))?;
                            stack.push((path,depth,true,error));
                        }
                        Err(fault)=>return Err(fault),
                    }
                }
                _=>(),
            }
        }
        Ok(Some(root))
    }
}
