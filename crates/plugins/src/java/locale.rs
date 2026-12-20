use icu_locale_core::Locale;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};
use super::arg;

pub(super) const LOCALE:&str="java/util/Locale";
pub(super) const BUILDER:&str="java/util/Locale$Builder";

#[derive(Default)]
struct Parts{
    language:String,
    region:String,
    script:String,
    variant:String,
    extensions:String,
}

fn invalid(tag:&str)->Fault{
    Fault::new("java/util/IllformedLocaleException",format!("invalid language tag {tag}"))
}

impl Parts{
    fn from_name(name:&str)->Self{
        let (base,extra)=name.split_once("_#").unwrap_or((name,""));
        let mut base=base.splitn(3,'_');
        let (script,extensions)=match extra.split_once('_'){
            Some(values)=>values,
            None if extra.len()==4=>(extra,""),
            None=>("",extra),
        };
        Self{
            language:base.next().unwrap_or_default().to_owned(),
            region:base.next().unwrap_or_default().to_owned(),
            variant:base.next().unwrap_or_default().to_owned(),
            script:script.to_owned(),
            extensions:extensions.to_owned(),
        }
    }

    fn from_tag(mut tag:&str,strict:bool)->Result<Self>{
        if tag.is_empty(){return Ok(Self::default());}
        if tag.len()>4096{return Err(invalid("too long"));}
        let locale=loop{
            if let Ok(locale)=tag.parse::<Locale>(){break locale;}
            if strict{return Err(invalid(tag));}
            let Some((prefix,_))=tag.rsplit_once('-')else{return Ok(Self::default());};
            tag=prefix;
        };
        let id=locale.id;
        Ok(Self{
            language:if id.language.as_str()=="und"{String::new()}else{id.language.to_string()},
            region:id.region.map(|v|v.to_string()).unwrap_or_default(),
            script:id.script.map(|v|v.to_string()).unwrap_or_default(),
            variant:id.variants.iter().map(ToString::to_string).collect::<Vec<_>>().join("_"),
            extensions:locale.extensions.to_string(),
        })
    }

    fn name(&self)->String{
        let mut name=self.language.to_ascii_lowercase();
        let extended=!self.script.is_empty()||!self.extensions.is_empty();
        if !self.region.is_empty()||!self.variant.is_empty()||extended{
            name.push('_');
            name.push_str(&self.region.to_ascii_uppercase());
        }
        if !self.variant.is_empty(){
            name.push('_');
            name.push_str(&self.variant);
        }
        if extended{
            name.push_str("_#");
            name.push_str(&self.script);
            if !self.script.is_empty()&&!self.extensions.is_empty(){name.push('_');}
            name.push_str(&self.extensions);
        }
        name
    }

    fn tag(&self)->String{
        let mut tag=if self.language.is_empty(){"und".to_owned()}else{self.language.to_ascii_lowercase()};
        for value in [&self.script,&self.region,&self.variant,&self.extensions]{
            if !value.is_empty(){tag.push('-');tag.push_str(&value.replace('_',"-"));}
        }
        tag
    }
}

impl Execution<'_>{
    pub(super) fn locale_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        if m.class==BUILDER{
            let mut parts=if m.name=="<init>"{Parts::default()}else{Parts::from_name(self.text(this)?)};
            match m.name{
                "<init>"|"clear"=>parts=Parts::default(),
                "clearExtensions"=>parts.extensions.clear(),
                "setLanguageTag"=>parts=Parts::from_tag(self.text(first()?)?,true)?,
                "setLocale"=>parts=Parts::from_name(self.text(first()?)?),
                "setLanguage"|"setRegion"|"setScript"|"setVariant"=>{
                    let value=first()?;
                    let value=if value==Value::Null{""}else{self.text(value)?};
                    match m.name{
                        "setLanguage"=>parts.language=value.to_owned(),
                        "setRegion"=>parts.region=value.to_owned(),
                        "setScript"=>parts.script=value.to_owned(),
                        _=>parts.variant=value.to_owned(),
                    }
                    let canonical=Parts::from_tag(&parts.tag(),true)?;
                    if canonical.region.is_empty()!=parts.region.is_empty()
                        ||canonical.script.is_empty()!=parts.script.is_empty()
                        ||canonical.variant.is_empty()!=parts.variant.is_empty(){return Err(invalid(value));}
                    parts=canonical;
                }
                "build"=>return self.named(LOCALE,&parts.name()).map(Some),
                _=>return Ok(None),
            }
            self.object_mut(this)?.data=Data::Text(parts.name());
            return Ok(Some(if m.name=="<init>"{Value::Null}else{this}));
        }
        let value=match m.name{
            "getAvailableLocales" | "availableLocales" => {
                let mut values=Vec::new();
                for name in ["","en","en_US","en_GB","en_CA","fr","fr_FR","fr_CA","de","de_DE","it","it_IT","zh","zh_CN","zh_TW","ja","ja_JP","ko","ko_KR","es","es_ES","pt","pt_BR","ru","ru_RU","pl","pl_PL","tr","tr_TR","nl","nl_NL","de_CH","da","da_DK","id","id_ID","el","el_GR","ro","ro_RO","vi","vi_VN","cs","cs_CZ","uk","uk_UA","fi","fi_FI","sv","sv_SE","nb","nb_NO","hu","hu_HU"]{
                    values.push(self.named(LOCALE,name)?);
                }
                if m.name == "availableLocales" { self.value_stream(super::streams::STREAM, values)? }
                else { self.allocate(m.result(),Data::Values(values))? }
            }
            "getDefault"|"setDefault"=>{
                let defaults=self.vm.heap.class_object(0,LOCALE)?;
                let category=if m.descriptor.starts_with("(Ljava/util/Locale$Category;"){self.text(first()?)?.to_owned()}else{"default".into()};
                if m.name=="setDefault"{
                    let value=*args.last().ok_or_else(Fault::null)?;
                    if value==Value::Null{return Err(Fault::null());}
                    if category=="default"{for key in ["DISPLAY","FORMAT"]{self.put(defaults,key,value)?;}}
                    self.put(defaults,&category,value)?;
                    Value::Null
                }else{match self.field(defaults,&category){Value::Null=>self.named(LOCALE,"en_US")?,value=>value}}
            }
            "<init>"|"of"|"forLanguageTag"=>{
                let name=if m.name=="forLanguageTag"{
                    Parts::from_tag(self.text(first()?)?,false)?.name()
                }else{
                    let fields=args.iter().map(|&v|self.text(v)).collect::<Result<Vec<_>>>()?;
                    Parts::from_name(&fields.join("_").replace('-',"_")).name()
                };
                if this==Value::Null{self.named(LOCALE,&name)?}else{self.object_mut(this)?.data=Data::Text(name);Value::Null}
            }
            "getDisplayName"|"getDisplayCountry"|"getDisplayLanguage"=>{
                let parts=Parts::from_name(self.text(this)?);
                let display=if let Some(&v)=args.first(){Parts::from_name(self.text(v)?).language}else{"en".into()};
                let local=display==parts.language;
                let language=match (parts.language.as_str(),local){
                    ("de",true)=>"Deutsch",("fr",true)=>"français",("es",true)=>"español",("pt",true)=>"português",
                    ("it",true)=>"italiano",("ja",true)=>"日本語",("zh",true)=>"中文",("ru",true)=>"русский",("ko",true)=>"한국어",
                    ("en",_)=>"English",("de",_)=>"German",("fr",_)=>"French",("es",_)=>"Spanish",("pt",_)=>"Portuguese",
                    ("it",_)=>"Italian",("ja",_)=>"Japanese",("zh",_)=>"Chinese",("ru",_)=>"Russian",("ko",_)=>"Korean",
                    ("pl",_)=>"Polish",("tr",_)=>"Turkish",("nl",_)=>"Dutch",("da",_)=>"Danish",("id",_)=>"Indonesian",
                    ("el",_)=>"Greek",("ro",_)=>"Romanian",("vi",_)=>"Vietnamese",("cs",_)=>"Czech",("uk",_)=>"Ukrainian",
                    ("fi",_)=>"Finnish",("sv",_)=>"Swedish",("nb",_)=>"Norwegian Bokmål",("hu",_)=>"Hungarian",
                    (other,_)=>other
                };
                let country=match (parts.region.as_str(),local){
                    ("DE",true)=>"Deutschland",("IT",true)=>"Italia",("ES",true)=>"España",("BR",true)=>"Brasil",("JP",true)=>"日本",
                    ("US",_)=>"United States",("GB",_)=>"United Kingdom",("CA",_)=>"Canada",("FR",_)=>"France",("DE",_)=>"Germany",
                    ("ES",_)=>"Spain",("BR",_)=>"Brazil",("JP",_)=>"Japan",("IT",_)=>"Italy",("CN",_)=>"China",("TW",_)=>"Taiwan",
                    ("KR",_)=>"South Korea",("RU",_)=>"Russia",("PL",_)=>"Poland",("TR",_)=>"Türkiye",("NL",_)=>"Netherlands",
                    ("CH",_)=>"Switzerland",("DK",_)=>"Denmark",("ID",_)=>"Indonesia",("GR",_)=>"Greece",("RO",_)=>"Romania",
                    ("VN",_)=>"Vietnam",("CZ",_)=>"Czechia",("UA",_)=>"Ukraine",("FI",_)=>"Finland",("SE",_)=>"Sweden",
                    ("NO",_)=>"Norway",("HU",_)=>"Hungary",(other,_)=>other
                };
                if m.name=="getDisplayCountry"||language.is_empty(){self.string(country)?}
                else if m.name=="getDisplayLanguage"||country.is_empty(){self.string(language)?}
                else{self.string(format!("{language} ({country})"))?}
            }
            "getLanguage"|"getCountry"|"getScript"|"getVariant"|"toLanguageTag"|"hasExtensions"|"stripExtensions"=>{
                let mut parts=Parts::from_name(self.text(this)?);
                match m.name{
                    "hasExtensions"=>(!parts.extensions.is_empty()).into(),
                    "stripExtensions"=>{parts.extensions.clear();self.named(LOCALE,&parts.name())?}
                    "getLanguage"=>self.string(parts.language)?,
                    "getCountry"=>self.string(parts.region)?,
                    "getScript"=>self.string(parts.script)?,
                    "getVariant"=>self.string(parts.variant)?,
                    _=>self.string(parts.tag())?,
                }
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn region_script_and_extensions_round_trip(){
        let parts=Parts::from_tag("zh-hANT-tw-u-nu-hanidec",true).unwrap();
        assert_eq!(parts.name(),"zh_TW_#Hant_u-nu-hanidec");
        assert_eq!(Parts::from_name(&parts.name()).tag(),"zh-Hant-TW-u-nu-hanidec");
        assert_eq!(Parts::from_tag("en-US-?",false).unwrap().name(),"en_US");
        assert!(Parts::from_tag("en-US-?",true).is_err());
    }
}
