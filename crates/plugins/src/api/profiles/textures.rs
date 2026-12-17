use calcite_java_core::base64;
use serde_json::{Map,Value as Json,json};
use ureq::http::Uri;

use super::PROPERTY;
use crate::ProfileProperty;
use crate::java::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

pub(in crate::api) const TEXTURES:&str="org/bukkit/profile/PlayerTextures";
pub(in crate::api) const MODEL:&str="org/bukkit/profile/PlayerTextures$SkinModel";
const NAME:&str="textures";

fn texture_url(url:&str)->bool {
    let Ok(uri)=url.parse::<Uri>() else{return false};
    matches!(uri.scheme_str(),Some("http"|"https"))
        && uri.authority().is_some_and(|a|a.as_str().eq_ignore_ascii_case("textures.minecraft.net"))
        && uri.path().strip_prefix("/texture/").is_some_and(|id|!id.is_empty()&&id.bytes().all(|c|c.is_ascii_hexdigit()))
}

fn decode(input:&str)->Option<Json>{
    if input.len()>32767{return None;}
    serde_json::from_slice(&base64::decode(input)?).ok()
}

fn texture<'a>(document:&'a Json,kind:&str)->Option<&'a str>{
    document.get(NAME)?.get(kind)?.get("url")?.as_str().filter(|url|texture_url(url))
}

impl Execution<'_>{
    pub(super) fn player_textures(&mut self,profile:Value)->Result<Value>{
        let textures=self.new_object(TEXTURES)?;
        self.put(textures,"profile",profile)?;
        Ok(textures)
    }

    fn texture_property(&self,profile:Value)->Result<Value>{
        let Some(index)=self.profile_property(profile,NAME)? else{return Ok(Value::Null)};
        Ok(self.vm.heap.values(self.field(profile,"properties"))?[index])
    }

    fn replace_textures(&mut self,profile:Value,property:Value)->Result<()>{
        if property!=Value::Null{return self.set_property(profile,property);}
        if let Some(index)=self.profile_property(profile,NAME)?{
            self.vm.heap.values_mut(self.field(profile,"properties"))?.remove(index);
        }
        Ok(())
    }

    pub(super) fn copy_textures(&mut self,profile:Value,from:Value)->Result<()>{
        let property=if from==Value::Null{Value::Null}else{self.texture_property(self.field(from,"profile"))?};
        self.replace_textures(profile,property)
    }

    pub(super) fn texture_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let profile=self.field(this,"profile");
        let property=self.texture_property(profile)?;
        let payload=self.field(property,"value");
        let document=self.text(payload).ok().and_then(decode).unwrap_or_default();
        let slim=document.pointer("/textures/SKIN/metadata/model").and_then(Json::as_str)==Some("slim");
        let result=match m.name{
            "getSkin"|"getCape"=>{
                let key=if m.name=="getSkin"{"SKIN"}else{"CAPE"};
                match texture(&document,key){
                    Some(url)=>self.allocate("java/net/URL",Data::Text(url.to_owned()))?,
                    None=>Value::Null,
                }
            }
            "getSkinModel"=>self.enum_value(MODEL,if slim&&texture(&document,"SKIN").is_some(){"SLIM"}else{"CLASSIC"})?,
            "isEmpty"=>(texture(&document,"SKIN").is_none()&&texture(&document,"CAPE").is_none()).into(),
            "isSigned"=>{
                let encoded=self.field(property,"signature");
                let signature=self.text(encoded).ok().filter(|s|s.len()<=1024).and_then(base64::decode);
                if let Some(signature)=signature{
                    self.charge(4096)?;
                    self.server()?.signed_property(self.text(payload)?.as_bytes(),&signature).into()
                }else{false.into()}
            }
            "getTimestamp"=>Value::Long(document.get("timestamp").and_then(Json::as_i64).unwrap_or_default()),
            "clear"=>{self.replace_textures(profile,Value::Null)?;Value::Null}
            "setSkin"|"setCape"=>{
                let input=arg(args,0)?;
                let key=if m.name=="setSkin"{"SKIN"}else{"CAPE"};
                let mut textures=Map::new();
                for kind in ["SKIN","CAPE"]{
                    if kind!=key&&let Some(url)=texture(&document,kind){
                        let mut item=json!({"url":url});
                        if kind=="SKIN"&&slim{item["metadata"]=json!({"model":"slim"});}
                        textures.insert(kind.to_owned(),item);
                    }
                }
                if input!=Value::Null{
                    let url=self.text(input)?;
                    if !texture_url(url){
                        return Err(Fault::new("java/lang/IllegalArgumentException","expected a Minecraft texture URL"));
                    }
                    let mut item=json!({"url":url});
                    if key=="SKIN"&&args.get(1).is_some_and(|&v|self.text(v).ok()==Some("SLIM")){
                        item["metadata"]=json!({"model":"slim"});
                    }
                    textures.insert(key.to_owned(),item);
                }
                let replacement=if textures.is_empty(){Value::Null}else{
                    let value=base64::encode(json!({"textures":textures}).to_string().as_bytes());
                    if value.len()>32767{return Err(Fault::invalid("texture property too large"));}
                    self.property_value(PROPERTY,ProfileProperty{name:NAME.into(),value,signature:None})?
                };
                self.replace_textures(profile,replacement)?;
                Value::Null
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn skins_use_the_texture_service(){
        assert!(texture_url("http://textures.minecraft.net/texture/0aBCd"));
        assert!(texture_url("https://textures.minecraft.net/texture/a1"));
        for invalid in ["file:///texture/fd","https://textures.minecraft.net.invalid/texture/fd","https://user@textures.minecraft.net/texture/a","https://textures.minecraft.net/texture/../b"]{
            assert!(!texture_url(invalid));
        }
    }
}
