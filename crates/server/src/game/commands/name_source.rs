use super::super::Shared;
use super::execution::Callback;
use super::source::{Anchor, CommandSource, Names, Origin, SELECTOR_LEVEL, Validation};
use super::target::{Target, View};
use calcite_nbt::Tag;

const LECTERN_NAME: &str = "Lectern";

impl CommandSource {
    pub fn lectern(level: usize, position: [f64; 3]) -> CommandSource {
        CommandSource {
            origin: Origin::Null,
            entity: None,
            eye_height: 0.0,
            names: Names::fixed(LECTERN_NAME.to_owned(), Tag::String(LECTERN_NAME.to_owned())),
            permission: SELECTOR_LEVEL,
            command_access: None,
            silent: false,
            position,
            rotation: [0.0, 0.0],
            level,
            anchor: Anchor::Feet,
            callback: Callback::empty(),
            signed_arguments: Vec::new(),
            validation: Validation::Immediate,
        }
    }

    pub fn name_resolution(target: Target, view: View, shared: &Shared) -> CommandSource {
        CommandSource {
            origin: Origin::Null,
            entity: Some(target),
            eye_height: view.eye_height(shared),
            names: Names::Entity,
            permission: SELECTOR_LEVEL,
            command_access: None,
            silent: false,
            position: view.position(),
            rotation: view.rotation(),
            level: view.level(),
            anchor: Anchor::Feet,
            callback: Callback::empty(),
            signed_arguments: Vec::new(),
            validation: Validation::Immediate,
        }
    }
}
