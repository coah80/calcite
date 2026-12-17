use calcite_plugins::{Attribute, AttributeUpdate, Attributes};

use super::Game;
use crate::game::commands::{attributes_mut, attributes_of};

impl Attributes for Game {
    fn attribute(&self, uuid: u128, id: usize) -> Option<Attribute> {
        attributes_of(self, self.target_by_uuid(uuid)?)?.plugin_attribute(id)
    }

    fn change_attribute(&mut self, uuid: u128, id: usize, update: AttributeUpdate) -> bool {
        let Some(target) = self.target_by_uuid(uuid) else { return false };
        let Some(values) = attributes_mut(self, target) else { return false };
        if id >= calcite_data::attributes().len() || !values.has_attribute(id) || !values.ensure(id) {
            return false;
        }
        match update {
            AttributeUpdate::Base(value) if value.is_finite() => values.set_base(id, value),
            AttributeUpdate::Add(modifier) if modifier.operation < 3 && modifier.amount.is_finite() => {
                if values.modifier(id, &modifier.id).is_some() {
                    return false;
                }
                if modifier.permanent {
                    values.add_permanent_modifier(id, &modifier.id, modifier.amount, modifier.operation);
                } else {
                    values.add_or_update_transient_modifier(id, &modifier.id, modifier.amount, modifier.operation);
                }
            }
            AttributeUpdate::Remove(key) => return values.remove_modifier(id, &key),
            _ => return false,
        }
        true
    }
}
