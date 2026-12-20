use calcite_brigadier::{Suggestions,StringRange,Suggestion};

use super::reader::byte_offset;
use super::RANGE;
use crate::Message;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(super) const BUILDER:&str="com/mojang/brigadier/suggestion/SuggestionsBuilder";
pub(super) const RESULT:&str="com/mojang/brigadier/suggestion/Suggestions";
pub(super) const ENTRY:&str="com/mojang/brigadier/suggestion/Suggestion";
const METHOD:&str="(Lcom/mojang/brigadier/context/CommandContext;Lcom/mojang/brigadier/suggestion/SuggestionsBuilder;)Ljava/util/concurrent/CompletableFuture;";

impl Execution<'_>{
    fn suggestion_builder(&mut self,input:Value,offset:i32)->Result<Value>{
        let start = byte_offset(self.text(input)?,offset)?;
        let remaining=self.string(self.text(input)?[start..].to_owned())?;
        let builder=self.allocate(BUILDER,Data::Values(Vec::new()))?;
        self.put(builder,"input",input)?;
        self.put(builder,"remaining",remaining)?;
        self.put(builder,"start",Value::Int(offset))?;
        Ok(builder)
    }

    pub(super) fn provided_suggestions(&mut self,node:Value,context:Value,line:&str,start:usize)->Result<Suggestions<Message>>{
        let callback=self.field(node,"suggests");
        let command=self.field(callback,"bukkitCommand");
        if command!=Value::Null {
            let sender=self.field(self.field(context,"source"),"sender");
            let (label,rest)=line.split_once(' ').unwrap_or((line,""));
            return self.bukkit_suggestions(command,sender,label,rest,line);
        }
        let parser=self.field(node,"parser");
        let input=self.field(context,"input");
        let builder=self.suggestion_builder(input,line[..start].encode_utf16().count() as i32)?;
        let future=if callback!=Value::Null {
            self.virtual_call(callback,"getSuggestions",METHOD,&[context,builder])?
        }else if let Some(future)=self.override_call(parser,"listSuggestions",METHOD,&[context,builder])? {
            future
        }else{
            return Ok(Suggestions::empty());
        };
        let output=self.field(future,"result");
        if output==Value::Null {return Ok(Suggestions::empty());}
        let entries=self.vm.heap.values(output)?.iter().copied().take(4096).collect::<Vec<_>>();
        let mut suggestions=Vec::with_capacity(entries.len());
        for entry in entries {
            let range=self.field(entry,"range");
            let start=byte_offset(line,self.field(range,"start").int()?)?;
            let end=byte_offset(line,self.field(range,"end").int()?)?;
            let text=self.text(self.field(entry,"text"))?.to_owned();
            if start>end || text.len()>32767 || line[start..end]==text {continue;}
            let tooltip=self.field(entry,"tooltip");
            let tooltip=if tooltip==Value::Null {None}else{Some(self.message(tooltip)?)};
            suggestions.push(Suggestion{range:StringRange::between(start,end),text,tooltip,integer:self.field(entry,"integer").int().ok()});
        }
        Ok(Suggestions::create(line,suggestions))
    }

    pub(in crate::api) fn java_suggestions(&mut self,input:Value,suggestions:Suggestions<Message>)->Result<Value>{
        let mut entries=Vec::new();
        for suggestion in suggestions.list{
            let range=self.new_object(RANGE)?;
            let line=self.text(input)?;
            let start=line[..suggestion.range.start].encode_utf16().count();
            let end=line[..suggestion.range.end].encode_utf16().count();
            self.put(range,"start",Value::Int(start as i32))?;
            self.put(range,"end",Value::Int(end as i32))?;
            let item=self.new_object(ENTRY)?;
            self.put(item,"range",range)?;
            let text=self.string(suggestion.text)?;
            self.put(item,"text",text)?;
            if let Some(tooltip)=suggestion.tooltip{
                let component=self.component(tooltip)?;
                self.put(item,"tooltip",component)?;
            }
            entries.push(item);
        }
        let result=self.allocate(RESULT,Data::Values(entries))?;
        self.completed_future(result)
    }

    pub(super) fn suggestion_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let value=match (m.class,m.name) {
            (BUILDER,"getInput"|"getStart"|"getRemaining")=>self.field(this,&m.name[3..].to_ascii_lowercase()),
            (BUILDER,"getRemainingLowerCase")=>self.string(self.text(self.field(this,"remaining"))?.to_lowercase())?,
            (BUILDER,"restart"|"createOffset")=>{
                let offset=if m.name=="restart"{self.field(this,"start")}else{first()?};
                self.suggestion_builder(self.field(this,"input"),offset.int()?)?
            }
            (BUILDER,"add")=>{
                let entries=self.vm.heap.values(first()?)?.to_vec();
                self.vm.heap.reserve(entries.len()*size_of::<Value>())?;
                self.vm.heap.values_mut(this)?.extend(entries);
                this
            }
            (BUILDER,"suggest")=>{
                let range=self.new_object(RANGE)?;
                let end=self.text(self.field(this,"input"))?.encode_utf16().count();
                self.put(range,"start",self.field(this,"start"))?;
                self.put(range,"end",Value::Int(end as i32))?;
                let suggestion=self.new_object(ENTRY)?;
                self.put(suggestion,"range",range)?;
                let mut text=first()?;
                if let Value::Int(n)=text{
                    self.put(suggestion,"integer",text)?;
                    text=self.string(n.to_string())?;
                }
                self.put(suggestion,"text",text)?;
                if let Some(&tooltip)=args.get(1){self.put(suggestion,"tooltip",tooltip)?;}
                self.vm.heap.reserve(size_of::<Value>())?;
                self.vm.heap.values_mut(this)?.push(suggestion);
                this
            }
            (BUILDER,"build"|"buildFuture")=>{
                let items=self.vm.heap.values(this)?.to_vec();
                let result=self.allocate(RESULT,Data::Values(items))?;
                if m.name=="buildFuture"{self.completed_future(result)?}else{result}
            }
            (RESULT,"empty")=>{
                let result=self.allocate(RESULT,Data::Values(Vec::new()))?;
                self.completed_future(result)?
            }
            (RESULT,"getList")=>self.list(self.vm.heap.values(this)?.to_vec())?,
            (RESULT,"isEmpty")=>self.vm.heap.values(this)?.is_empty().into(),
            (ENTRY,"getText"|"getRange"|"getTooltip")=>self.field(this,&m.name[3..].to_ascii_lowercase()),
            (ENTRY,"<init>")=>{
                self.put(this,"range",first()?)?;
                self.put(this,"text",arg(args,1)?)?;
                if let Some(&tooltip)=args.get(2){self.put(this,"tooltip",tooltip)?;}
                Null
            }
            (BUILDER,"<init>")=>{
                let builder=self.suggestion_builder(first()?,args.last().ok_or_else(Fault::null)?.int()?)?;
                self.object_mut(this)?.fields=std::mem::take(&mut self.object_mut(builder)?.fields);
                self.object_mut(this)?.data=Data::Values(Vec::new());
                Null
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
