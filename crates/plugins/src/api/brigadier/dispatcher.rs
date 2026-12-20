use super::{reader, LITERAL, SIMPLE_EXCEPTION, SYNTAX};
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const DISPATCHER:&str="com/mojang/brigadier/CommandDispatcher";
pub(super) const ROOT_NODE:&str="com/mojang/brigadier/tree/RootCommandNode";
pub(super) const RESULTS:&str="com/mojang/brigadier/ParseResults";
pub(super) const MIRROR_ROOT:&str="io/papermc/paper/command/brigadier/ApiMirrorRootNode";

pub(super) fn is_root(class:&str)->bool{
    matches!(class,ROOT_NODE|MIRROR_ROOT)
}

impl Execution<'_>{
    pub(super) fn paper_dispatcher(&mut self,registrar:Value)->Result<Value>{
        let existing=self.field(registrar,"dispatcher");
        if existing!=Value::Null{return Ok(existing);}
        let root=self.allocate(MIRROR_ROOT,Data::Values(Vec::new()))?;
        let mut commands=self.vm.bindings.commands.iter().map(|(k,c)|(k.clone(),c.object)).collect::<Vec<_>>();
        commands.sort_unstable_by(|a,b|a.0.cmp(&b.0));
        for (name,object) in commands{
            if let Some(&event) = self.vm.bindings.registered.get(&name) {
                if !self.cancelled(event) { self.vm.heap.append_element(root,self.field(event,"literal"))?; }
                continue;
            }
            let tree=self.field(object,"tree");
            let child=if tree!=Value::Null&&self.text(self.field(tree,"name")).ok()==Some(name.as_str()){
                tree
            }else{
                let literal=self.allocate(super::LITERAL_NODE,Data::Values(Vec::new()))?;
                let label=self.string(name)?;
                self.put(literal,"name",label)?;
                if tree!=Value::Null{
                    self.put(literal,"redirect",tree)?;
                    self.put(literal,"executes",self.field(tree,"executes"))?;
                    self.put(literal,"requires",self.field(tree,"requires"))?;
                }
                literal
            };
            self.vm.heap.append_element(root,child)?;
        }
        self.put(root,"liveRoot",true.into())?;
        let dispatcher=self.new_object(DISPATCHER)?;
        self.put(dispatcher,"root",root)?;
        self.put(root,"dispatcher",dispatcher)?;
        self.put(registrar,"dispatcher",dispatcher)?;
        Ok(dispatcher)
    }

    pub(super) fn execute_parsed(&mut self,results:Value)->Result<Value>{
        let context=self.field(results,"context");
        let callback=self.field(context,"command");
        if callback==Value::Null{
            let reader=self.field(results,"reader");
            let msg=if self.vm.heap.values(self.field(context,"nodes"))?.is_empty(){"Unknown command or insufficient permission."}
                else{"Incorrect argument or incomplete command."};
            let error=self.allocate(SYNTAX,Data::Text(msg.to_owned()))?;
            let kind=self.named(SIMPLE_EXCEPTION,msg)?;
            self.put(error,"input",self.field(reader,"input"))?;
            self.put(error,"cursor",self.field(reader,"cursor"))?;
            self.put(error,"type",kind)?;
            return Err(self.throwable(error)?);
        }
        if self.field(callback,"bukkitCommand")!=Value::Null { return self.run_wrapper(callback,context); }
        self.virtual_call(callback,"run","(Lcom/mojang/brigadier/context/CommandContext;)I",&[context])
    }

    pub(super) fn command_dispatcher(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let root=self.field(this,"root");
        let result=match (m.class,m.name){
            (DISPATCHER,"<init>")=>{
                let node=if args.is_empty(){self.allocate(ROOT_NODE,Data::Values(Vec::new()))?}else{first()?};
                self.put(this,"root",node)?;
                Null
            }
            (DISPATCHER,"getRoot")=>root,
            (DISPATCHER,"register")=>{
                let build=Member::new(LITERAL,"build","()Lcom/mojang/brigadier/tree/LiteralCommandNode;");
                let node=self.command_builder(build,first()?,&[])?.ok_or_else(||Fault::missing(&build))?;
                self.virtual_call(root,"addChild","(Lcom/mojang/brigadier/tree/CommandNode;)V",&[node])?;
                node
            }
            (DISPATCHER,"parse"|"execute")=>{
                let input=first()?;
                let parsed=if self.vm.heap.class(input)?==RESULTS{input}else{
                    let source=arg(args,1)?;
                    let (input,cursor)=if self.vm.heap.class(input)?==reader::READER{
                        (self.field(input,"input"),self.field(input,"cursor").int()?)
                    }else{(input,0)};
                    let text=self.text(input)?.to_owned();
                    let offset=reader::byte_offset(&text,cursor)?;
                    self.parse_tree(root,"",source,&text,offset)?
                };
                if m.name=="execute"{self.execute_parsed(parsed)?}else{parsed}
            }
            (DISPATCHER,"getCompletionSuggestions")=>{
                let parsed=first()?;
                let suggestions=self.completion_for(parsed,args.get(1).copied().map(Value::int).transpose()?)?;
                let input=self.field(self.field(parsed,"context"),"input");
                self.java_suggestions(input,suggestions)?
            }
            (RESULTS,"getReader")=>self.field(this,"reader"),
            (RESULTS,"getContext")=>self.field(this,"context"),
            _=>return Ok(None)
        };
        Ok(Some(result))
    }
}
