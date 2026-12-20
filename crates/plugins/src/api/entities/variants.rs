use crate::{
    EntityEdit,
    api::location::illegal,
    java::arg,
    vm::{Execution, Member, Result, Value},
};
use calcite_nbt::{Compound, Tag};

impl Execution<'_> {
    pub(super) fn entity_variant(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let property = match m.name {
            "setVillagerLevel" => {
                let level = arg(args, 0)?.int()?;
                if !(1..=5).contains(&level) {
                    return Err(illegal("villager level must be between 1 and 5"));
                }
                let mut data = Compound::new();
                data.insert("level".into(), Tag::Int(level));
                return self
                    .edit_entity(self.id(this)?, EntityEdit::Merge("VillagerData", data))
                    .map(Some);
            }
            "getMainGene" | "setMainGene" | "getHiddenGene" | "setHiddenGene"
                if self
                    .vm
                    .classes
                    .entities
                    .craft_type(self.vm.heap.class(this)?)
                    == Some("Panda") =>
            {
                let key = &m.name[3..];
                let id = self.id(this)?;
                if m.name.starts_with("set") {
                    let gene = self.text(arg(args, 0)?)?.to_ascii_lowercase();
                    return self.set_entity_tag(id, key, Tag::String(gene)).map(Some);
                }
                let gene = self
                    .entity_tags(id)?
                    .string(key)
                    .unwrap_or("normal")
                    .to_ascii_uppercase();
                return self
                    .enum_value("org/bukkit/entity/Panda$Gene", &gene)
                    .map(Some);
            }
            "getBodyColor" | "setBodyColor" | "getPatternColor" | "setPatternColor"
            | "getPattern" | "setPattern"
                if self
                    .vm
                    .classes
                    .entities
                    .craft_type(self.vm.heap.class(this)?)
                    == Some("TropicalFish") =>
            {
                &m.name[3..]
            }
            _ => return Ok(None),
        };
        let id = self.id(this)?;
        let variant = self.entity_tags(id)?.int("Variant").unwrap_or(0);
        let shift = if property == "BodyColor" { 16 } else { 24 };
        if m.name.starts_with("set") {
            let index = self.field(arg(args, 0)?, "ordinal").int()?;
            let packed = if property == "Pattern" {
                (variant & !0xffff) | (index % 6) << 8 | index / 6
            } else {
                (variant & !(255 << shift)) | (index << shift)
            };
            return self
                .set_entity_tag(id, "Variant", Tag::Int(packed))
                .map(Some);
        }
        if property == "Pattern" {
            self.enum_at(
                "org/bukkit/entity/TropicalFish$Pattern",
                (variant & 1) * 6 + ((variant >> 8) & 255),
            )
            .map(Some)
        } else {
            self.enum_at("org/bukkit/DyeColor", (variant >> shift) & 15)
                .map(Some)
        }
    }
}
