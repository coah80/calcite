use std::{cell::RefCell, rc::Rc};
use calcite_brigadier::{BuiltIn, Family, Flags, Kind, ROOT, StringReader, SyntaxError, Tree, arguments, parse, parse_error};
use calcite_brigadier::arguments::StringKind;

use calcite_brigadier::{Suggestions,SuggestionsBuilder};
use super::{CONTEXT, PARSED, RANGE, dispatcher, reader};
use crate::Message;
use crate::vm::{Execution, Fault, Result, Value};

#[derive(Clone, Copy, Debug)]
pub enum Parser {
    String(StringKind),
    Int(i32, i32),
    Long(i64, i64),
    Float(f32, f32),
    Double(f64, f64),
    Bool,
    Custom(Value),
}

#[derive(Clone)]
enum Parsed {
    String(String),
    Value(Value),
    Bool(bool),
}

struct Commands<'a, 'vm> {
    vm: &'a mut Execution<'vm>,
    error: Option<Fault>,
}

impl Family for Commands<'_, '_> {
    type Source = Rc<RefCell<Self>>;
    type Parser = Parser;
    type Message = BuiltIn;
    type Value = Parsed;

    fn can_use(state: &Self::Source, _: usize, _: u8) -> bool {
        let mut state = state.borrow_mut();
        if state.error.is_some() { return false; }
        if let Err(e) = state.vm.charge(5) { state.error = Some(e); return false; }
        true
    }

    fn parse_argument(parser: &Parser, reader: &mut StringReader, state: &Self::Source) -> std::result::Result<Parsed, SyntaxError<BuiltIn>> {
        Ok(match *parser {
            Parser::Custom(obj) => match state.borrow_mut().custom_argument(obj, reader) {
                Ok(value) => Parsed::Value(value),
                Err(e) => return Err(e),
            },
            Parser::String(kind) => Parsed::String(arguments::parse_string(reader, kind)?),
            Parser::Bool => Parsed::Bool(reader.read_boolean()?),
            Parser::Int(min, max) => Parsed::Value(Value::Int(arguments::parse_integer(reader, min, max)?)),
            Parser::Long(min, max) => Parsed::Value(Value::Long(arguments::parse_long(reader, min, max)?)),
            Parser::Float(min, max) => Parsed::Value(Value::Float(arguments::parse_float(reader, min, max)?)),
            Parser::Double(min, max) => Parsed::Value(Value::Double(arguments::parse_double(reader, min, max)?)),
        })
    }
}

impl Commands<'_, '_> {
    fn custom_argument(&mut self, obj: Value, reader: &mut StringReader) -> std::result::Result<Value, SyntaxError<BuiltIn>> {
        match self.vm.read_custom_argument(obj,reader) {
            Ok(value) => Ok(value),
            Err(e) => {
                if e.class != super::SYNTAX { self.error = Some(e); }
                Err(SyntaxError::at(BuiltIn::UnknownArgument,reader))
            }
        }
    }
}

pub(super) struct CommandTree {
    tree: Tree<Parser>,
    nodes: Vec<Value>,
}

impl Execution<'_> {
    fn argument_parser(&self, ty: Value) -> Result<Parser> {
        let min = self.field(ty,"min");
        let max = self.field(ty,"max");
        if self.object(ty)?.string().is_none() { return Ok(Parser::Custom(ty)); }
        Ok(match self.text(ty)? {
            "integer" => Parser::Int(min.int().unwrap_or(i32::MIN), max.int().unwrap_or(i32::MAX)),
            "longArg" => Parser::Long(min.long().unwrap_or(i64::MIN), max.long().unwrap_or(i64::MAX)),
            "floatArg" => Parser::Float(min.float().unwrap_or(f32::MIN), max.float().unwrap_or(f32::MAX)),
            "doubleArg" => Parser::Double(min.double().unwrap_or(f64::MIN), max.double().unwrap_or(f64::MAX)),
            "bool" => Parser::Bool,
            "word" => Parser::String(StringKind::Word),
            "string" => Parser::String(StringKind::Phrase),
            "greedyString" => Parser::String(StringKind::Greedy),
            _ => Parser::Custom(ty),
        })
    }

    pub(super) fn command_tree(&mut self, root: Value, label: &str, source: Value) -> Result<CommandTree> {
        let mut tree = Tree::default();
        let mut nodes = vec![Value::Null];
        let dispatcher=dispatcher::is_root(self.vm.heap.class(root)?);
        let mut pending=if dispatcher{
            self.child_nodes(root)?.into_iter().rev().map(|obj|(obj,ROOT,0)).collect::<Vec<_>>()
        }else{vec![(root,ROOT,0)]};
        while let Some((obj, parent, depth)) = pending.pop() {
            if depth > 64 || nodes.len() >= 8192 { return Err(Fault::invalid("command tree too large or cyclic")); }
            self.charge(2)?;
            let requirement = self.field(obj, "requires");
            if requirement != Value::Null && !self.virtual_call(requirement, "test", "(Ljava/lang/Object;)Z", &[source])?.truth() {
                continue;
            }
            let name = if !dispatcher&&parent == ROOT { label } else { self.text(self.field(obj, "name"))? };
            let parser = self.field(obj,"parser");
            let kind = if parser == Value::Null { Kind::Literal(name.to_owned()) }
                else { Kind::Argument { name: name.into(), parser: self.argument_parser(parser)? } };
            let executable = self.field(obj,"executes") != Value::Null;
            let node = tree.add(parent,kind,Flags { executable, ..Default::default() });
            nodes.push(obj);
            for child in self.child_nodes(obj)?.into_iter().rev() {
                pending.push((child,node,depth+1));
            }
        }
        Ok(CommandTree { tree, nodes })
    }

    fn string_range(&mut self, input: &str, range: calcite_brigadier::StringRange) -> Result<Value> {
        let obj = self.new_object(RANGE)?;
        let start_byte = range.start.min(input.len());
        let end_byte = range.end.min(input.len()).max(start_byte);
        let start = input[..start_byte].encode_utf16().count() as i32;
        let end = start + input[start_byte..end_byte].encode_utf16().count() as i32;
        self.put(obj, "start", Value::Int(start))?;
        self.put(obj, "end", Value::Int(end))?;
        Ok(obj)
    }

    fn parsed_context(&mut self, tree: &CommandTree, parsed: &calcite_brigadier::ParseResults<'_, Commands>,
        input: &str, source: Value) -> Result<Value> {
        let context = self.new_object(CONTEXT)?;
        let text = self.string(input)?;
        self.put(context, "input", text)?;
        self.put(context, "source", source)?;
        let ctx_range = if parsed.context.range.start == parsed.context.range.end && !input.is_empty() {
            calcite_brigadier::StringRange::between(0, input.len())
        } else {
            parsed.context.range
        };
        let range = self.string_range(input, ctx_range)?;
        self.put(context, "range", range)?;
        let mut nodes = Vec::with_capacity(parsed.context.nodes.len());
        for n in &parsed.context.nodes {
            let range = self.string_range(input, n.range)?;
            let node = self.new_object(PARSED)?;
            self.put(node, "node", tree.nodes[n.node])?;
            self.put(node, "range", range)?;
            nodes.push(node);
        }
        let nodes = self.list(nodes)?;
        self.put(context, "nodes", nodes)?;
        for (name, value) in &parsed.context.arguments {
            let v = match &value.value {
                Parsed::String(text) => self.string(text)?,
                Parsed::Value(number) => self.adapt(*number,"Ljava/lang/Object;")?,
                Parsed::Bool(b) => self.boxed("java/lang/Boolean", (*b).into())?,
            };
            self.put(context,&format!("arg.{name}"),v)?;
        }
        Ok(context)
    }

    pub(super) fn parse_tree(&mut self,root:Value,label:&str,source:Value,line:&str,offset:usize)->Result<Value>{
        let tree=self.command_tree(root,label,source)?;
        let state=Rc::new(RefCell::new(Commands{vm:self,error:None}));
        let mut input=StringReader::new(line);
        input.set_cursor(offset);
        let parsed=parse::<Commands>(&tree.tree,input,state.clone());
        let mut state=state.borrow_mut();
        if let Some(error)=state.error.take(){return Err(error);}
        let vm=&mut state.vm;
        let context=vm.parsed_context(&tree,&parsed,line,source)?;
        let cursor=parsed.reader.cursor();
        let found=parsed.context.find_suggestion_context(line.len());
        let start=found.start.min(line.len());
        let children=tree.tree.node(found.parent).children().iter().map(|&i|tree.nodes[i]).collect();
        let eligible=vm.list(children)?;
        let reader=vm.new_object(reader::READER)?;
        vm.put(reader,"input",vm.field(context,"input"))?;
        vm.put(reader,"cursor",Value::Int(line[..cursor].encode_utf16().count() as i32))?;
        let results=vm.new_object(dispatcher::RESULTS)?;
        vm.put(results,"context",context)?;
        vm.put(results,"reader",reader)?;
        vm.put(results,"children",eligible)?;
        vm.put(results,"offset",Value::Int(start as i32))?;
        if let Some(i)=parsed.context.command.filter(|_|parse_error(&parsed).is_none()){
            vm.put(context,"command",vm.field(tree.nodes[i],"executes"))?;
        }
        Ok(results)
    }

    pub(super) fn completion_for(&mut self,parsed:Value,cursor:Option<i32>)->Result<Suggestions<Message>>{
        let context=self.field(parsed,"context");
        let line=self.text(self.field(context,"input"))?.to_owned();
        let end=match cursor{Some(n)=>reader::byte_offset(&line,n)?,None=>line.len()};
        let line=&line[..end];
        let start=(self.field(parsed,"offset").int()? as usize).min(end);
        let mut lists=Vec::new();
        let mut builder=SuggestionsBuilder::new(line,start);
        for node in self.vm.heap.values(self.field(parsed,"children"))?.to_vec(){
            let parser=self.field(node,"parser");
            if parser==Value::Null{
                let name=self.text(self.field(node,"name"))?;
                if name.to_lowercase().starts_with(builder.remaining_lower()){builder.suggest(name);}
            }else if self.text(parser).ok()==Some("bool")&&self.field(node,"suggests")==Value::Null{
                for value in ["true","false"]{
                    if value.starts_with(builder.remaining_lower()){builder.suggest(value);}
                }
            }else{lists.push(self.provided_suggestions(node,context,line,start)?);}
        }
        lists.push(builder.build());
        Ok(Suggestions::merge(line,lists))
    }

    pub(in crate::api) fn suggest_tree(&mut self,root:Value,label:&str,sender:Value,line:&str)->Result<Suggestions<Message>>{
        let source=self.command_source(sender)?;
        let parsed=self.parse_tree(root,label,source,line,0)?;
        self.completion_for(parsed,None)
    }

    pub(in crate::api) fn run_tree(&mut self,root:Value,label:&str,sender:Value,line:&str)->Result<()>{
        let source=self.command_source(sender)?;
        let parsed=self.parse_tree(root,label,source,line,0)?;
        self.execute_parsed(parsed).map(|_|())
    }
}
