use super::set_tag;
use crate::api::{color::DYE, location::illegal};
use crate::{
    Item, Location,
    java::arg,
    vm::{Execution, Member, Result, Value},
};
use calcite_nbt::{Compound, Tag};

const COMPASS: &str = "org/bukkit/inventory/meta/CompassMeta";
const BUNDLE: &str = "org/bukkit/inventory/meta/BundleMeta";
const CROSSBOW: &str = "org/bukkit/inventory/meta/CrossbowMeta";
pub(super) const STEW: &str = "org/bukkit/inventory/meta/SuspiciousStewMeta";
const FISH: &str = "org/bukkit/inventory/meta/TropicalFishBucketMeta";
const AXOLOTL: &str = "org/bukkit/inventory/meta/AxolotlBucketMeta";
const TRACKER: &str = "minecraft:lodestone_tracker";
const PATTERN: &str = "minecraft:tropical_fish/pattern";
const BODY: &str = "minecraft:tropical_fish/base_color";
const COLOR: &str = "minecraft:tropical_fish/pattern_color";
const VARIANT: &str = "minecraft:axolotl/variant";
pub(super) const EFFECTS: &str = "minecraft:suspicious_stew_effects";

pub(super) fn is_extra(name: &str) -> bool {
    matches!(name, COMPASS | BUNDLE | CROSSBOW | STEW | FISH | AXOLOTL)
}

pub(super) fn extra_class(name: &str) -> Option<&'static str> {
    Some(match name {
        "compass" => COMPASS,
        "bundle" => BUNDLE,
        _ if name.ends_with("_bundle") => BUNDLE,
        "crossbow" => CROSSBOW,
        "suspicious_stew" => STEW,
        "tropical_fish_bucket" => FISH,
        "axolotl_bucket" => AXOLOTL,
        _ => return None,
    })
}

impl Execution<'_> {
    fn compass_meta(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
        data: &mut Compound,
    ) -> Result<Option<Value>> {
        let mut tracker = data.compound(TRACKER).cloned().unwrap_or_default();
        match m.name {
            "hasLodestone" => return Ok(Some(tracker.contains_key("target").into())),
            "isLodestoneTracked" => return Ok(Some(tracker.boolean("tracked").unwrap_or(true).into())),
            "getLodestone" => {
                let Some(target) = tracker.compound("target") else {
                    return Ok(Some(Value::Null));
                };
                let Some(&[x, y, z]) = target.int_array("pos") else {
                    return Ok(Some(Value::Null));
                };
                let Some(key) = target.string("dimension") else {
                    return Ok(Some(Value::Null));
                };
                let key = self.string(key)?;
                let world = self.find_world(key)?;
                if world == Value::Null {
                    return Ok(Some(Value::Null));
                }
                let location = Location {
                    world: self.level_index(world)?,
                    position: [x, y, z].map(f64::from),
                    rotation: [0.; 2],
                };
                return self.location_object(location, None).map(Some);
            }
            "setLodestone" => {
                let value = arg(args, 0)?;
                if value == Value::Null {
                    tracker.remove("target");
                } else {
                    let loc = self.location(value)?;
                    let world = self
                        .server()?
                        .world(loc.world)
                        .ok_or_else(|| illegal("world unloaded"))?;
                    let mut target = Compound::new();
                    target.insert("dimension".into(), Tag::String(world.key));
                    target.insert(
                        "pos".into(),
                        Tag::IntArray(loc.position.map(|n| n.floor() as i32).to_vec()),
                    );
                    tracker.insert("target".into(), Tag::Compound(target));
                }
            }
            "setLodestoneTracked" => {
                set_tag(
                    &mut tracker,
                    "tracked",
                    (!arg(args, 0)?.truth()).then_some(Tag::Byte(0)),
                );
            }
            _ => return Ok(None),
        }
        set_tag(
            data,
            TRACKER,
            (!tracker.is_empty()).then_some(Tag::Compound(tracker)),
        );
        self.set_item_data(this, data)?;
        Ok(Some(Value::Null))
    }

    fn contained_items(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
        data: &mut Compound,
        crossbow: bool,
    ) -> Result<Option<Value>> {
        let key = if crossbow {
            "minecraft:charged_projectiles"
        } else {
            "minecraft:bundle_contents"
        };
        let contents = data.list(key).unwrap_or_default();
        let input = match m.name {
            "hasItems" | "hasChargedProjectiles" => return Ok(Some((!contents.is_empty()).into())),
            "getItems" | "getChargedProjectiles" => {
                let mut values = Vec::with_capacity(contents.len());
                for tag in contents {
                    let Tag::Compound(stack) = tag else {
                        return Err(illegal("invalid contained item"));
                    };
                    values.push(self.item_value(Item::from_nbt(stack)?)?);
                }
                return self.list(values).map(Some);
            }
            "addItem" | "addChargedProjectile" => vec![arg(args, 0)?],
            "setItems" | "setChargedProjectiles" => match arg(args, 0)? {
                Value::Null => Vec::new(),
                items => self.iterable_items(items)?,
            },
            _ => return Ok(None),
        };
        let mut items = if m.name.starts_with("add") {
            contents.to_vec()
        } else {
            Vec::with_capacity(input.len())
        };
        for value in input {
            let item = self.item_data(value)?;
            if item.is_empty() {
                return Err(illegal("empty contained item"));
            }
            if crossbow
                && !matches!(
                    item.kind.as_str(),
                    "minecraft:arrow"
                        | "minecraft:spectral_arrow"
                        | "minecraft:tipped_arrow"
                        | "minecraft:firework_rocket"
                )
            {
                return Err(illegal("not a crossbow projectile"));
            }
            items.push(Tag::Compound(item.to_nbt()?));
        }
        set_tag(data, key, (!items.is_empty()).then_some(Tag::List(items)));
        self.set_item_data(this, data)?;
        Ok(Some(Value::Null))
    }

    pub(super) fn extra_meta(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
        data: &mut Compound,
    ) -> Result<Option<Value>> {
        let class = self.vm.heap.class(this)?;
        let (key, ty, default) = match (class, m.name) {
            (COMPASS, _) => return self.compass_meta(m, this, args, data),
            (BUNDLE | CROSSBOW, _) => return self.contained_items(m, this, args, data, class == CROSSBOW),
            (STEW, _) => return self.potion_meta(m, this, args, data),
            (FISH, "hasVariant") => {
                return Ok(Some(
                    [PATTERN, COLOR, BODY]
                        .iter()
                        .any(|&k| data.contains_key(k))
                        .into(),
                ));
            }
            (FISH, "getPattern" | "setPattern") => (PATTERN, "org/bukkit/entity/TropicalFish$Pattern", "kob"),
            (FISH, "getBodyColor" | "setBodyColor") => (BODY, DYE, "white"),
            (FISH, "getPatternColor" | "setPatternColor") => (COLOR, DYE, "white"),
            (AXOLOTL, "hasVariant") => return Ok(Some(data.contains_key(VARIANT).into())),
            (AXOLOTL, "getVariant" | "setVariant") => (VARIANT, "org/bukkit/entity/Axolotl$Variant", "lucy"),
            _ => return Ok(None),
        };
        if m.name.starts_with("get") {
            return self
                .enum_value(ty, &data.string(key).unwrap_or(default).to_ascii_uppercase())
                .map(Some);
        }
        let value = arg(args, 0)?;
        let tag = if value == Value::Null {
            None
        } else {
            Some(Tag::String(self.text(value)?.to_ascii_lowercase()))
        };
        set_tag(data, key, tag);
        self.set_item_data(this, data)?;
        Ok(Some(Value::Null))
    }
}
