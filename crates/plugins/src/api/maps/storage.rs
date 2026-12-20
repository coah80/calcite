use super::{CRAFT_VIEW, PIXELS, RENDER_DATA, illegal};
use crate::java::arg;
use crate::vm::{
    Data, Execution, Member, Result, Value,
    Value::{Int, Null},
};
use crate::{Plugins, Sender, Server};

pub(in crate::api) const INDEX: &str = "net/minecraft/world/level/saveddata/maps/MapIndex";
pub(in crate::api) const SAVED_MAP: &str = "net/minecraft/world/level/saveddata/maps/MapItemSavedData";

impl Plugins {
    pub(in crate::api) fn sync_map_buffers(&mut self, server: &mut dyn Server) {
        for (&id, (array, previous)) in &mut self.bindings.map_buffers {
            let Ok(object) = self.heap.object_mut(*array) else {
                continue;
            };
            let Data::Bytes(bytes) = &mut object.data else {
                continue;
            };
            if bytes != previous {
                server.set_map_colors(id, bytes);
                previous.copy_from_slice(bytes);
            } else if let Some(current) = server.map_colors(id)
                && current != *bytes
            {
                bytes.copy_from_slice(&current);
                *previous = current;
            }
        }
    }
}

impl Execution<'_> {
    fn write_map_buffer(&mut self, id: i32, array: Value) -> Result<()> {
        let bytes = self.bytes(array)?;
        if bytes.len() != PIXELS {
            return Err(illegal("map must contain 16384 colors"));
        }
        let colors = bytes.to_vec();
        self.server_mut()?.set_map_colors(id, &colors);
        self.vm.bindings.map_buffers.insert(id, (array, colors));
        Ok(())
    }

    pub(in crate::api) fn saved_map_field(
        &mut self,
        m: Member<'_>,
        this: Value,
        write: Option<Value>,
    ) -> Result<Value> {
        match (m.class, m.name) {
            (INDEX, "lastMapId") => {
                if let Some(value) = write {
                    self.server_mut()?.set_last_map_id(value.int()?);
                }
                Ok(Int(self.server()?.last_map_id()))
            }
            (SAVED_MAP, "colors") => {
                let id = self.field(this, "id");
                if let Some(array) = write {
                    if self.bytes(array)?.len() != PIXELS {
                        return Err(illegal("invalid map buffer"));
                    }
                    if let Int(id) = id {
                        self.write_map_buffer(id, array)?;
                    }
                    self.put(this, "colors", array)?;
                    return Ok(array);
                }
                if let Int(id) = id {
                    if let Some(&(array, _)) = self.vm.bindings.map_buffers.get(&id) {
                        return Ok(array);
                    }
                    let colors = self
                        .server()?
                        .map_colors(id)
                        .ok_or_else(|| illegal("unknown map"))?;
                    let array = self.allocate("[B", Data::Bytes(colors.clone()))?;
                    self.vm.bindings.map_buffers.insert(id, (array, colors));
                    return Ok(array);
                }
                Ok(self.field(this, "colors"))
            }
            (SAVED_MAP, "carriedByPlayers") => {
                let mut entries = Vec::new();
                if let Int(id) = self.field(this, "id") {
                    for uuid in self.server()?.map_viewers(id) {
                        let player = self.sender(Sender::Player(uuid))?;
                        let handle = self.native_player(player)?;
                        let holder = self.new_object(
                            "net/minecraft/world/level/saveddata/maps/MapItemSavedData$HoldingPlayer",
                        )?;
                        self.put(holder, "player", handle)?;
                        entries.push((handle, holder));
                    }
                }
                let existing = self.field(this, m.name);
                if existing != Null {
                    self.object_mut(existing)?.data = Data::Map(entries);
                    return Ok(existing);
                }
                let players = self.allocate("java/util/HashMap", Data::Map(entries))?;
                self.put(this, m.name, players)?;
                Ok(players)
            }
            (CRAFT_VIEW, "worldMap") if write.is_none() => self.world_map(this),
            (CRAFT_VIEW | RENDER_DATA, _) => {
                if let Some(value) = write {
                    self.put(this, m.name, value)?;
                }
                Ok(self.field(this, m.name))
            }
            _ => Err(illegal("unknown map field")),
        }
    }

    pub(in crate::api) fn world_map(&mut self, view: Value) -> Result<Value> {
        let map = self.field(view, "worldMap");
        if view == Null || map != Null {
            return Ok(map);
        }
        let map = self.new_object(SAVED_MAP)?;
        self.put(map, "id", self.field(view, "id"))?;
        self.put(view, "worldMap", map)?;
        Ok(map)
    }

    pub(in crate::api) fn next_map_id(&mut self, index: Value) -> Result<Value> {
        let next = self.server()?.last_map_id().wrapping_add(1);
        self.server_mut()?.set_last_map_id(next);
        self.put(index, "dirty", true.into())?;
        self.native_map_id(next)
    }

    pub(in crate::api) fn set_level_map(&mut self, level: Value, map_id: Value, map: Value) -> Result<()> {
        let world = self.level_index(level)?;
        let id = self.field(map_id, "id").int()?;
        let origin = [self.field(map, "x").double()?, self.field(map, "z").double()?];
        let scale = self.field(map, "scale").int()? as i8;
        let tracking = ["trackingPosition", "unlimitedTracking"].map(|key| self.field(map, key).truth());
        if !self.server_mut()?.insert_map(world, id, origin, scale, tracking) {
            return Err(illegal("invalid map origin"));
        }
        self.put(map, "id", Int(id))?;
        self.write_map_buffer(id, self.field(map, "colors"))?;
        let view = self.map_view_value(id)?;
        self.put(view, "worldMap", map)
    }

    pub(super) fn saved_map_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        Ok(Some(match (m.class, m.name) {
            (SAVED_MAP, "createFresh") => {
                let map = self.new_object(SAVED_MAP)?;
                for (i, key) in [
                    "x",
                    "z",
                    "scale",
                    "trackingPosition",
                    "unlimitedTracking",
                    "dimension",
                ]
                .into_iter()
                .enumerate()
                {
                    self.put(map, key, arg(args, i)?)?;
                }
                let colors = self.allocate("[B", Data::Bytes(vec![0; PIXELS]))?;
                self.put(map, "colors", colors)?;
                map
            }
            (INDEX, "getNextMapId") => self.next_map_id(this)?,
            (_, "setDirty") => {
                let dirty = args.first().copied().unwrap_or(true.into());
                if dirty.truth()
                    && let Int(id) = self.field(this, "id")
                    && let Some(&(array, _)) = self.vm.bindings.map_buffers.get(&id)
                {
                    self.write_map_buffer(id, array)?;
                }
                self.put(this, "dirty", dirty)?;
                Null
            }
            (_, "isDirty") => self.field(this, "dirty").truth().into(),
            _ => return Ok(None),
        }))
    }
}
