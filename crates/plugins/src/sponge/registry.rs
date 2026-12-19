use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value,reference_type};

const TYPES:&str="org/spongepowered/api/registry/RegistryTypes";
const REGISTRY:&str="org/spongepowered/api/registry/Registry";
const REFERENCE:&str="org/spongepowered/api/registry/DefaultedRegistryReference";
const ITEM:&str="org/spongepowered/api/item/ItemType";
const ITEMS:&str="org/spongepowered/api/item/ItemTypes";
const ENCHANTMENT:&str="org/spongepowered/api/item/enchantment/EnchantmentType";
const ENCHANTMENTS:&str="org/spongepowered/api/item/enchantment/EnchantmentTypes";
const DYES:&str="org/spongepowered/api/data/type/DyeColors";
const DYE:&str="org/spongepowered/api/data/type/DyeColor";
const COLOR:&str="org/spongepowered/api/util/Color";
const RESOURCE:&str="org/spongepowered/api/ResourceKey";
const KEY:&str="org/spongepowered/api/data/Key";
const TAG:&str="org/spongepowered/api/tag/Tag";
pub(super) const STAT:&str="org/spongepowered/api/statistic/Statistic";
const DYE_NAMES:[&str;16]=["minecraft:white","minecraft:orange","minecraft:magenta","minecraft:light_blue","minecraft:yellow","minecraft:lime","minecraft:pink","minecraft:gray","minecraft:light_gray","minecraft:cyan","minecraft:purple","minecraft:blue","minecraft:brown","minecraft:green","minecraft:red","minecraft:black"];

fn entries(exec:&Execution<'_>,kind:&str)->Result<&'static [&'static str]>{
    Ok(match kind{
        ITEM=>(exec.vm.environment.registry)("minecraft:item"),
        ENCHANTMENT=>(exec.vm.environment.registry)("minecraft:enchantment"),
        DYE=>&DYE_NAMES,
        _=>return Err(Fault::new("org/spongepowered/api/registry/RegistryNotFoundException",kind))
    })
}

pub(super) fn field(exec:&mut Execution<'_>,m:Member<'_>)->Result<Option<Value>>{
    let kind=match (m.class,m.name){
        ("org/spongepowered/api/data/Keys",_) if m.descriptor=="Lorg/spongepowered/api/data/Key;"=>return exec.named(KEY,&format!("sponge:{}",m.name.to_ascii_lowercase())).map(Some),
        ("org/spongepowered/api/world/DefaultWorldKeys","DEFAULT")=>return exec.named(RESOURCE,"minecraft:overworld").map(Some),
        ("org/spongepowered/api/service/economy/transaction/ResultType","SUCCESS"|"FAILED")=>return exec.named(m.class,m.name).map(Some),
        ("org/spongepowered/api/tag/ItemTypeTags",_)=>return exec.named(TAG,&format!("minecraft:{}",m.name.to_ascii_lowercase())).map(Some),
        (TYPES,"ITEM_TYPE")|(ITEMS,_)=>ITEM,
        (TYPES,"ENCHANTMENT_TYPE")|(ENCHANTMENTS,_)=>ENCHANTMENT,
        (TYPES,"DYE_COLOR")|(DYES,_)=>DYE,
        ("org/spongepowered/api/statistic/Statistics","PLAY_TIME")=>STAT,
        ("org/spongepowered/api/entity/EntityTypes","ITEM")=>"org/spongepowered/api/entity/EntityType",
        ("org/spongepowered/api/service/economy/transaction/TransactionTypes","DEPOSIT"|"WITHDRAW"|"TRANSFER")=>"org/spongepowered/api/service/economy/transaction/TransactionType",
        _=>return Ok(None)
    };
    if m.class==TYPES{return exec.named(reference_type(m.descriptor).ok_or_else(Fault::null)?,kind).map(Some);}
    let key=format!("minecraft:{}",m.name.to_ascii_lowercase());
    if matches!(kind,ITEM|ENCHANTMENT|DYE)&&!entries(exec,kind)?.contains(&key.as_str()){return Ok(None);}
    let reference=exec.named(REFERENCE,&format!("{kind}/{key}"))?;
    let value=exec.named(kind,&key)?;
    exec.put(reference,"value",value)?;
    Ok(Some(reference))
}

pub(super) fn dispatch(exec:&mut Execution<'_>,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
    let first=||arg(args,0);
    let value=match (m.class,m.name){
        (REFERENCE,"get")=>exec.field(this,"value"),
        (KEY,"from")=>exec.named(KEY,&exec.text(first()?)?.to_owned())?,
        (ITEMS|ENCHANTMENTS|DYES|super::GAME,"registry")=>{
            let kind=match m.class{ITEMS=>ITEM,ENCHANTMENTS=>ENCHANTMENT,DYES=>DYE,_=>exec.text(first()?)?}.to_owned();
            entries(exec,&kind)?;
            exec.named(REGISTRY,&kind)?
        }
        (REGISTRY,"value"|"findValue"|"valueKey"|"findValueKey")=>{
            let kind=exec.text(this)?.to_owned();
            let inverse=m.name.ends_with("Key");
            let input=first()?;
            let key=exec.text(input)?.to_owned();
            let found=if (!inverse||exec.vm.heap.class(input)?==kind)&&entries(exec,&kind)?.contains(&key.as_str()){
                exec.named(if inverse{RESOURCE}else{&kind},&key)?
            }else{Value::Null};
            if m.name.starts_with("find"){exec.boxed("java/util/Optional",found)?}
            else if found==Value::Null{return Err(Fault::new("org/spongepowered/api/registry/ValueNotFoundException",key));}
            else{found}
        }
        (REGISTRY,"stream")=>{
            let kind=exec.text(this)?.to_owned();
            let keys=entries(exec,&kind)?;
            exec.charge(keys.len())?;
            let values=keys.iter().map(|key|exec.named(&kind,key)).collect::<Result<_>>()?;
            exec.value_stream("java/util/stream/Stream",values)?
        }
        (ENCHANTMENT,"registryType")=>exec.named("org/spongepowered/api/registry/DefaultedRegistryType",ENCHANTMENT)?,
        (ITEM|DYE|ENCHANTMENT,"key")=>exec.named(RESOURCE,&exec.text(this)?.to_owned())?,
        (ITEM,"is")=>{
            let id=(exec.vm.environment.entry_id)("minecraft:item",exec.text(this)?);
            let members=exec.server()?.tag_entries("minecraft:item",exec.text(first()?)?);
            id.zip(members).is_some_and(|(id,entries)|entries.contains(&id)).into()
        }
        (DYE,"color")|(COLOR,"ofRgb")=>{
            let rgb=if m.class==DYE{
                let name=exec.text(this)?;
                let index=DYE_NAMES.iter().position(|&key|key==name).ok_or_else(Fault::null)?;
                (exec.vm.environment.dye_color)(index,false)
            }else{first()?.int()?};
            exec.boxed(COLOR,Value::Int(rgb&0xffffff))?
        }
        (COLOR,"rgb")=>exec.field(this,"value"),
        _=>return Ok(None)
    };
    Ok(Some(value))
}
