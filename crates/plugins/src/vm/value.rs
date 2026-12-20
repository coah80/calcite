use std::fmt;
use std::sync::Arc;

use ristretto_classfile::ReferenceKind;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) enum Value {
    #[default]
    Null,
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Ref(usize),
}

impl Value {
    pub fn zero(descriptor: &str) -> Self {
        match descriptor.as_bytes().first() {
            Some(b'I' | b'Z' | b'B' | b'S' | b'C') => Self::Int(0),
            Some(b'J') => Self::Long(0),
            Some(b'F') => Self::Float(0.0),
            Some(b'D') => Self::Double(0.0),
            _ => Self::Null,
        }
    }

    pub fn slots(self) -> usize {
        if matches!(self, Self::Long(_) | Self::Double(_)) { 2 } else { 1 }
    }

    pub fn sum(self,other:Self)->Result<Self>{
        Ok(match self{
            Self::Int(a)=>Self::Int(a.wrapping_add(other.int()?)),
            Self::Long(a)=>Self::Long(a.wrapping_add(other.long()?)),
            Self::Float(a)=>Self::Float(a+other.float()?),
            Self::Double(a)=>Self::Double(a+other.double()?),
            _=>return Err(Fault::invalid("expected a numeric operand")),
        })
    }

    pub fn int(self) -> Result<i32> {
        match self {
            Self::Int(v) => Ok(v),
            _ => Err(Fault::invalid("expected int")),
        }
    }

    pub fn long(self) -> Result<i64> {
        match self {
            Self::Long(v) => Ok(v),
            _ => Err(Fault::invalid("expected long")),
        }
    }

    pub fn float(self) -> Result<f32> {
        match self {
            Self::Float(v) => Ok(v),
            _ => Err(Fault::invalid("expected float")),
        }
    }

    pub fn double(self) -> Result<f64> {
        match self {
            Self::Double(v) => Ok(v),
            _ => Err(Fault::invalid("expected double")),
        }
    }

    pub fn number(self) -> Result<f64> {
        match self {
            Self::Int(n) => Ok(f64::from(n)),
            Self::Float(n) => Ok(f64::from(n)),
            Self::Long(n) => Ok(n as f64),
            Self::Double(n) => Ok(n),
            _ => Err(Fault::invalid("expected number")),
        }
    }

    pub fn truth(self) -> bool {
        !matches!(self, Self::Int(0) | Self::Null)
    }

    pub fn index(self) -> Result<usize> {
        match self {
            Self::Ref(id) => Ok(id),
            Self::Null => Err(Fault::null()),
            _ => Err(Fault::invalid("expected reference")),
        }
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Int(i32::from(value))
    }
}

pub(crate) type Result<T> = std::result::Result<T, Fault>;

#[derive(Debug)]
pub(crate) struct Fault {
    pub class: String,
    pub message: String,
    pub object: Value,
    pub trace: Vec<String>,
    pub instruction: Option<usize>,
}

impl Fault {
    pub fn new(class: &str, message: impl Into<String>) -> Self {
        Self {
            class: class.into(),
            message: message.into(),
            object: Value::Null,
            trace: Vec::new(),
            instruction: None,
        }
    }

    pub fn at(mut self, pc: usize) -> Self {
        self.instruction = Some(pc);
        self
    }

    pub fn null() -> Self {
        Self::new("java/lang/NullPointerException", "null reference")
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("", message)
    }

    pub fn missing(member: &Member<'_>) -> Self {
        Self::new("java/lang/NoSuchMethodError", member.to_string())
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.class.is_empty() {
            write!(f, "{}: ", self.class.replace('/', "."))?;
        }
        f.write_str(&self.message)?;
        for frame in &self.trace {
            write!(f, "\n    at {frame}")?;
        }
        Ok(())
    }
}

impl From<calcite_nbt::NbtError> for Fault {
    fn from(error: calcite_nbt::NbtError) -> Self {
        Self::new("java/lang/IllegalArgumentException",error.to_string())
    }
}

impl From<ristretto_classfile::Error> for Fault {
    fn from(error: ristretto_classfile::Error) -> Self {
        Self::invalid(format!("invalid class file: {error}"))
    }
}

impl From<std::io::Error> for Fault {
    fn from(error: std::io::Error) -> Self {
        use std::io::ErrorKind;
        let class=match error.kind(){
            ErrorKind::NotFound=>"java/nio/file/NoSuchFileException",
            ErrorKind::AlreadyExists=>"java/nio/file/FileAlreadyExistsException",
            ErrorKind::PermissionDenied=>"java/nio/file/AccessDeniedException",
            ErrorKind::DirectoryNotEmpty=>"java/nio/file/DirectoryNotEmptyException",
            ErrorKind::NotADirectory=>"java/nio/file/NotDirectoryException",
            ErrorKind::UnexpectedEof=>"java/io/EOFException",
            _=>"java/io/IOException"
        };
        Self::new(class, error.to_string())
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Member<'a> {
    pub class: &'a str,
    pub name: &'a str,
    pub descriptor: &'a str,
}

impl fmt::Display for Member<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}{}", self.class, self.name, self.descriptor)
    }
}

impl<'a> Member<'a> {
    pub fn new(class: &'a str, name: &'a str, descriptor: &'a str) -> Self {
        Self { class, name, descriptor }
    }

    pub fn result(self) -> &'a str {
        self.descriptor.split_once(')').map_or(self.descriptor, |(_, ty)| ty)
    }

    pub fn arguments(self) -> impl Iterator<Item = &'a str> {
        type_sequence(self.descriptor.strip_prefix('(').unwrap_or_default())
    }
}

pub(crate) fn type_sequence(mut remaining: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        let element = remaining.trim_start_matches(['[', '+', '-']);
        let size = match element.as_bytes().first()? {
            b')' | b'>' => return None,
            b'L' | b'T' => {
                let mut depth = 0usize;
                element.bytes().position(|b| match b {
                    b'<' => { depth += 1; false }
                    b'>' => { depth = depth.saturating_sub(1); false }
                    b';' => depth == 0,
                    _ => false,
                })? + 1
            }
            _ => 1,
        };
        let (item, rest) = remaining.split_at_checked(remaining.len() - element.len() + size)?;
        remaining = rest;
        Some(item)
    })
}

#[derive(Clone, Debug)]
pub(crate) struct Handle {
    pub method: Option<(Box<str>,Box<str>)>,
    pub class: String,
    pub name: String,
    pub descriptor: String,
    pub kind: ReferenceKind,
}

impl Handle {
    pub fn handles(&self,name:&str,descriptor:&str)->bool{
        match &self.method{
            Some((method,signature))=>name==method.as_ref()&&descriptor==signature.as_ref(),
            None=>matches!(name,"invoke"|"invokeExact")
        }
    }

    pub fn member(&self) -> Member<'_> {
        Member::new(&self.class, &self.name, &self.descriptor)
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) enum Data {
    #[default]
    Empty,
    Text(String),
    Rich(Box<crate::Message>),
    Hit(Box<crate::combat::Hit>),
    Item(Box<crate::Item>),
    Bytes(Vec<u8>),
    PackedArray(super::arrays::PackedArray),
    Random(Box<crate::java::random::Sha1Prng>),
    Chunk(Arc<dyn crate::ChunkSnapshot>),
    Container(Box<crate::BlockInventory>),
    Buffer(Box<crate::java::netty::Buffer>),
    ObjectStream(Box<crate::java::object_stream::State>),
    Zlib(Arc<std::sync::Mutex<crate::java::io::zlib::Codec>>),
    Compressor(Arc<crate::java::io::compression::Compressor>),
    Paths(Vec<Vec<[f64;2]>>),
    Archive(Arc<calcite_archive::zip::ZipArchive>),
    File(Arc<std::fs::File>),
    Database(Arc<calcite_database::Connection>),
    TlsVerifier(Arc<rustls_platform_verifier::Verifier>),
    Rows(Arc<calcite_database::ResultSet>),
    Values(Vec<Value>),
    Map(Vec<(Value, Value)>),
    Lambda(Arc<Handle>, Vec<Value>),
    Id(u128),
}

#[derive(Clone, Debug)]
pub(crate) struct Object {
    pub owner: usize,
    pub class: Arc<str>,
    pub fields: smallvec::SmallVec<[(Arc<String>, Value);1]>,
    pub data: Data,
    pub(super) units: u32,
}

pub(super) const UNMEASURED: u32 = u32::MAX;

impl Object {
    pub fn field_bytes(&self)->usize{
        if self.fields.spilled(){self.fields.capacity()*size_of::<(Arc<String>,Value)>()}else{0}
    }

    pub fn get(&self, key: &str) -> Option<Value> {
        self.fields.iter().find(|(k, _)| &**k == key).map(|(_, v)| *v)
    }

    pub fn string(&self) -> Option<&str> {
        match &self.data {
            Data::Text(text) => Some(text),
            Data::Rich(message) => Some(message.text()),
            _ => None,
        }
    }

    pub fn weak_keys(&self) -> bool {
        self.class.as_ref()=="java/util/WeakHashMap" || self.get("weakKeys").is_some_and(Value::truth)
    }

    pub fn weak_values(&self,pressure:bool)->bool{
        self.get("weakValues").is_some_and(Value::truth)||(pressure&&self.get("softValues").is_some_and(Value::truth))
    }

    pub fn references(&self, target: &mut Vec<Value>,pressure:bool) {
        let weak=self.weak_values(pressure);
        target.extend(self.fields.iter().filter(|(key,_)|&**key!="weakReferent" || !weak).map(|(_, value)| *value));
        match &self.data {
            Data::Buffer(buffer)=>target.push(buffer.storage),
            Data::ObjectStream(stream)=>stream.references(target),
            Data::PackedArray(array)=>array.references(target),
            Data::Values(list) | Data::Lambda(_, list) => target.extend(list.iter().copied()),
            Data::Map(pairs) => {
                let weak_keys=self.weak_keys();
                for &(key, value) in pairs {
                    if !weak_keys { target.push(key); }
                    if !weak {target.push(value);}
                }
            }
            _ => {}
        }
    }
}
