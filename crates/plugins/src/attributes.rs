pub use calcite_data::AttributeModifier;

#[derive(Clone, Debug)]
pub struct Attribute {
    pub id: usize,
    pub base: f64,
    pub default: f64,
    pub value: f64,
    pub modifiers: Vec<AttributeModifier>,
}

pub enum AttributeUpdate {
    Base(f64),
    Add(AttributeModifier),
    Remove(String),
}

pub trait Attributes {
    fn attribute(&self, uuid: u128, id: usize) -> Option<Attribute>;
    fn change_attribute(&mut self, uuid: u128, id: usize, update: AttributeUpdate) -> bool;
}
