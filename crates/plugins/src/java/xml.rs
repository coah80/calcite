use quick_xml::{Reader, XmlVersion, events::Event};

use super::arg;
use crate::vm::{Data,Execution,Fault,Member,Result,Value};

const OUTPUT:&str="javax/xml/stream/XMLOutputFactory";
const STREAM_WRITER:&str="javax/xml/stream/XMLStreamWriter";
const INPUT:&str="javax/xml/stream/XMLInputFactory";
const STREAM:&str="javax/xml/stream/XMLStreamReader";
const DATATYPE:&str="javax/xml/datatype/DatatypeFactory";
pub(super) const CONSTANTS:&str="javax/xml/xpath/XPathConstants";
const QNAME:&str="javax/xml/namespace/QName";
const XPATH_NS:&str="http://www.w3.org/1999/XSL/Transform";
const XPATH_FACTORY:&str="javax/xml/xpath/XPathFactory";
const XPATH:&str="javax/xml/xpath/XPath";
const FACTORY:&str="javax/xml/parsers/DocumentBuilderFactory";
const BUILDER:&str="javax/xml/parsers/DocumentBuilder";
const DOCUMENT:&str="org/w3c/dom/Document";
const ELEMENT:&str="org/w3c/dom/Element";
pub(super) const METADATA_NODE:&str="javax/imageio/metadata/IIOMetadataNode";
const NAMED_NODES:&str="org/w3c/dom/NamedNodeMap";
const ATTRIBUTE:&str="org/w3c/dom/Attr";
const NODE:&str="org/w3c/dom/Node";
const LIST:&str="org/w3c/dom/NodeList";
const TEXT:&str="org/w3c/dom/Text";
const CDATA:&str="org/w3c/dom/CDATASection";
const COMMENT:&str="org/w3c/dom/Comment";
const SAX:&str="org/xml/sax/SAXException";
const PARSE:&str="org/xml/sax/SAXParseException";

pub(super) fn native(class:&str)->bool{
    matches!(class,OUTPUT|STREAM_WRITER|INPUT|STREAM|QNAME|CONSTANTS|DATATYPE|XPATH_FACTORY|XPATH|FACTORY|BUILDER|DOCUMENT|ELEMENT|METADATA_NODE|NAMED_NODES|ATTRIBUTE|NODE|LIST|TEXT|CDATA|COMMENT|SAX|PARSE|"javax/xml/parsers/ParserConfigurationException")
}

pub(super) fn assignable(class:&str,target:&str)->bool{
    match target{
        NODE=>matches!(class,DOCUMENT|ELEMENT|METADATA_NODE|ATTRIBUTE|TEXT|CDATA|COMMENT),
        ELEMENT=>class==METADATA_NODE,
        LIST => matches!(class,ELEMENT|METADATA_NODE),
        TEXT=>class==CDATA,
        SAX=>class==PARSE,
        _=>false
    }
}

fn malformed(reason:impl ToString)->Fault{Fault::new(PARSE,reason.to_string())}

pub(super) fn scan(bytes:&[u8],mut visit:impl FnMut(Event<'_>)->Result<()>)->Result<()>{
    if bytes.len()>2<<20{return Err(malformed("XML document exceeds 2 MiB"));}
    let mut reader=Reader::from_reader(bytes);
    let mut depth=0usize;
    let mut root=false;
    for _ in 0..100_000{
        let event=reader.read_event().map_err(malformed)?;
        match &event{
            Event::Start(_)|Event::Empty(_)=>{
                if depth==0&&std::mem::replace(&mut root,true){return Err(malformed("multiple root elements"));}
                if matches!(event,Event::Start(_)){depth+=1;}
                if depth>64{return Err(malformed("XML element nesting limit exceeded"));}
            }
            Event::End(_)=>depth=depth.checked_sub(1).ok_or_else(||malformed("unmatched closing element"))?,
            Event::Text(value) if depth==0&&!value.iter().all(u8::is_ascii_whitespace)=>return Err(malformed("text outside document element")),
            Event::CData(_)|Event::GeneralRef(_) if depth==0=>return Err(malformed("text outside document element")),
            Event::DocType(_)=>return Err(malformed("XML document type declarations are disabled")),
            Event::Eof if root&&depth==0=>return Ok(()),
            Event::Eof=>return Err(malformed("incomplete XML document")),
            _=>()
        }
        visit(event)?;
    }
    Err(malformed("XML document has too many nodes"))
}

fn reference(value:quick_xml::events::BytesRef<'_>)->Result<String>{
    if let Some(c)=value.resolve_char_ref().map_err(malformed)?{return Ok(c.to_string());}
    let name=value.decode().map_err(malformed)?;
    quick_xml::escape::resolve_predefined_entity(&name).map(str::to_owned).ok_or_else(||malformed("unknown XML entity"))
}

impl Execution<'_>{
    pub(super) fn xml_node(&mut self,parent:Value,class:&str,name:&str,content:Option<&str>)->Result<Value>{
        let node=self.allocate(class,Data::Text(name.to_owned()))?;
        let children=self.allocate(LIST,Data::Values(Vec::new()))?;
        self.put(node,"children",children)?;
        if let Some(text)=content{
            let value=self.string(text)?;
            self.put(node,"value",value)?;
        }
        if parent!=Value::Null{
            self.put(node,"parent",parent)?;
            let doc=if self.vm.heap.class(parent)?==DOCUMENT{parent}else{self.field(parent,"ownerDocument")};
            self.put(node,"ownerDocument",doc)?;
            let siblings=self.field(parent,"children");
            if let Some(&prev)=self.vm.heap.values(siblings)?.last(){
                self.put(prev,"next",node)?;
                self.put(node,"previous",prev)?;
            }
            self.vm.heap.append_element(siblings,node)?;
        }
        Ok(node)
    }

    fn xml_parse(&mut self,bytes:&[u8],aware:bool)->Result<Value>{
        let doc=self.xml_node(Value::Null,DOCUMENT,"#document",None)?;
        let mut current=doc;
        scan(bytes,|event|{
            self.charge(4)?;
            let open=matches!(event,Event::Start(_));
            match event{
                Event::Start(tag)|Event::Empty(tag)=>{
                    let name=tag.name();
                    let node=self.xml_node(current,ELEMENT,std::str::from_utf8(name.as_ref()).map_err(malformed)?,None)?;
                    if current==doc{self.put(doc,"root",node)?;}
                    let mut attributes=Vec::new();
                    for attribute in tag.attributes(){
                        let attribute=attribute.map_err(malformed)?;
                        let name=self.string(std::str::from_utf8(attribute.key.as_ref()).map_err(malformed)?)?;
                        let value=attribute.normalized_value(XmlVersion::Implicit1_0).map_err(malformed)?;
                        attributes.push((name,self.string(value.as_ref())?));
                    }
                    if !attributes.is_empty(){
                        let map=self.allocate("java/util/LinkedHashMap",Data::Map(attributes))?;
                        self.put(node,"attributes",map)?;
                    }
                    if aware{
                        let name=self.text(node)?.to_owned();
                        let (prefix,local)=name.split_once(':').unwrap_or(("",&name));
                        let key=if prefix.is_empty(){"xmlns".to_owned()}else{format!("xmlns:{prefix}")};
                        let local=self.string(local)?;
                        self.put(node,"localName",local)?;
                        if !prefix.is_empty(){
                            let value=self.string(prefix)?;
                            self.put(node,"prefix",value)?;
                        }
                        let mut parent=node;
                        while parent!=doc{
                            let attrs=self.field(parent,"attributes");
                            if attrs!=Value::Null&&let Some(&(_,uri))=self.pairs(attrs)?.iter().find(|&&(k,_)|self.text(k).ok()==Some(&key)){
                                if !self.text(uri)?.is_empty(){self.put(node,"namespace",uri)?;}
                                break;
                            }
                            parent=self.field(parent,"parent");
                        }
                        if prefix=="xml"{
                            let uri=self.string("http://www.w3.org/XML/1998/namespace")?;
                            self.put(node,"namespace",uri)?;
                        }else if !prefix.is_empty()&&self.field(node,"namespace")==Value::Null{return Err(malformed("unbound XML prefix"));}
                    }
                    if open{current=node;}
                }
                Event::End(_)=>current=self.field(current,"parent"),
                Event::Text(value) if current!=doc=>{self.xml_node(current,TEXT,"#text",Some(&value.xml_content(XmlVersion::Implicit1_0).map_err(malformed)?))?;}
                Event::CData(value)=>{self.xml_node(current,CDATA,"#cdata-section",Some(&value.decode().map_err(malformed)?))?;}
                Event::Comment(value)=>{self.xml_node(current,COMMENT,"#comment",Some(&value.decode().map_err(malformed)?))?;}
                Event::GeneralRef(value)=>{self.xml_node(current,TEXT,"#text",Some(&reference(value)?))?;}
                _=>()
            }
            Ok(())
        })?;
        Ok(doc)
    }

    fn xml_search(&mut self,root:Value,tag:Option<&str>)->Result<Value>{
        let mut output=String::new();
        let mut found=Vec::new();
        let mut stack=vec![root];
        while let Some(node)=stack.pop(){
            self.charge(1)?;
            match self.vm.heap.class(node)?{
                ELEMENT|METADATA_NODE|DOCUMENT=>{
                    if node!=root&&let Some(name)=tag&&(name=="*"||self.text(node)?==name){found.push(node);}
                    stack.extend(self.vm.heap.values(self.field(node,"children"))?.iter().rev().copied());
                }
                TEXT|CDATA if tag.is_none()=>{
                    output.push_str(self.text(self.field(node,"value"))?);
                    if output.len()>2<<20{return Err(malformed("XML text content exceeds 2 MiB"));}
                }
                _=>()
            }
        }
        if tag.is_some(){self.allocate(LIST,Data::Values(found))}else{self.string(output)}
    }

    pub(super) fn xpath_constant(&mut self,key:&str)->Result<Value>{
        let value=self.named(QNAME,&format!("{{{XPATH_NS}}}{key}"))?;
        let local=self.vm.heap.intern(key)?;
        let namespace=self.vm.heap.intern(XPATH_NS)?;
        self.put(value,"localName",local)?;
        self.put(value,"namespace",namespace)?;
        Ok(value)
    }

    fn xpath_evaluate(&mut self,path:&str,context:Value,kind:&str)->Result<Value>{
        let document=self.field(context,"ownerDocument");
        let root=if path.starts_with('/')&&document!=Value::Null{document}else{context};
        let mut nodes=vec![root];
        let mut steps=path.trim_start_matches('/').split('/');
        if path.starts_with("//")&&let Some(tag)=steps.next(){
            let found=self.xml_search(root,Some(tag))?;
            nodes=self.vm.heap.values(found)?.into_owned();
        }
        for step in steps{
            if step=="."{continue;}
            if step.is_empty()||step.contains(['[',']','(',')','@']){
                return Err(Fault::new("javax/xml/xpath/XPathExpressionException",path));
            }
            let mut next=Vec::new();
            for parent in nodes{
                let children=self.field(parent,"children");
                self.charge(1+self.vm.heap.values(children)?.len())?;
                for &child in self.vm.heap.values(children)?.iter(){
                    if self.vm.heap.class(child)?==ELEMENT&&(step=="*"||self.text(child)?==step){next.push(child);}
                }
            }
            nodes=next;
        }
        let first=nodes.first().copied().unwrap_or_default();
        match kind{
            "NODE"=>Ok(first),
            "NODESET"=>self.allocate(LIST,Data::Values(nodes)),
            "BOOLEAN"=>self.boxed("java/lang/Boolean",(!nodes.is_empty()).into()),
            "NUMBER"|"STRING"=>{
                let text=if first==Value::Null{self.string("")?}else{self.xml_search(first,None)?};
                if kind=="STRING"{Ok(text)}else{
                    let number=self.text(text)?.trim().parse().unwrap_or(f64::NAN);
                    self.boxed("java/lang/Double",Value::Double(number))
                }
            }
            _=>Err(Fault::new("java/lang/IllegalArgumentException","unsupported XPath return type")),
        }
    }

    fn xml_next(&mut self,reader:Value)->Result<Value>{
        let node=self.field(reader,"node");
        let event=self.field(reader,"event").int()?;
        if event==8{return Err(Fault::new("java/util/NoSuchElementException","end of XML stream"));}
        let child=if matches!(event,1|7){self.vm.heap.values(self.field(node,"children"))?.first().copied()}else{None};
        let next=self.field(node,"next");
        let (node,kind)=if child.is_none()&&event==1{(node,2)}
            else if child.is_none()&&next==Value::Null{
                let parent=self.field(node,"parent");
                (parent,if self.vm.heap.class(parent)?==DOCUMENT{8}else{2})
            }else{
                let value=child.unwrap_or(next);
                (value,match self.vm.heap.class(value)?{ELEMENT=>1,COMMENT=>5,CDATA=>12,_=>4})
            };
        self.put(reader,"node",node)?;
        self.put(reader,"event",Value::Int(kind))?;
        Ok(Value::Int(kind))
    }

    fn xml_write(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let out=self.field(this,"out");
        let stack=self.field(this,"elements");
        let mut text=String::new();
        let attribute=matches!(m.name,"writeAttribute"|"writeNamespace"|"writeDefaultNamespace");
        if self.field(this,"pending").truth()&&!attribute{
            text.push_str(if self.field(this,"empty").truth(){"/>"}else{">"});
            self.put(this,"pending",false.into())?;
        }
        let last=||args.last().copied().ok_or_else(Fault::null);
        match m.name{
            "writeStartDocument"=>{
                let version=if args.is_empty(){"1.0"}else{self.text(last()?)?};
                let encoding=if args.len()>1{self.text(args[0])?}else{"UTF-8"};
                text.push_str(&format!("<?xml version=\"{}\" encoding=\"{}\"?>",quick_xml::escape::escape(version),quick_xml::escape::escape(encoding)));
            }
            "writeStartElement"|"writeEmptyElement"=>{
                let mut name=self.text(arg(args,usize::from(args.len()>1))?)?.to_owned();
                if args.len()==3&&!self.text(args[0])?.is_empty(){name=format!("{}:{name}",self.text(args[0])?);}
                text.push('<');
                text.push_str(&name);
                let empty=m.name=="writeEmptyElement";
                if !empty{
                    let element=self.string(name)?;
                    self.add_element(stack,element,false)?;
                }
                self.put(this,"pending",true.into())?;
                self.put(this,"empty",empty.into())?;
            }
            "writeEndElement"|"writeEndDocument"=>{
                loop{
                    let Some(name)=self.vm.heap.values_mut(stack)?.pop() else{
                        if m.name=="writeEndElement"{return Err(malformed("no open element"));}
                        break;
                    };
                    text.push_str(&format!("</{}>",self.text(name)?));
                    if m.name=="writeEndElement"{break;}
                }
            }
            "writeCharacters"=>{
                let value=if args.len()==3{self.char_array_text(args)?}else{self.text(last()?)?.to_owned()};
                text.push_str(&quick_xml::escape::escape(value));
            }
            _ if attribute=>{
                if !self.field(this,"pending").truth(){return Err(malformed("no open start tag"));}
                let key=match m.name{
                    "writeDefaultNamespace"=>"xmlns".to_owned(),
                    "writeNamespace"=>format!("xmlns:{}",self.text(arg(args,0)?)?),
                    _ if args.len()==4=>format!("{}:{}",self.text(args[0])?,self.text(args[2])?),
                    _=>self.text(arg(args,args.len().saturating_sub(2))?)?.to_owned()
                };
                text.push_str(&format!(" {key}=\"{}\"",quick_xml::escape::escape(self.text(last()?)?)));
            }
            "flush"|"close"=>{},
            _=>return Ok(None)
        }
        let encoding=self.text(self.field(this,"encoding")).unwrap_or("UTF-8");
        self.stream_write(out,&super::charset::encode(&text,encoding)?)?;
        if matches!(m.name,"flush"|"close"){self.stream_flush(out)?;}
        Ok(Some(Value::Null))
    }

    pub(super) fn xml_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Null,Int};
        let first=||arg(args,0);
        let result=match (m.class,m.name){
            (INPUT|OUTPUT,"newInstance"|"newFactory"|"newDefaultFactory")=>self.new_object(m.class)?,
            (INPUT|OUTPUT,"setProperty"|"getProperty")=>{
                let property=self.text(first()?)?.to_owned();
                if m.name=="getProperty"{self.field(this,&property)}else{
                    let value=arg(args,1)?;
                    if matches!(property.as_str(),"javax.xml.stream.supportDTD"|"javax.xml.stream.isSupportingExternalEntities")&&self.field(value,"value").truth(){
                        return Err(Fault::new("java/lang/IllegalArgumentException","external entities and DTDs are disabled"));
                    }
                    self.put(this,&property,value)?;
                    Null
                }
            }
            (OUTPUT,"createXMLStreamWriter")=>{
                let writer=self.new_object(STREAM_WRITER)?;
                self.put(writer,"out",first()?)?;
                if let Some(&encoding)=args.get(1){self.put(writer,"encoding",encoding)?;}
                let stack=self.list(Vec::new())?;
                self.put(writer,"elements",stack)?;
                writer
            }
            (STREAM_WRITER,_)=>return self.xml_write(m,this,args),
            (INPUT,"createXMLStreamReader")=>{
                let source=if m.descriptor.starts_with("(Ljava/lang/String;"){arg(args,1)?}else{first()?};
                let bytes=self.remaining_bytes(source)?;
                let doc=self.xml_parse(&bytes,true)?;
                let stream=self.new_object(STREAM)?;
                self.put(stream,"node",doc)?;
                self.put(stream,"event",Int(7))?;
                stream
            }
            (STREAM,"next")=>self.xml_next(this)?,
            (STREAM,"hasNext")=>(self.field(this,"event")!=Int(8)).into(),
            (STREAM,"getEventType")=>self.field(this,"event"),
            (STREAM,"isStartElement")=>(self.field(this,"event")==Int(1)).into(),
            (STREAM,"isEndElement")=>(self.field(this,"event")==Int(2)).into(),
            (STREAM,"isCharacters")=>matches!(self.field(this,"event"),Int(4|12)).into(),
            (STREAM,"getLocalName"|"getText"|"getNamespaceURI"|"getPrefix")=>{
                let field=match m.name{"getText"=>"value","getLocalName"=>"localName","getPrefix"=>"prefix",_=>"namespace"};
                self.field(self.field(this,"node"),field)
            }
            (STREAM,"getAttributeCount"|"getAttributeLocalName"|"getAttributeValue")=>{
                let attrs=self.field(self.field(this,"node"),"attributes");
                let pairs=self.pairs(attrs).unwrap_or_default();
                if m.name=="getAttributeCount"{Int(pairs.len() as i32)}
                else if args.len()==2{pairs.iter().find(|(k,_)|self.equal(*k,args[1])).map_or(Null,|p|p.1)}
                else{
                    let pair=pairs.get(first()?.int()? as usize).ok_or_else(||malformed("invalid attribute index"))?;
                    if m.name=="getAttributeLocalName"{pair.0}else{pair.1}
                }
            }
            (STREAM,"close")=>{self.put(this,"node",Null)?;self.put(this,"event",Int(8))?;Null}
            (FACTORY|DATATYPE|XPATH_FACTORY,"newInstance"|"newDefaultInstance")=>self.new_object(m.class)?,
            (QNAME,"<init>")=>{
                let empty=self.vm.heap.intern("")?;
                let (namespace,local,prefix)=match args{
                    &[local]=>(empty,local,empty),
                    &[ns,local]=>(ns,local,empty),
                    &[ns,local,prefix]=>(ns,local,prefix),
                    _=>return Ok(None),
                };
                if local==Null||prefix==Null{return Err(Fault::new("java/lang/IllegalArgumentException","null local part or prefix"));}
                let namespace=if namespace==Null{empty}else{namespace};
                self.put(this,"namespace",namespace)?;
                self.put(this,"localName",local)?;
                self.put(this,"prefix",prefix)?;
                let ns=self.text(namespace)?;
                let local=self.text(local)?;
                let text=if ns.is_empty(){local.to_owned()}else{format!("{{{ns}}}{local}")};
                self.object_mut(this)?.data=Data::Text(text);
                Null
            }
            (QNAME,"getLocalPart")=>self.field(this,"localName"),
            (QNAME,"getNamespaceURI")=>self.field(this,"namespace"),
            (QNAME,"getPrefix")=>match self.field(this,"prefix"){Null=>self.vm.heap.intern("")?,v=>v},
            (XPATH,"evaluate")=>{
                let path=self.text(first()?)?.to_owned();
                let kind=if let Some(&value)=args.get(2){self.text(self.field(value,"localName"))?.to_owned()}else{"STRING".into()};
                self.xpath_evaluate(&path,arg(args,1)?,&kind)?
            }
            (XPATH_FACTORY,"newXPath")=>self.new_object(XPATH)?,
            (FACTORY,"setNamespaceAware")=>{self.put(this,"namespaceAware",first()?)?;Null}
            (FACTORY|BUILDER,"isNamespaceAware")=>self.field(this,"namespaceAware").truth().into(),
            (FACTORY,"newDocumentBuilder")=>{
                let builder=self.new_object(BUILDER)?;
                self.put(builder,"namespaceAware",self.field(this,"namespaceAware"))?;
                builder
            }
            (FACTORY,"setFeature"|"setValidating"|"setExpandEntityReferences"|"setXIncludeAware")=>{
                let safe=match m.name{
                    "setFeature"=>match self.text(first()?)?{
                        "http://apache.org/xml/features/disallow-doctype-decl"|"http://javax.xml.XMLConstants/feature/secure-processing"=>arg(args,1)?.truth(),
                        "http://xml.org/sax/features/external-general-entities"|"http://xml.org/sax/features/external-parameter-entities"|"http://apache.org/xml/features/nonvalidating/load-external-dtd"=>!arg(args,1)?.truth(),
                        _=>false,
                    }
                    _=>!first()?.truth(),
                };
                if !safe{return Err(Fault::new("javax/xml/parsers/ParserConfigurationException","unsupported XML parser setting"));}
                Null
            }
            (BUILDER,"parse")=>{
                let source=first()?;
                let bytes=if m.descriptor.starts_with("(Ljava/io/File;"){
                    let path=self.file_path(source)?;
                    self.read_file(&path)?
                }else if m.descriptor.starts_with("(Ljava/io/InputStream;"){
                    self.remaining_bytes(source)?
                }else{return Err(malformed("XML parser requires a file or input stream"));};
                self.xml_parse(&bytes,self.field(this,"namespaceAware").truth())?
            }
            (DOCUMENT,"getDocumentElement")=>self.field(this,"root"),
            (ELEMENT|DOCUMENT|NODE,"normalize")=>{
                let mut pending=vec![this];
                while let Some(parent)=pending.pop(){
                    let children=self.field(parent,"children");
                    let mut kept=Vec::new();
                    let mut previous=Null;
                    for child in self.vm.heap.values(children)?.into_owned(){
                        self.charge(1)?;
                        if self.vm.heap.class(child)?==TEXT{
                            let text=self.text(self.field(child,"value"))?;
                            let merge=self.vm.heap.class(previous).ok()==Some(TEXT);
                            if merge||text.is_empty(){
                                if merge{
                                    let joined=format!("{}{text}",self.text(self.field(previous,"value"))?);
                                    self.charge(joined.len())?;
                                    let value=self.string(joined)?;
                                    self.put(previous,"value",value)?;
                                }
                                for key in ["parent","next","previous"]{self.put(child,key,Null)?;}
                                continue;
                            }
                        }else if self.vm.heap.class(child)?==ELEMENT{pending.push(child);}
                        self.put(child,"previous",previous)?;
                        if previous!=Null{self.put(previous,"next",child)?;}
                        previous=child;
                        kept.push(child);
                    }
                    if previous!=Null{self.put(previous,"next",Null)?;}
                    *self.vm.heap.values_mut(children)?=kept;
                }
                Null
            }
            (ELEMENT|METADATA_NODE|DOCUMENT,"getElementsByTagName")=>{
                let name=self.text(first()?)?.to_owned();
                self.xml_search(this,Some(&name))?
            }
            (LIST | ELEMENT | METADATA_NODE, "getLength" | "item") => {
                let list = if matches!(self.vm.heap.class(this)?, ELEMENT | METADATA_NODE) { self.field(this, "children") } else { this };
                let nodes = self.vm.heap.values(list)?;
                if m.name == "getLength" { Int(nodes.len() as i32) }
                else { nodes.get(first()?.int()? as usize).copied().unwrap_or_default() }
            }
            (_,"getAttributes")=>{
                let map=self.field(this,"attributes");
                if !matches!(self.vm.heap.class(this)?,ELEMENT|METADATA_NODE){Null}
                else{self.boxed(NAMED_NODES,map)?}
            }
            (NAMED_NODES,"getNamedItem"|"item"|"getLength")=>{
                let map=self.field(this,"value");
                let pairs=if map==Null{&[][..]}else{self.pairs(map)?};
                if m.name=="getLength"{return Ok(Some(Int(pairs.len() as i32)));}
                let key=first()?;
                let found=if m.name=="item"{pairs.get(key.int()? as usize)}
                    else{pairs.iter().find(|(name,_)|self.equal(*name,key))};
                if let Some(&(name,value))=found{
                    let name=self.text(name)?.to_owned();
                    let node=self.xml_node(Null,ATTRIBUTE,&name,None)?;
                    self.put(node,"value",value)?;
                    node
                }else{Null}
            }
            (ATTRIBUTE,"getValue")=>self.field(this,"value"),
            (ELEMENT|METADATA_NODE,"getAttribute"|"hasAttribute")=>{
                let map=self.field(this,"attributes");
                let value=if map!=Null&&let Some(i)=self.collection_index(map,first()?)?{self.pairs(map)?[i].1}else{Null};
                if m.name=="hasAttribute"{(value!=Null).into()}else if value==Null{self.string("")?}else{value}
            }
            (_,"getChildNodes")=>self.field(this,"children"),
            (_,"getFirstChild"|"getLastChild"|"hasChildNodes")=>{
                let nodes=self.vm.heap.values(self.field(this,"children"))?;
                if m.name=="hasChildNodes"{(!nodes.is_empty()).into()}
                else{if m.name=="getFirstChild"{nodes.first()}else{nodes.last()}.copied().unwrap_or_default()}
            }
            (_,"getOwnerDocument")=>self.field(this,"ownerDocument"),
            (_,"getParentNode")=>self.field(this,"parent"),
            (_,"getNextSibling")=>self.field(this,"next"),
            (_,"getPreviousSibling")=>self.field(this,"previous"),
            (_,"getLocalName")=>self.field(this,"localName"),
            (_,"getPrefix")=>self.field(this,"prefix"),
            (_,"getNamespaceURI")=>self.field(this,"namespace"),
            (FACTORY|BUILDER,"isValidating")=>false.into(),
            (_,"getNodeName"|"getTagName")=>self.string(self.text(this)?.to_owned())?,
            (_,"getNodeType")=>Int(match self.vm.heap.class(this)?{ELEMENT|METADATA_NODE=>1,ATTRIBUTE=>2,TEXT=>3,CDATA=>4,COMMENT=>8,DOCUMENT=>9,_=>return Ok(None)}),
            (_,"getNodeValue"|"getData")=>self.field(this,"value"),
            (_,"getTextContent")=>match self.vm.heap.class(this)?{
                ELEMENT|METADATA_NODE=>self.xml_search(this,None)?,
                DOCUMENT=>Null,
                _=>self.field(this,"value"),
            },
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn accepts_one_bounded_element_tree(){
        assert!(scan(b"<?xml version='1.0'?><a>ok &amp; &#65;<b/></a>",|_|Ok(())).is_ok());
        for input in ["", "<a>", "<a/><b/>", "x<a/>", "<!DOCTYPE a><a/>", "<a><b></a>"]{
            assert!(scan(input.as_bytes(),|_|Ok(())).is_err());
        }
        let deep="<a>".repeat(65)+&"</a>".repeat(65);
        assert!(scan(deep.as_bytes(),|_|Ok(())).is_err());
    }
}
