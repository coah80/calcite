use crate::api::location::illegal;
use crate::java::arg;
use crate::vm::{Data, Execution, Member, Result, Value};
use calcite_nbt::{Compound, Tag};

pub(in crate::api) const FACTORY: &str = "org/bukkit/entity/EntityFactory";
pub(in crate::api) const SNAPSHOT: &str = "org/bukkit/entity/EntitySnapshot";

fn parse_snapshot(text: &str) -> Result<Compound> {
    let Tag::Compound(data) = calcite_snbt::parse_snbt(text).map_err(illegal)? else {
        return Err(illegal("entity snapshot must be a compound"));
    };
    Ok(data)
}

impl Execution<'_> {
    fn snapshot_value(&mut self, mut data: Compound) -> Result<Value> {
        let kind = data
            .string("id")
            .and_then(calcite_data::identifier::parse)
            .filter(|key| self.vm.classes.entities.entity_class(key).is_some())
            .ok_or_else(|| illegal("missing or unknown entity type"))?;
        data.remove("UUID");
        data.remove("Pos");
        data.insert("id".into(), Tag::String(kind.clone()));
        let text = data.to_string();
        self.charge(text.len())?;
        let snapshot = self.allocate(SNAPSHOT, Data::Text(text))?;
        let ty = self.registry_entry(super::ENTITY_TYPE, &kind)?;
        self.put(snapshot, "type", ty)?;
        Ok(snapshot)
    }

    pub(super) fn entity_snapshot_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let result = match m.name {
            "getEntityFactory" => self.named(FACTORY, "INSTANCE")?,
            "createSnapshot" => {
                let Some(data) = self.server()?.entity_snapshot(self.id(this)?) else {
                    return Ok(Some(Value::Null));
                };
                self.snapshot_value(data)?
            }
            "createEntitySnapshot" => {
                let input = arg(args, 0)?;
                self.charge(self.text(input)?.len())?;
                self.snapshot_value(parse_snapshot(self.text(input)?)?)?
            }
            "getAsString" => self.string(self.text(this)?.to_owned())?,
            "getEntityType" => self.field(this, "type"),
            "createEntity" if m.descriptor.starts_with("(Lorg/bukkit/Location;") => {
                let location = self.location(arg(args, 0)?)?;
                let data = parse_snapshot(self.text(this)?)?;
                let kind = data
                    .string("id")
                    .ok_or_else(|| illegal("missing entity type"))?
                    .to_owned();
                self.create_world_entity(location, &kind, data)?
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
