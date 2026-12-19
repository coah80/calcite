use super::{ARGUMENT_NODE,LITERAL_NODE,LITERAL,REQUIRED,dispatcher};
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

impl Execution<'_>{
    pub(super) fn child_nodes(&self,parent:Value)->Result<Vec<Value>>{
        let map=self.field(parent,"children");
        if map==Value::Null{return Ok(self.vm.heap.values(parent)?.to_vec());}
        Ok(self.pairs(map)?.iter().map(|entry|entry.1).collect())
    }

    fn child_group(&self,node:Value)->&'static str{
        if self.field(node,"parser")==Value::Null{"literals"}else{"arguments"}
    }

    pub(in crate::api) fn node_map(&mut self,parent:Value,group:&str)->Result<Value>{
        let existing=self.field(parent,group);
        if existing!=Value::Null{return Ok(existing);}
        let map=self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?;
        for node in self.child_nodes(parent)?{
            if group=="children"||self.child_group(node)==group{
                self.map_put(map,self.field(node,"name"),node)?;
            }
        }
        self.put(parent,group,map)?;
        if group=="children"{self.vm.heap.values_mut(parent)?.clear();}
        Ok(map)
    }

    pub(super) fn named_child(&self,parent:Value,name:Value)->Result<Option<Value>>{
        let map=self.field(parent,"children");
        if map==Value::Null{
            Ok(self.vm.heap.values(parent)?.iter().find(|&&v|self.equal(self.field(v,"name"),name)).copied())
        }else{
            Ok(self.pairs(map)?.iter().find(|(key,_)|self.equal(*key,name)).map(|entry|entry.1))
        }
    }

    pub(in crate::api) fn merge_command(&mut self,root:Value,addition:Value)->Result<()>{
        let mut pending=Vec::new();
        self.queue_merge(root,addition,&mut pending)?;
        self.insert_children(pending)
    }

    fn queue_merge(&mut self,root:Value,addition:Value,pending:&mut Vec<(Value,Value)>)->Result<()>{
        if root==addition{return Ok(());}
        let command=self.field(addition,"executes");
        if command!=Value::Null{self.put(root,"executes",command)?;}
        let children=self.child_nodes(addition)?;
        if pending.len()+children.len()>8192{return Err(Fault::invalid("too many command nodes"));}
        pending.extend(children.into_iter().rev().map(|child|(root,child)));
        Ok(())
    }

    pub(super) fn add_child(&mut self,parent:Value,mut child:Value)->Result<()>{
        if matches!(self.vm.heap.class(child)?,LITERAL|REQUIRED){
            child=self.build_node(child)?;
        }else if self.is_instance(child,super::BUILDER)?{
            child=self.virtual_call(child,"build","()Lcom/mojang/brigadier/tree/CommandNode;",&[])?;
        }
        self.insert_children(vec![(parent,child)])
    }

    fn insert_children(&mut self,mut pending:Vec<(Value,Value)>)->Result<()>{
        let mut count=0usize;
        while let Some((parent,child))=pending.pop(){
            count+=1;
            self.charge(4)?;
            if count>8192||parent==child||dispatcher::is_root(self.vm.heap.class(child)?){
                return Err(Fault::new("java/lang/UnsupportedOperationException","invalid or cyclic command child"));
            }
            let name=self.field(child,"name");
            if name==Value::Null{return Err(Fault::null());}
            if let Some(existing)=self.named_child(parent,name)?{
                self.queue_merge(existing,child,&mut pending)?;
            }else{
                if self.field(parent,"liveRoot").truth(){
                    self.register_paper_command(Member::new(super::COMMANDS,"register","(Lcom/mojang/brigadier/tree/LiteralCommandNode;)V"),&[child])?;
                }
                if self.field(parent,"children")==Value::Null{self.vm.heap.append_element(parent,child)?;}
                for group in ["children",self.child_group(child)]{
                    let map=self.field(parent,group);
                    if map!=Value::Null{self.map_put(map,name,child)?;}
                }
            }
        }
        Ok(())
    }

    pub(in crate::api) fn build_node(&mut self,builder:Value)->Result<Value>{
        let ty=if self.field(builder,"parser")==Value::Null{LITERAL_NODE}else{ARGUMENT_NODE};
        let children=self.child_nodes(builder)?;
        self.copy_arguments(builder,ty,children)
    }

    pub(super) fn builder_from_node(&mut self,node:Value)->Result<Value>{
        let ty=match self.vm.heap.class(node)?{
            LITERAL_NODE=>super::LITERAL,
            ARGUMENT_NODE=>super::REQUIRED,
            _=>return Err(Fault::new("java/lang/IllegalStateException","cannot convert the root command to a builder"))
        };
        self.copy_arguments(node,ty,Vec::new())
    }

    fn copy_arguments(&mut self,builder:Value,ty:&str,children:Vec<Value>)->Result<Value>{
        let node=self.allocate(ty,Data::Values(children))?;
        for key in ["name","executes","requires","parser","suggests","redirect","modifier","fork"]{
            let value=self.field(builder,key);
            if value!=Value::Null{self.put(node,key,value)?;}
        }
        Ok(node)
    }

    pub(in crate::api) fn node_requirement(&mut self,node:Value)->Result<Value>{
        let requirement=self.field(node,"requires");
        if requirement!=Value::Null{return Ok(requirement);}
        self.boxed(super::PERMISSION_PREDICATE,Value::Int(0))
    }

    pub(super) fn init_builder(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Value>{
        let names:&[_]=match m.class{LITERAL=>&["name"],REQUIRED=>&["name","parser"],_=>&[]};
        if args.len()!=names.len(){return Err(Fault::missing(&m));}
        self.object_mut(this)?.data=Data::Values(Vec::new());
        for (key,&v) in names.iter().zip(args){self.put(this,key,v)?;}
        Ok(Value::Null)
    }

    pub(super) fn init_node(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Value>{
        let names:&[_]=match m.class{
            LITERAL_NODE=>&["name","executes","requires","redirect","modifier","fork"],
            ARGUMENT_NODE=>&["name","parser","executes","requires","redirect","modifier","fork","suggests"],
            _=>&["executes","requires","redirect","modifier","fork"],
        };
        if args.len()!=names.len(){return Err(Fault::missing(&m));}
        self.object_mut(this)?.data=Data::Values(Vec::new());
        for (key,&v) in names.iter().zip(args){self.put(this,key,v)?;}
        Ok(Value::Null)
    }
}
