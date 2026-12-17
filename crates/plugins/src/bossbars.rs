use crate::Message;

#[derive(Clone, Copy)]
pub enum Handle<'a> {
    Keyed(&'a str),
    Transient(usize),
}

pub struct Bar {
    pub uuid: u128,
    pub name: Message,
    pub progress: f32,
    pub color: usize,
    pub overlay: usize,
    pub flags: u8,
    pub visible: bool,
    pub viewers: Vec<u128>,
}

#[derive(Clone)]
pub enum Update {
    Name(Message),
    Progress(f32),
    Color(usize),
    Overlay(usize),
    Flags(u8),
    Visible(bool),
    Add(u128),
    Remove(u128),
    Clear,
}

pub trait BossBars {
    fn bar_ids(&self) -> Vec<String>;
    fn read_bar(&self, handle: Handle<'_>) -> Option<Bar>;
    fn create_bar(&mut self, handle: Handle<'_>, owner: usize, bar: Bar) -> bool;
    fn update_bar(&mut self, handle: Handle<'_>, update: Update) -> bool;
    fn remove_bar(&mut self, key: &str) -> bool;
}
