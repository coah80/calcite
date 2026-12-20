use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

const GLOBAL:&str="net/kyori/adventure/translation/GlobalTranslator";
const TRANSLATOR:&str="net/kyori/adventure/translation/Translator";
const STORE:&str="net/kyori/adventure/translation/TranslationStore";
const STRING_STORE:&str="net/kyori/adventure/translation/TranslationStore$StringBased";
const ABSTRACT_STORE:&str="net/kyori/adventure/translation/AbstractTranslationStore";
const ABSTRACT_STRING:&str="net/kyori/adventure/translation/AbstractTranslationStore$StringBased";
const MINI_TRANSLATOR:&str="net/kyori/adventure/text/minimessage/translation/MiniMessageTranslator";
const MINI_STORE:&str="net/kyori/adventure/text/minimessage/translation/MiniMessageTranslationStore";
const MAP:&str="java/util/LinkedHashMap";
const GET:&str="(Ljava/lang/Object;)Ljava/lang/Object;";

pub(super) fn native(class:&str)->bool{
    matches!(class,GLOBAL|TRANSLATOR|STORE|STRING_STORE|MINI_TRANSLATOR|MINI_STORE|ABSTRACT_STORE|ABSTRACT_STRING)
}

fn abstract_store(class:&str)->bool{
    matches!(class,ABSTRACT_STORE|ABSTRACT_STRING)
}

fn string_store(class:&str)->bool{
    matches!(class,STRING_STORE|MINI_STORE)
}

fn argument_tags(text:&str)->String{
    let mut result=String::with_capacity(text.len());
    let mut rest=text;
    while let Some(start)=rest.find('<'){
        result.push_str(&rest[..start]);
        let tail=&rest[start..];
        let parsed=["<arg:","<argument:"].iter().find_map(|prefix|{
            let digits=tail.strip_prefix(prefix)?;
            let end=digits.find('>')?;
            let index:usize=digits[..end].parse().ok()?;
            Some((index,prefix.len()+end+1))
        });
        match parsed{
            Some((index,length))=>{
                result.push_str(&format!("<calcite_argument_{index}>"));
                rest=&tail[length..];
            }
            None=>{
                result.push('<');
                rest=&tail[1..];
            }
        }
    }
    result.push_str(rest);
    result
}

pub(in crate::api) fn assignable(name:&str,target:&str)->bool{
    match target{
        TRANSLATOR=>matches!(name,GLOBAL|STORE|STRING_STORE|MINI_TRANSLATOR|MINI_STORE)||abstract_store(name),
        STORE=>(string_store(name)||abstract_store(name))&&name!=target,
        STRING_STORE=>string_store(name)&&name!=target||name==ABSTRACT_STRING,
        ABSTRACT_STORE=>name==ABSTRACT_STRING,
        _=>false,
    }
}

impl Execution<'_>{
    fn locale_tag(&mut self,locale:Value)->Result<String>{
        if locale==Value::Null{return Err(Fault::null());}
        let tag=self.virtual_call(locale,"toLanguageTag","()Ljava/lang/String;",&[])?;
        Ok(self.text(tag)?.to_owned())
    }

    fn parse_locale(&mut self,text:&str)->Result<Value>{
        let tag=self.string(text.replace('_',"-"))?;
        self.invoke(Member::new("java/util/Locale","forLanguageTag","(Ljava/lang/String;)Ljava/util/Locale;"),None,&[tag],true)
    }

    fn translation_table(&mut self,store:Value,key:Value,create:bool)->Result<Value>{
        let mut table=self.field(store,"translations");
        if table==Value::Null{
            table=self.allocate(MAP,Data::Map(Vec::new()))?;
            self.put(store,"translations",table)?;
        }
        let entry=self.virtual_call(table,"get",GET,&[key])?;
        if entry!=Value::Null||!create{return Ok(entry);}
        let entry=self.allocate(MAP,Data::Map(Vec::new()))?;
        self.map_put(table,key,entry)?;
        Ok(entry)
    }

    fn register_translation(&mut self,store:Value,key:Value,locale:Value,value:Value)->Result<()>{
        let tag=self.locale_tag(locale)?;
        let tag=self.string(tag)?;
        let entry=self.translation_table(store,key,true)?;
        if self.virtual_call(entry,"containsKey","(Ljava/lang/Object;)Z",&[tag])?.truth(){
            return Err(Fault::new("java/lang/IllegalArgumentException","translation already exists"));
        }
        self.map_put(entry,tag,value)?;
        Ok(())
    }

    fn stored_pattern(&mut self,store:Value,key:Value,locale:Value)->Result<Value>{
        let entry=self.translation_table(store,key,false)?;
        if entry==Value::Null{return Ok(Value::Null);}
        let mut tags=Vec::new();
        if locale!=Value::Null{
            let tag=self.locale_tag(locale)?;
            if let Some((language,_))=tag.split_once('-'){tags.push(language.to_owned());}
            tags.insert(0,tag);
        }
        let fallback=self.field(store,"defaultLocale");
        if fallback!=Value::Null{tags.push(self.locale_tag(fallback)?);}
        for tag in tags{
            let tag=self.string(tag)?;
            let found=self.virtual_call(entry,"get",GET,&[tag])?;
            if found!=Value::Null{return Ok(found);}
        }
        Ok(Value::Null)
    }

    pub(super) fn translator_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::Null;
        let first=||arg(args,0);
        let class=self.vm.heap.class(this).unwrap_or(m.class).to_owned();
        let store=string_store(&class)||abstract_store(m.class);
        let value=match (m.class,m.name){
            (ABSTRACT_STORE|ABSTRACT_STRING,"<init>")=>{
                self.put(this,"name",first()?)?;
                let locale=self.parse_locale("en-US")?;
                self.put(this,"defaultLocale",locale)?;
                Null
            }
            (ABSTRACT_STORE|ABSTRACT_STRING,"translationValue")=>self.stored_pattern(this,first()?,arg(args,1)?)?,
            (GLOBAL,"translator"|"get")=>self.named(GLOBAL,"adventure:global")?,
            (TRANSLATOR,"parseLocale")=>{
                let text=self.text(first()?)?.to_owned();
                self.parse_locale(&text)?
            }
            (STORE,"messageFormat")=>{
                let store=self.new_object(STRING_STORE)?;
                self.put(store,"name",first()?)?;
                let locale=self.parse_locale("en-US")?;
                self.put(store,"defaultLocale",locale)?;
                store
            }
            (MINI_STORE,"create")=>{
                let store=self.new_object(MINI_STORE)?;
                self.put(store,"name",first()?)?;
                self.put(store,"miniMessage",args.get(1).copied().unwrap_or(Null))?;
                let locale=self.parse_locale("en-US")?;
                self.put(store,"defaultLocale",locale)?;
                store
            }
            (MINI_TRANSLATOR,"<init>")=>{
                self.put(this,"miniMessage",args.first().copied().unwrap_or(Null))?;
                Null
            }
            (_,"name") if class==GLOBAL=>self.key("adventure:global")?,
            (_,"name") if matches!(class.as_str(),STRING_STORE|MINI_TRANSLATOR|MINI_STORE)||m.class==MINI_TRANSLATOR||abstract_store(m.class)=>{
                let name=self.field(this,"name");
                if name==Null{self.key("adventure:minimessage")?}else{name}
            }
            (_,"addSource"|"removeSource") if class==GLOBAL=>{
                let mut sources=self.field(this,"sources");
                if sources==Null{
                    sources=self.set(Vec::new())?;
                    self.put(this,"sources",sources)?;
                }
                let source=first()?;
                if source==Null{return Err(Fault::null());}
                if source==this{return Err(Fault::new("java/lang/IllegalArgumentException","GlobalTranslation"));}
                let method=if m.name=="addSource"{"add"}else{"remove"};
                self.virtual_call(sources,method,"(Ljava/lang/Object;)Z",&[source])?
            }
            (_,"sources") if class==GLOBAL=>{
                let sources=self.field(this,"sources");
                if sources==Null{self.set(Vec::new())?}else{
                    let items=self.iterable_items(sources)?;
                    self.set(items)?
                }
            }
            (_,"defaultLocale") if store=>{
                if first()?==Null{return Err(Fault::null());}
                self.put(this,"defaultLocale",first()?)?;
                Null
            }
            (_,"register") if store=>{
                self.register_translation(this,first()?,arg(args,1)?,arg(args,2)?)?;
                Null
            }
            (_,"registerAll") if store=>{
                let locale=first()?;
                let source=arg(args,1)?;
                if self.is_instance(source,"java/util/Map")?{
                    for (key,value) in self.pairs(source)?.to_vec(){self.register_translation(this,key,locale,value)?;}
                }else if self.is_instance(source,"java/util/ResourceBundle")?{
                    let escape=args.get(2).is_some_and(|v|v.truth());
                    let keys=self.virtual_call(source,"keySet","()Ljava/util/Set;",&[])?;
                    for key in self.iterable_items(keys)?{
                        let text=self.virtual_call(source,"getString","(Ljava/lang/String;)Ljava/lang/String;",&[key])?;
                        let text=if escape{let raw=self.text(text)?.replace('\'',"''");self.string(raw)?}else{text};
                        let value=if abstract_store(m.class){
                            self.virtual_call(this,"parse","(Ljava/lang/String;Ljava/util/Locale;)Ljava/lang/Object;",&[text,locale])?
                        }else{text};
                        self.register_translation(this,key,locale,value)?;
                    }
                }else{
                    for key in self.iterable_items(source)?{
                        let value=self.virtual_call(arg(args,2)?,"apply",GET,&[key])?;
                        self.register_translation(this,key,locale,value)?;
                    }
                }
                Null
            }
            (_,"unregister") if store=>{
                let table=self.field(this,"translations");
                if table!=Null{self.virtual_call(table,"remove",GET,&[first()?])?;}
                Null
            }
            (_,"contains") if store=>{
                let entry=self.translation_table(this,first()?,false)?;
                if entry==Null{false.into()}else if let Some(&locale)=args.get(1){
                    let tag=self.locale_tag(locale)?;
                    let tag=self.string(tag)?;
                    self.virtual_call(entry,"containsKey","(Ljava/lang/Object;)Z",&[tag])?
                }else{true.into()}
            }
            (_,"canTranslate") if store=>(self.translation_table(this,first()?,false)?!=Null).into(),
            (_,"translate") if class==MINI_STORE=>Null,
            (_,"translate") if class==STRING_STORE&&m.descriptor.starts_with("(Ljava/lang/String;")=>{
                let pattern=self.stored_pattern(this,first()?,arg(args,1)?)?;
                if pattern==Null{Null}else{
                    let format=self.new_object("java/text/MessageFormat")?;
                    self.invoke(Member::new("java/text/MessageFormat","<init>","(Ljava/lang/String;Ljava/util/Locale;)V"),Some(format),&[pattern,arg(args,1)?],true)?;
                    format
                }
            }
            (_,"translate") if class==MINI_STORE&&m.descriptor.starts_with("(Lnet/kyori/adventure/text/TranslatableComponent;")=>{
                let key=self.virtual_call(first()?,"key","()Ljava/lang/String;",&[])?;
                let pattern=self.stored_pattern(this,key,arg(args,1)?)?;
                if pattern==Null{Null}else{
                    let text=argument_tags(self.text(pattern)?);
                    let arguments=self.virtual_call(first()?,"args","()Ljava/util/List;",&[])?;
                    let mut pairs=Vec::new();
                    for (index,argument) in self.iterable_items(arguments)?.into_iter().enumerate(){
                        pairs.push((self.string(format!("calcite_argument_{index}"))?,argument));
                    }
                    let resolver=self.allocate(MAP,Data::Map(pairs))?;
                    let message=self.mini_with(self.field(this,"miniMessage"),&text,&[resolver])?;
                    self.component(message)?
                }
            }
            (MINI_TRANSLATOR,"translate") if m.descriptor.starts_with("(Lnet/kyori/adventure/text/TranslatableComponent;")=>{
                let key=self.virtual_call(first()?,"key","()Ljava/lang/String;",&[])?;
                let text=self.virtual_call(this,"getMiniMessageString","(Ljava/lang/String;Ljava/util/Locale;)Ljava/lang/String;",&[key,arg(args,1)?])?;
                if text==Null{Null}else{
                    let text=self.text(text)?.to_owned();
                    let message=self.mini_message(&text,&[])?;
                    self.component(message)?
                }
            }
            (_,"translate") if matches!(class.as_str(),GLOBAL|STRING_STORE)||m.class==MINI_TRANSLATOR=>Null,
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
