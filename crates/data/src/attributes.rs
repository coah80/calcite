use calcite_math::JavaFloat;
use crate::generated::{ATTRIBUTE_SUPPLIERS, ATTRIBUTES};

pub struct AttributeDefinition {
    pub name: &'static str,
    pub default: f64,
    pub min: f64,
    pub max: f64,
    pub syncable: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AttributeModifier {
    pub id: String,
    pub amount: f64,
    pub operation: u8,
    pub permanent: bool,
}

impl AttributeDefinition {
    pub fn apply<I: Iterator<Item = f64>>(&self, mut base: f64, amounts: impl Fn(u8) -> I) -> f64 {
        for amount in amounts(0) {
            base += amount;
        }
        let mut result = base;
        for amount in amounts(1) {
            result += base * amount;
        }
        for amount in amounts(2) {
            result *= 1.0 + amount;
        }
        self.sanitize(result)
    }

    pub fn sanitize(&self, value: f64) -> f64 {
        if value.is_nan() {
            self.min
        } else {
            value.java_clamp(self.min, self.max)
        }
    }
}

pub fn attributes() -> &'static [AttributeDefinition] {
    &ATTRIBUTES
}

pub fn attribute_id(name: &str) -> Option<usize> {
    crate::memo::remembered(
        crate::memo::ATTRIBUTE_NAMES,
        name,
        |guess| ATTRIBUTES.get(guess).is_some_and(|attribute| attribute.name == name),
        || ATTRIBUTES.iter().position(|attribute| attribute.name == name),
    )
}

pub fn attribute_supplier(entity_type: usize) -> &'static [Option<f64>] {
    ATTRIBUTE_SUPPLIERS[entity_type]
}
