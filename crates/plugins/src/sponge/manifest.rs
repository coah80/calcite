use crate::archive::Archive;
use crate::manifest::{Dependency, Manifest, Order, Platform};
use crate::vm::Class;
use ristretto_classfile::attributes::{Annotation, AnnotationElement};
use serde_json::{Value as Json, json};

const DESCRIPTOR:&str="META-INF/sponge_plugins.json";
const LEGACY:&str="Lorg/spongepowered/api/plugin/Plugin;";
const MODERN:&str="Lorg/spongepowered/plugin/builtin/jvm/Plugin;";

fn json_file(archive:&Archive,path:&str)->Result<Option<Json>,String>{
    let Some(bytes)=archive.read(path)? else{return Ok(None)};
    if bytes.len()>1<<20{return Err(format!("{path} exceeds 1 MiB"));}
    serde_json::from_slice(&bytes).map(Some).map_err(|e|format!("{path}: {e}"))
}

fn annotation<'a>(class:&'a Class,descriptor:&str)->Option<&'a Annotation>{
    class.annotations(&class.file.attributes).iter().find(|a|class.utf8(a.type_index).ok()==Some(descriptor))
}

fn attributes(class:&Class,annotation:&Annotation)->Result<Json,String>{
    let mut result=json!({});
    for pair in &annotation.elements{
        let key=class.utf8(pair.name_index).map_err(|e|e.to_string())?;
        result[key]=match &pair.value{
            AnnotationElement::String{const_value_index}=>Json::from(class.utf8(*const_value_index).map_err(|e|e.to_string())?),
            AnnotationElement::Boolean{const_value_index}=>Json::from(*class.file.constant_pool.try_get_integer(*const_value_index).map_err(|e|e.to_string())?!=0),
            AnnotationElement::Array{values} if key=="dependencies"=>{
                let mut deps=Vec::new();
                for value in values{
                    if let AnnotationElement::Annotation{annotation}=value{deps.push(attributes(class,annotation)?);}
                }
                Json::Array(deps)
            }
            _=>continue
        };
    }
    Ok(result)
}

fn required<'a>(metadata:&'a Json,key:&str)->Result<&'a str,String>{
    metadata[key].as_str().filter(|s|!s.trim().is_empty()).ok_or_else(||format!("missing Sponge {key}"))
}

fn dependency(value:&Json)->Result<Json,String>{
    if let Some(spec)=value.as_str(){
        let (kind,spec)=spec.split_once(':').unwrap_or(("required-after",spec));
        let (name,version)=spec.split_once('@').unwrap_or((spec,""));
        return Ok(json!({"id":name,"version":version,"optional":!kind.starts_with("required"),"load-order":if kind.ends_with("before"){"before"}else{"after"}}));
    }
    let mut item=value.clone();
    required(&item,"id")?;
    if let Some(optional)=item.get("optional") && !optional.is_boolean(){return Err("invalid Sponge dependency optional flag".into());}
    if let Some(version)=item.get("version") && !version.is_string(){return Err("invalid Sponge dependency version".into());}
    if item.get("load-order").is_none(){item["load-order"]=Json::from("after");}
    Ok(item)
}

fn manifest(platform:Platform,mut metadata:Json,defaults:&Json,legacy:bool)->Result<Manifest,String>{
    let name=required(&metadata,"id")?.to_owned();
    if name.len()>128||!name.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'_'|b'-')){
        return Err(format!("invalid Sponge plugin id {name:?}"));
    }
    let main=required(&metadata,"entrypoint")?.replace('.',"/");
    let version=metadata["version"].as_str().filter(|s|!s.is_empty()).unwrap_or("unknown").to_owned();
    let mut entries=Vec::<Json>::new();
    for source in [defaults,&metadata]{
        if let Some(list)=source.get("dependencies"){
            for item in list.as_array().ok_or("invalid Sponge dependencies")?{
                let item=dependency(item)?;
                if let Some(previous)=entries.iter_mut().find(|v|v["id"]==item["id"]){*previous=item;}else{entries.push(item);}
            }
        }
    }
    let mut dependencies=Vec::new();
    for dep in &entries{
        let id=required(dep,"id")?;
        let order=match required(dep,"load-order")?.to_ascii_lowercase().as_str(){
            "after"=>Order::Before,"before"=>Order::After,"undefined"|"none"=>Order::Omit,
            other=>return Err(format!("invalid Sponge load order {other}"))
        };
        if id=="spongeapi"{metadata["api-version"]=dep["version"].clone();}
        if matches!(id,"spongeapi"|"minecraft"|"sponge"){continue;}
        dependencies.push(Dependency{name:id.to_owned(),required:!dep["optional"].as_bool().unwrap_or(false),classpath:true,order});
    }
    metadata["dependencies"]=Json::Array(entries);
    metadata["sponge-legacy"]=legacy.into();
    Ok(Manifest{name,main,version,metadata,platform,dependencies,provides:Vec::new()})
}

fn modern(archive:&Archive,platform:Platform,root:Json)->Result<Vec<Manifest>,String>{
    if root["loader"]["name"]!="java_plain"{return Err("unsupported Sponge loader".into());}
    let defaults=&root["global"];
    if !defaults.is_null()&&!defaults.is_object(){return Err("invalid Sponge global defaults".into());}
    let plugins=root["plugins"].as_array().filter(|v|!v.is_empty()).ok_or("missing Sponge plugins")?;
    let mut result=Vec::new();
    let mut ids=std::collections::HashSet::new();
    for entry in plugins{
        let mut fields=defaults.as_object().cloned().unwrap_or_default();
        fields.remove("dependencies");
        fields.extend(entry.as_object().ok_or("invalid Sponge plugin")?.clone());
        let info=manifest(platform,Json::Object(fields),defaults,false)?;
        if !ids.insert(info.name.to_ascii_lowercase()){return Err(format!("duplicate Sponge plugin {}",info.name));}
        let bytes=archive.read(&format!("{}.class",info.main))?.ok_or_else(||format!("missing Sponge entry point {}",info.main))?;
        if bytes.len()>8<<20{return Err("Sponge entry point exceeds class limit".into());}
        let class=Class::parse(0,0,&info.main,&bytes).map_err(|e|e.to_string())?;
        let plugin=annotation(&class,MODERN).ok_or_else(||format!("missing @Plugin on {}",info.main))?;
        let values=attributes(&class,plugin)?;
        if let Some(id)=values["value"].as_str()&&id!=info.name{return Err(format!("Sponge id mismatch on {}",info.main));}
        result.push(info);
    }
    Ok(result)
}

pub(crate) fn discover(archive:&Archive,platform:Platform)->Result<Vec<Manifest>,String>{
    if let Some(root)=json_file(archive,DESCRIPTOR)?{return modern(archive,platform,root);}
    let mut result=Vec::new();
    let mut remaining=256usize<<20;
    for path in archive.names(){
        let Some(name)=path.strip_suffix(".class").filter(|s|!s.starts_with("META-INF/"))else{continue};
        let Some(bytes)=archive.read(path)?else{continue};
        remaining=remaining.checked_sub(bytes.len()).ok_or("legacy plugin scan exceeds class limit")?;
        if !bytes.windows(LEGACY.len()).any(|w|w==LEGACY.as_bytes()){continue;}
        let class=Class::parse(0,0,name,&bytes).map_err(|e|e.to_string())?;
        let Some(plugin)=annotation(&class,LEGACY)else{continue};
        let mut metadata=attributes(&class,plugin)?;
        let id=required(&metadata,"id")?.to_owned();
        let file=json_file(archive,"mcmod.info")?.unwrap_or_default();
        let entries=file.as_array().or_else(||file["modList"].as_array());
        let defaults=entries.and_then(|entries|entries.iter().find(|v|v["modid"]==id))
            .or_else(||(file["modid"]==id).then_some(&file)).unwrap_or(&Json::Null);
        if let Some(fields)=defaults.as_object(){
            for (key,value) in fields{
                if key!="dependencies"&&metadata[key].as_str().is_none_or(str::is_empty){metadata[key]=value.clone();}
            }
        }
        metadata["entrypoint"]=Json::from(name);
        result.push(manifest(platform,metadata,defaults,true)?);
    }
    if result.is_empty(){return Err("no plugin descriptor found".into());}
    Ok(result)
}
