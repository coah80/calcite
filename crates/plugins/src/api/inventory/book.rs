use calcite_nbt::{Compound,Tag};
use crate::{Item, Message, message_tag};
use crate::api::location::illegal;

pub(in crate::api) const BOOK: &str = "net/kyori/adventure/inventory/Book";
pub(in crate::api) const BOOK_BUILDER: &str = "net/kyori/adventure/inventory/Book$Builder";
use crate::java::arg;
use crate::vm::{Execution,Fault,Member,Result,Value};

const WRITTEN:&str="minecraft:written_book_content";
const WRITABLE:&str="minecraft:writable_book_content";
const MAX_TITLE:usize=32;
const MAX_PAGES:usize=100;
const GENERATIONS:[&str;4]=["ORIGINAL","COPY_OF_ORIGINAL","COPY_OF_COPY","TATTERED"];

fn filterable(text:Tag)->Tag{
    let mut entry=Compound::new();
    entry.insert("raw".into(),text);
    Tag::Compound(entry)
}

fn raw(entry:&Tag)->Option<&Tag>{
    match entry{
        Tag::Compound(fields)=>fields.get("raw"),
        other=>Some(other),
    }
}

impl Execution<'_>{
    pub(in crate::api) fn adventure_book(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        let value = match m.name {
            "book" | "builder" if this == Value::Null => {
                let book = self.new_object(if args.is_empty() { BOOK_BUILDER } else { BOOK })?;
                let (title, author) = if args.is_empty() {
                    let empty = self.component(Message::literal(""))?;
                    (empty, empty)
                } else { (first()?, arg(args, 1)?) };
                self.put(book, "title", title)?;
                self.put(book, "author", author)?;
                let pages = if let Some(&pages) = args.get(2) { self.iterable_items(pages)? } else { Vec::new() };
                let pages = self.list(pages)?;
                self.put(book, "pages", pages)?;
                book
            }
            "build" => self.copy_object(this, BOOK)?,
            "toBuilder" => self.copy_object(this, BOOK_BUILDER)?,
            "title" | "author" | "pages" if args.is_empty() => self.field(this, m.name),
            "title" | "author" | "pages" | "addPage" | "addPages" => {
                let target = if m.class == BOOK { self.copy_object(this, BOOK)? } else { this };
                if matches!(m.name, "title" | "author") {
                    self.put(target, m.name, first()?)?;
                } else {
                    let mut pages = if m.name == "pages" { Vec::new() } else {
                        self.iterable_items(self.field(this, "pages"))?
                    };
                    if m.name == "addPage" { pages.push(first()?); }
                    else { pages.extend(self.iterable_items(first()?)?); }
                    let pages = self.list(pages)?;
                    self.put(target, "pages", pages)?;
                }
                target
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }

    pub(in crate::api) fn book_to_open(&mut self, value: Value) -> Result<calcite_items::ItemStack> {
        let stack = if matches!(self.vm.heap.class(value), Ok(BOOK | BOOK_BUILDER)) {
            let mut book = Compound::new();
            book.insert("title".into(), filterable(Tag::String(String::new())));
            book.insert("author".into(), Tag::String(String::new()));
            let pages = self.iterable_items(self.field(value, "pages"))?;
            let pages = pages.into_iter().map(|v| Ok(filterable(message_tag(&self.message(v)?))))
                .collect::<Result<Vec<_>>>()?;
            book.insert("pages".into(), Tag::List(pages));
            let mut components = Compound::new();
            components.insert(WRITTEN.into(), Tag::Compound(book));
            let mut item = Item { kind: "minecraft:written_book".into(), amount: 1, encoded: Vec::new() };
            item.set_components(&components)?;
            item.stack()
        } else {
            self.item_data(value)?.stack()
        };
        stack.filter(|s| s.component(WRITTEN).is_some()).ok_or_else(|| illegal("missing written book content"))
    }

    fn page_text(&mut self,page:&Tag,written:bool)->Result<Value>{
        match raw(page){
            Some(Tag::String(text)) if !written=>self.string(text),
            Some(tag)=>{
                let message=Message::from_tag(tag);
                self.string(message.serialize_legacy('§',true,true))
            }
            None=>self.string(""),
        }
    }

    fn page_tag(&self,page:Value,written:bool)->Result<Tag>{
        let text=if page==Value::Null{""}else{self.text(page)?};
        Ok(filterable(if written{message_tag(&Message::legacy(text,'§'))}else{Tag::String(text.into())}))
    }

    pub(super) fn book_meta(&mut self,m:Member<'_>,args:&[Value],data:&mut Compound,written:bool)->Result<Option<(Value,bool)>>{
        use Value::{Int,Null};
        let key=if written{WRITTEN}else{WRITABLE};
        let mut book=data.compound(key).cloned().unwrap_or_default();
        let mut pages=book.list("pages").unwrap_or_default().to_vec();
        let first=||arg(args,0);
        let value=match m.name{
            "hasTitle"=>book.contains_key("title").into(),
            "getTitle"=>match book.get("title").and_then(raw){Some(Tag::String(title))=>self.string(title)?,_=>Null},
            "setTitle"=>{
                let title=first()?;
                if title==Null{book.remove("title");}
                else{
                    let title=self.text(title)?.to_owned();
                    if title.chars().count()>MAX_TITLE{return Ok(Some((false.into(),false)));}
                    book.insert("title".into(),filterable(Tag::String(title)));
                }
                true.into()
            }
            "hasAuthor"=>book.contains_key("author").into(),
            "getAuthor"=>match book.string("author"){Some(author)=>self.string(author)?,None=>Null},
            "setAuthor"=>{
                let author=first()?;
                if author==Null{book.remove("author");}
                else{book.insert("author".into(),Tag::String(self.text(author)?.to_owned()));}
                Null
            }
            "hasGeneration"=>book.contains_key("generation").into(),
            "getGeneration"=>{
                let generation=book.int("generation").unwrap_or_default().clamp(0,3) as usize;
                self.enum_value("org/bukkit/inventory/meta/BookMeta$Generation",GENERATIONS[generation])?
            }
            "setGeneration"=>{
                let generation=first()?;
                if generation==Null{book.remove("generation");}
                else{
                    let name=self.text(generation)?;
                    let index=GENERATIONS.iter().position(|known|*known==name).ok_or_else(||Fault::new("java/lang/IllegalArgumentException","invalid book generation"))?;
                    book.insert("generation".into(),Tag::Int(index as i32));
                }
                Null
            }
            "hasPages"=>(!pages.is_empty()).into(),
            "getPageCount"=>Int(pages.len() as i32),
            "getPage"=>{
                let index=first()?.int()?;
                let page=usize::try_from(index-1).ok().and_then(|i|pages.get(i))
                    .ok_or_else(||Fault::new("java/lang/IllegalArgumentException",format!("Invalid page number ({index}/{})",pages.len())))?.clone();
                self.page_text(&page,written)?
            }
            "getPages"=>{
                let values=pages.iter().map(|page|self.page_text(page,written)).collect::<Result<Vec<_>>>()?;
                self.list(values)?
            }
            "setPage"=>{
                let index=first()?.int()?;
                let slot=usize::try_from(index-1).ok().filter(|&i|i<pages.len())
                    .ok_or_else(||Fault::new("java/lang/IllegalArgumentException",format!("Invalid page number ({index}/{})",pages.len())))?;
                pages[slot]=self.page_tag(arg(args,1)?,written)?;
                Null
            }
            "setPages"|"addPage"=>{
                if m.name=="setPages"{pages.clear();}
                let input=first()?;
                let items=if self.vm.heap.class(input).is_ok_and(|class|class.starts_with('[')){self.vm.heap.values(input)?.into_owned()}else{self.iterable_items(input)?};
                for page in items{
                    if pages.len()>=MAX_PAGES{break;}
                    pages.push(self.page_tag(page,written)?);
                }
                Null
            }
            _=>return Ok(None),
        };
        if m.name.starts_with("get")||m.name.starts_with("has"){return Ok(Some((value,false)));}
        if pages.is_empty(){book.remove("pages");}else{book.insert("pages".into(),Tag::List(pages));}
        if written&&!book.contains_key("title"){book.insert("title".into(),filterable(Tag::String(String::new())));}
        if written&&!book.contains_key("author"){book.insert("author".into(),Tag::String(String::new()));}
        data.insert(key.into(),Tag::Compound(book));
        Ok(Some((value,true)))
    }
}
