use calcite_java_core::number::floor;

use crate::tag::{Compound, Tag};

impl Tag {
    pub fn int_value(&self) -> Option<i32> {
        Some(match *self {
            Tag::Byte(value) => i32::from(value),
            Tag::Short(value) => i32::from(value),
            Tag::Int(value) => value,
            Tag::Long(value) => value as i32,
            Tag::Float(value) => floor(f64::from(value)),
            Tag::Double(value) => floor(value),
            _ => return None,
        })
    }

    pub fn long_value(&self) -> Option<i64> {
        Some(match *self {
            Tag::Byte(value) => i64::from(value),
            Tag::Short(value) => i64::from(value),
            Tag::Int(value) => i64::from(value),
            Tag::Long(value) => value,
            Tag::Float(value) => value as i64,
            Tag::Double(value) => value.floor() as i64,
            _ => return None,
        })
    }

    pub fn byte_value(&self) -> Option<i8> {
        match *self {
            Tag::Byte(value) => Some(value),
            Tag::Long(value) => Some(value as i8),
            _ => self.int_value().map(|value| value as i8),
        }
    }

    pub fn float_value(&self) -> Option<f32> {
        Some(match *self {
            Tag::Byte(value) => f32::from(value),
            Tag::Short(value) => f32::from(value),
            Tag::Int(value) => value as f32,
            Tag::Long(value) => value as f32,
            Tag::Float(value) => value,
            Tag::Double(value) => value as f32,
            _ => return None,
        })
    }

    pub fn double_value(&self) -> Option<f64> {
        Some(match *self {
            Tag::Byte(value) => f64::from(value),
            Tag::Short(value) => f64::from(value),
            Tag::Int(value) => f64::from(value),
            Tag::Long(value) => value as f64,
            Tag::Float(value) => f64::from(value),
            Tag::Double(value) => value,
            _ => return None,
        })
    }
}

impl Compound {
    pub fn int(&self, key: &str) -> Option<i32> {
        self.get(key).and_then(Tag::int_value)
    }

    pub fn long(&self, key: &str) -> Option<i64> {
        self.get(key).and_then(Tag::long_value)
    }

    pub fn byte(&self, key: &str) -> Option<i8> {
        self.get(key).and_then(Tag::byte_value)
    }

    pub fn float(&self, key: &str) -> Option<f32> {
        self.get(key).and_then(Tag::float_value)
    }

    pub fn double(&self, key: &str) -> Option<f64> {
        self.get(key).and_then(Tag::double_value)
    }

    pub fn boolean(&self, key: &str) -> Option<bool> {
        self.byte(key).map(|value| value != 0)
    }

    pub fn string(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Tag::String(value)) => Some(value),
            _ => None,
        }
    }

    pub fn compound(&self, key: &str) -> Option<&Compound> {
        match self.get(key) {
            Some(Tag::Compound(value)) => Some(value),
            _ => None,
        }
    }

    pub fn list(&self, key: &str) -> Option<&[Tag]> {
        match self.get(key) {
            Some(Tag::List(value)) => Some(value),
            _ => None,
        }
    }

    pub fn byte_array(&self, key: &str) -> Option<&[i8]> {
        match self.get(key) {
            Some(Tag::ByteArray(value)) => Some(value),
            _ => None,
        }
    }

    pub fn int_array(&self, key: &str) -> Option<&[i32]> {
        match self.get(key) {
            Some(Tag::IntArray(value)) => Some(value),
            _ => None,
        }
    }

    pub fn long_array(&self, key: &str) -> Option<&[i64]> {
        match self.get(key) {
            Some(Tag::LongArray(value)) => Some(value),
            _ => None,
        }
    }
}
