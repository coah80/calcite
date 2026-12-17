use calcite_java_core::hash::{grown_capacity, hash_bucket, hash_map_order_in, string_hash};

const DEFAULT_CAPACITY: usize = 16;

#[derive(Clone, Debug)]
pub enum Tag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(String),
    List(Vec<Tag>),
    Compound(Compound),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl Tag {
    pub fn from_uuid(uuid: u128) -> Tag {
        Tag::IntArray([uuid >> 96, uuid >> 64, uuid >> 32, uuid].map(|part| part as u32 as i32).to_vec())
    }

    pub fn from_float(value: f32) -> Tag {
        Tag::Float(if value == 0.0 { 0.0 } else { value })
    }

    pub fn from_double(value: f64) -> Tag {
        Tag::Double(if value == 0.0 { 0.0 } else { value })
    }

    pub fn copy(&self) -> Tag {
        match self {
            Tag::Compound(compound) => Tag::Compound(compound.copy()),
            Tag::List(values) => Tag::List(values.iter().map(Tag::copy).collect()),
            other => other.clone(),
        }
    }

    pub fn into_java_order(self) -> Tag {
        match self {
            Tag::Compound(compound) => Tag::Compound(compound.into_java_order()),
            Tag::List(mut list) => {
                for tag in &mut list {
                    if matches!(tag, Tag::Compound(_) | Tag::List(_)) {
                        *tag = std::mem::replace(tag, Tag::Byte(0)).into_java_order();
                    }
                }
                Tag::List(list)
            }
            other => other,
        }
    }

    pub fn type_id(&self) -> u8 {
        match self {
            Tag::Byte(_) => 1,
            Tag::Short(_) => 2,
            Tag::Int(_) => 3,
            Tag::Long(_) => 4,
            Tag::Float(_) => 5,
            Tag::Double(_) => 6,
            Tag::ByteArray(_) => 7,
            Tag::String(_) => 8,
            Tag::List(_) => 9,
            Tag::Compound(_) => 10,
            Tag::IntArray(_) => 11,
            Tag::LongArray(_) => 12,
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Tag::Byte(_) => "BYTE",
            Tag::Short(_) => "SHORT",
            Tag::Int(_) => "INT",
            Tag::Long(_) => "LONG",
            Tag::Float(_) => "FLOAT",
            Tag::Double(_) => "DOUBLE",
            Tag::ByteArray(_) => "BYTE[]",
            Tag::String(_) => "STRING",
            Tag::List(_) => "LIST",
            Tag::Compound(_) => "COMPOUND",
            Tag::IntArray(_) => "INT[]",
            Tag::LongArray(_) => "LONG[]",
        }
    }
}

impl PartialEq for Tag {
    fn eq(&self, other: &Tag) -> bool {
        match (self, other) {
            (Tag::Byte(a), Tag::Byte(b)) => a == b,
            (Tag::Short(a), Tag::Short(b)) => a == b,
            (Tag::Int(a), Tag::Int(b)) => a == b,
            (Tag::Long(a), Tag::Long(b)) => a == b,
            (Tag::Float(a), Tag::Float(b)) => java_float_bits(*a) == java_float_bits(*b),
            (Tag::Double(a), Tag::Double(b)) => java_double_bits(*a) == java_double_bits(*b),
            (Tag::ByteArray(a), Tag::ByteArray(b)) => a == b,
            (Tag::String(a), Tag::String(b)) => a == b,
            (Tag::List(a), Tag::List(b)) => a == b,
            (Tag::Compound(a), Tag::Compound(b)) => a == b,
            (Tag::IntArray(a), Tag::IntArray(b)) => a == b,
            (Tag::LongArray(a), Tag::LongArray(b)) => a == b,
            _ => false,
        }
    }
}

pub(crate) fn java_float_bits(value: f32) -> u32 {
    if value.is_nan() {
        0x7FC0_0000
    } else {
        unsigned_zero_f32(value).to_bits()
    }
}

pub(crate) fn java_double_bits(value: f64) -> u64 {
    if value.is_nan() {
        0x7FF8_0000_0000_0000
    } else {
        unsigned_zero(value).to_bits()
    }
}

pub fn unsigned_zero(value: f64) -> f64 {
    if value == 0.0 { 0.0 } else { value }
}

pub fn unsigned_zero_f32(value: f32) -> f32 {
    if value == 0.0 { 0.0 } else { value }
}

#[derive(Clone, Debug, Default)]
pub struct Compound {
    entries: Vec<(String, Tag)>,
    peak: usize,
}

impl Compound {
    pub fn new() -> Compound {
        Compound::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, key: &str) -> Option<&Tag> {
        self.entries
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, tag)| tag)
    }

    pub fn insert(&mut self, key: String, tag: Tag) -> Option<Tag> {
        match self.entries.iter_mut().find(|(name, _)| *name == key) {
            Some((_, existing)) => Some(std::mem::replace(existing, tag)),
            None => {
                self.entries.push((key, tag));
                self.peak = self.peak.max(self.entries.len());
                None
            }
        }
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Tag> {
        self.entries
            .iter_mut()
            .find(|(name, _)| name == key)
            .map(|(_, tag)| tag)
    }

    pub fn merge(&mut self, other: &Compound) {
        for (key, tag) in other.iter_java_order() {
            if let Tag::Compound(theirs) = tag
                && let Some(Tag::Compound(ours)) = self.get_mut(key)
            {
                ours.merge(theirs);
                continue;
            }
            self.insert(key.to_owned(), tag.copy());
        }
    }

    pub fn copy(&self) -> Compound {
        let mut copy = Compound::new();
        for (key, tag) in self.iter_java_order() {
            copy.insert(key.to_owned(), tag.copy());
        }
        copy
    }

    pub fn remove(&mut self, key: &str) -> Option<Tag> {
        let index = self.entries.iter().position(|(name, _)| name == key)?;
        Some(self.entries.remove(index).1)
    }

    pub fn into_java_order(self) -> Compound {
        let capacity = grown_capacity(DEFAULT_CAPACITY, self.peak);
        let mut entries = self.entries;
        let mut last = 0;
        let ordered = entries.iter().all(|(key, _)| {
            let bucket = hash_bucket(string_hash(key), capacity);
            let follows = bucket >= last;
            last = bucket;
            follows
        });
        if !ordered {
            entries.sort_by_cached_key(|(key, _)| hash_bucket(string_hash(key), capacity));
        }
        for (_, tag) in &mut entries {
            if matches!(tag, Tag::Compound(_) | Tag::List(_)) {
                *tag = std::mem::replace(tag, Tag::Byte(0)).into_java_order();
            }
        }
        Compound {
            entries,
            peak: self.peak,
        }
    }

    pub fn iter_java_order(&self) -> impl Iterator<Item = (&str, &Tag)> {
        self.java_order().into_iter().map(|index| {
            let (key, tag) = &self.entries[index];
            (key.as_str(), tag)
        })
    }

    fn java_order(&self) -> Vec<usize> {
        let hashes: Vec<i32> = self.entries.iter().map(|(key, _)| string_hash(key)).collect();
        hash_map_order_in(&hashes, grown_capacity(DEFAULT_CAPACITY, self.peak))
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Tag)> {
        self.entries.iter().map(|(name, tag)| (name.as_str(), tag))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&str, &mut Tag)> {
        self.entries.iter_mut().map(|(name, tag)| (name.as_str(), tag))
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(name, _)| name.as_str())
    }

    pub fn values(&self) -> impl Iterator<Item = &Tag> {
        self.entries.iter().map(|(_, tag)| tag)
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut Tag> {
        self.entries.iter_mut().map(|(_, tag)| tag)
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.entries.iter().any(|(name, _)| name == key)
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&str, &mut Tag) -> bool) {
        self.entries.retain_mut(|(name, tag)| keep(name, tag));
    }

    pub(crate) fn into_wrapped_value(self) -> Result<Tag, Compound> {
        if self.entries.len() == 1 && self.entries[0].0.is_empty() {
            let (_, value) = self.entries.into_iter().next().expect("one entry");
            Ok(value)
        } else {
            Err(self)
        }
    }

    pub(crate) fn is_wrapper(&self) -> bool {
        self.entries.len() == 1 && self.entries[0].0.is_empty()
    }
}

impl PartialEq for Compound {
    fn eq(&self, other: &Compound) -> bool {
        self.len() == other.len() && self.iter().all(|(key, tag)| other.get(key) == Some(tag))
    }
}

impl IntoIterator for Compound {
    type Item = (String, Tag);
    type IntoIter = std::vec::IntoIter<(String, Tag)>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.into_iter()
    }
}

impl FromIterator<(String, Tag)> for Compound {
    fn from_iter<I: IntoIterator<Item = (String, Tag)>>(entries: I) -> Compound {
        let mut compound = Compound::new();
        compound.extend(entries);
        compound
    }
}

impl Extend<(String, Tag)> for Compound {
    fn extend<I: IntoIterator<Item = (String, Tag)>>(&mut self, entries: I) {
        for (key, tag) in entries {
            self.insert(key, tag);
        }
    }
}

impl<'a> IntoIterator for &'a Compound {
    type Item = (&'a String, &'a Tag);
    type IntoIter = std::iter::Map<std::slice::Iter<'a, (String, Tag)>, fn(&'a (String, Tag)) -> (&'a String, &'a Tag)>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.iter().map(|(key, tag)| (key, tag))
    }
}

impl<'a> IntoIterator for &'a mut Compound {
    type Item = (&'a String, &'a mut Tag);
    type IntoIter = std::iter::Map<std::slice::IterMut<'a, (String, Tag)>, fn(&'a mut (String, Tag)) -> (&'a String, &'a mut Tag)>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.iter_mut().map(|(key, tag)| (&*key, tag))
    }
}
