use crate::java::arg;
use crate::vm::{Execution, Member, Result, Value};

const FACTORY:&str="org/bukkit/conversations/ConversationFactory";
pub(super) const CONVERSABLE:&str="org/bukkit/conversations/Conversable";
const PROMPT:&str="org/bukkit/conversations/Prompt";
const STRING:&str="org/bukkit/conversations/StringPrompt";
const MESSAGE:&str="org/bukkit/conversations/MessagePrompt";
const VALIDATING:&str="org/bukkit/conversations/ValidatingPrompt";
const FIXED_SET:&str="org/bukkit/conversations/FixedSetPrompt";
const REGEX:&str="org/bukkit/conversations/RegexPrompt";
const PLAYER_NAME:&str="org/bukkit/conversations/PlayerNamePrompt";
const VALIDATORS:[&str;5]=["org/bukkit/conversations/NumericPrompt","org/bukkit/conversations/BooleanPrompt",FIXED_SET,REGEX,PLAYER_NAME];

fn prompt(class:&str)->bool{
    matches!(class,STRING|MESSAGE|VALIDATING)||VALIDATORS.contains(&class)
}

pub(super) fn native(class:&str)->bool{
    matches!(class,FACTORY|CONVERSABLE)||prompt(class)
}

pub(super) fn assignable(name:&str,target:&str)->bool{
    match target{
        PROMPT=>prompt(name),
        VALIDATING=>VALIDATORS.contains(&name),
        _=>false,
    }
}

impl Execution<'_>{
    pub(super) fn conversation_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        Ok(Some(match (m.class,m.name){
            (FACTORY|PLAYER_NAME,"<init>")=>{
                self.put(this,"plugin",arg(args,0)?)?;
                Value::Null
            }
            (FIXED_SET,"<init>")=>{
                let options=self.iterable_items(arg(args,0)?)?;
                let options=self.list(options)?;
                self.put(this,"fixedSet",options)?;
                Value::Null
            }
            (REGEX,"<init>")=>{
                let pattern=arg(args,0)?;
                let pattern=if m.descriptor.starts_with("(Ljava/lang/String;"){
                    self.invoke(Member::new("java/util/regex/Pattern","compile","(Ljava/lang/String;)Ljava/util/regex/Pattern;"),None,&[pattern],true)?
                }else{pattern};
                self.put(this,"pattern",pattern)?;
                Value::Null
            }
            (class,"<init>") if prompt(class)=>Value::Null,
            (STRING,"blocksForInput")=>true.into(),
            (MESSAGE,"blocksForInput")=>false.into(),
            (MESSAGE,"acceptInput")=>self.virtual_call(this,"getNextPrompt",
                "(Lorg/bukkit/conversations/ConversationContext;)Lorg/bukkit/conversations/Prompt;",&[arg(args,0)?])?,
            (class,"blocksForInput") if VALIDATORS.contains(&class)||class==VALIDATING=>true.into(),
            _=>return Ok(None),
        }))
    }
}
