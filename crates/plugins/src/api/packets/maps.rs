use crate::api::maps::DECORATIONS;
use crate::java::arg;
use crate::vm::{
    Execution, Fault, Member, Result, Value,
    Value::{Int, Null},
};
use crate::{EntityPacket, MapCursor, MapPacket, MapPatch};

pub(super) const PACKET: &str = "ClientboundMapItemDataPacket";
const ID: &str = "net/minecraft/world/level/saveddata/maps/MapId";
const PATCH: &str = "net/minecraft/world/level/saveddata/maps/MapItemSavedData$MapPatch";
const DECORATION: &str = "net/minecraft/world/level/saveddata/maps/MapDecoration";
const TYPE: &str = "net/minecraft/world/level/saveddata/maps/MapDecorationType";
const CRAFT_TYPE: &str = "org/bukkit/craftbukkit/map/CraftMapCursor$CraftType";
const PATCH_FIELDS: [&str; 5] = ["startX", "startY", "width", "height", "mapColors"];
const DECORATION_FIELDS: [&str; 5] = ["type", "x", "y", "rot", "name"];
const PACKET_FIELDS: [&str; 5] = ["mapId", "scale", "locked", "decorations", "colorPatch"];

pub(super) fn native(name: &str) -> bool {
    matches!(name, ID | PATCH | DECORATION | TYPE | CRAFT_TYPE)
}

impl Execution<'_> {
    pub(in crate::api) fn native_map_id(&mut self, id: i32) -> Result<Value> {
        let value = self.new_object(ID)?;
        self.put(value, "id", Int(id))?;
        Ok(value)
    }

    fn map_decoration_id(&self, value: Value) -> Result<u32> {
        calcite_data::entry_id(DECORATIONS, self.text(value)?)
            .ok_or_else(|| Fault::invalid("unknown map decoration"))
    }

    pub(super) fn map_packet_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        Ok(Some(match (m.class, m.name) {
            (ID, "<init>") => {
                self.put(this, "id", first()?)?;
                Null
            }
            (ID, "id" | "hashCode") => self.field(this, "id"),
            (ID, "equals") => (self.vm.heap.class(first()?).ok() == Some(ID)
                && self.field(this, "id") == self.field(first()?, "id"))
            .into(),
            (PATCH | DECORATION, "<init>") => {
                let names = if m.class == PATCH {
                    PATCH_FIELDS
                } else {
                    DECORATION_FIELDS
                };
                for (i, key) in names.into_iter().enumerate() {
                    self.put(this, key, arg(args, i)?)?;
                }
                Null
            }
            (PATCH | DECORATION, name) if self.object(this)?.get(name).is_some() => self.field(this, name),
            (CRAFT_TYPE, "bukkitToMinecraftHolder" | "bukkitToMinecraft") => {
                let key = self.text(self.field(first()?, "registryKey"))?.to_owned();
                let ty = self.named(TYPE, &key)?;
                if m.name.ends_with("Holder") {
                    self.named_holder(DECORATIONS, &key, ty)?
                } else {
                    ty
                }
            }
            (TYPE, "showOnItemFrame" | "trackCount") => {
                let kind = calcite_data::map_decoration_kind(self.map_decoration_id(this)?)
                    .ok_or_else(|| Fault::invalid("invalid map decoration"))?;
                (if m.name == "showOnItemFrame" {
                    kind.show_on_item_frame
                } else {
                    kind.track_count
                })
                .into()
            }
            (_, name) if let Some(i) = PACKET_FIELDS.iter().position(|&key| key == name) => {
                arg(&self.vm.heap.values(this)?, i)?
            }
            _ => return Ok(None),
        }))
    }

    fn map_optional(&self, value: Value) -> Value {
        if self.vm.heap.class(value).ok() == Some("java/util/Optional") {
            self.field(value, "value")
        } else {
            value
        }
    }

    pub(super) fn map_packet(&mut self, values: &[Value]) -> Result<EntityPacket> {
        let icons = self.map_optional(arg(values, 3)?);
        let patch = self.map_optional(arg(values, 4)?);
        let cursors = if icons == Null {
            None
        } else {
            let icons = self.iterable_items(icons)?;
            let mut cursors = Vec::with_capacity(icons.len());
            for icon in icons {
                let ty = self.field(self.field(icon, "type"), "value");
                let name = self.map_optional(self.field(icon, "name"));
                cursors.push(MapCursor {
                    kind: self.map_decoration_id(ty)?,
                    x: self.field(icon, "x").int()? as i8,
                    y: self.field(icon, "y").int()? as i8,
                    rotation: self.field(icon, "rot").int()? as i8,
                    name: if name == Null {
                        None
                    } else {
                        Some(self.message(name)?)
                    },
                });
            }
            Some(cursors)
        };
        let patch = if patch == Null {
            None
        } else {
            let unit = |name| {
                u8::try_from(self.field(patch, name).int()?).map_err(|_| Fault::invalid("invalid map patch"))
            };
            let width = unit("width")?;
            let height = unit("height")?;
            let colors = self.bytes(self.field(patch, "mapColors"))?;
            if colors.len() != usize::from(width) * usize::from(height) {
                return Err(Fault::invalid("invalid map patch length"));
            }
            Some(MapPatch {
                x: unit("startX")?,
                y: unit("startY")?,
                width,
                height,
                colors: colors.to_vec(),
            })
        };
        Ok(EntityPacket::Map(MapPacket {
            id: self.field(arg(values, 0)?, "id").int()?,
            scale: arg(values, 1)?.int()? as i8,
            locked: arg(values, 2)?.truth(),
            cursors,
            patch,
        }))
    }
}
