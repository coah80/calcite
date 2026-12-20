use super::*;
use crate::vm::{
    Data,
    Value::{Int, Null},
};
use crate::{MapPacket, MapPatch, Plugins, Sender, Server};

impl Plugins {
    pub fn has_map_renderers(&self) -> bool {
        !self.bindings.rendered_maps.is_empty()
    }
    pub fn renders_map(&self, id: i32) -> bool {
        self.bindings.rendered_maps.contains_key(&id)
    }

    pub fn render_map_views(&mut self, server: &mut dyn Server, id: i32, viewer: u128) {
        let Some(&(owner, view)) = self.bindings.rendered_maps.get(&id) else {
            return;
        };
        if !self.bindings.rendered_viewers.insert((id, viewer)) {
            return;
        }
        self.attempt_once(Some(server), owner, "map render", |exec| {
            let player = exec.sender(Sender::Player(viewer))?;
            let (colors, cursors, store) = exec.render_layers(view, player)?;
            let cursors = exec.wire_cursors(&cursors)?;
            if store {
                exec.server_mut()?.set_map_colors(id, &colors);
            }
            exec.server_mut()?.render_map(id, viewer, &colors, cursors);
            Ok(())
        });
    }
}

impl Execution<'_> {
    pub(super) fn default_canvas(&mut self, view: Value, canvas: Value) -> Result<()> {
        let id = self.field(view, "id").int()?;
        let colors = if let Some((array, previous)) = self.vm.bindings.map_buffers.get(&id)
            && self.bytes(*array)? != previous
        {
            self.bytes(*array)?.to_vec()
        } else {
            self.server()?
                .map_colors(id)
                .ok_or_else(|| illegal("missing map"))?
        };
        self.object_mut(canvas)?.data = Data::Bytes(colors);
        let mut cursors = Vec::new();
        for d in self.server()?.map_cursors(id) {
            let c = self.new_object(CURSOR)?;
            let ty = self.cursor_type(d.kind)?;
            let caption = match d.name {
                Some(name) => self.component(name)?,
                None => Null,
            };
            for (key, value) in [
                ("Type", ty),
                ("X", Int(d.x.into())),
                ("Y", Int(d.y.into())),
                ("Direction", Int(d.rotation.into())),
                ("Visible", Int(1)),
                ("Caption", caption),
            ] {
                self.put(c, key, value)?;
            }
            cursors.push(c);
        }
        let list = self.allocate(CURSORS, Data::Values(cursors))?;
        self.put(canvas, "cursors", list)
    }

    fn render_layers(&mut self, view: Value, player: Value) -> Result<(Vec<u8>, Vec<Value>, bool)> {
        let id = self.field(view, "id").int()?;
        let list = self.view_renderers(view)?;
        let mut colors = vec![0; PIXELS];
        let mut cursors = Vec::new();
        let renderers = self.iterable_items(list)?;
        let mut store = !renderers.is_empty();
        for renderer in renderers {
            let contextual = self.field(renderer, "contextual").truth();
            let default = self.vm.heap.class(renderer)? == DEFAULT;
            store &= !contextual && !default;
            let key = format!("map:{id}");
            let layers = if contextual {
                let cache = self.field(renderer, &key);
                if cache != Null {
                    cache
                } else {
                    let cache = self.new_object("java/lang/Object")?;
                    self.put(renderer, &key, cache)?;
                    cache
                }
            } else {
                renderer
            };
            let key = if contextual && player != Null {
                self.id(player)?.to_string()
            } else {
                key
            };
            let mut canvas = self.field(layers, &key);
            if canvas == Null {
                canvas = self.allocate(CANVAS, Data::Bytes(vec![255; PIXELS]))?;
                self.put(canvas, "view", view)?;
                let collection = self.allocate(CURSORS, Data::Values(Vec::new()))?;
                self.put(canvas, "cursors", collection)?;
                self.put(layers, &key, canvas)?;
            }
            if default {
                self.default_canvas(view, canvas)?;
            } else {
                let base = self.field(canvas, "base");
                if base == Null {
                    let base = self.allocate("[B", Data::Bytes(colors.clone()))?;
                    self.put(canvas, "base", base)?;
                } else if let Data::Bytes(buffer) = &mut self.object_mut(base)?.data {
                    buffer.copy_from_slice(&colors);
                }
                self.as_plugin(self.object(renderer)?.owner, |exec| {
                    exec.virtual_call(
                        renderer,
                        "render",
                        "(Lorg/bukkit/map/MapView;Lorg/bukkit/map/MapCanvas;Lorg/bukkit/entity/Player;)V",
                        &[view, canvas, player],
                    )
                })?;
            }
            for (pixel, &overlay) in colors.iter_mut().zip(self.bytes(canvas)?) {
                if overlay != 255 {
                    *pixel = overlay;
                }
            }
            let list = self.field(canvas, "cursors");
            if list != Null {
                cursors.extend_from_slice(&self.vm.heap.values(list)?);
            }
        }
        Ok((colors, cursors, store))
    }

    pub(super) fn render_data(&mut self, view: Value, player: Value) -> Result<Value> {
        let (colors, cursors, _) = self.render_layers(view, player)?;
        let data = self.new_object(RENDER_DATA)?;
        let buffer = self.allocate("[B", Data::Bytes(colors))?;
        let list = self.list(cursors)?;
        self.put(data, "buffer", buffer)?;
        self.put(data, "cursors", list)?;
        Ok(data)
    }

    pub(in crate::api) fn send_map_view(&mut self, player: Value, view: Value) -> Result<()> {
        let viewer = self.id(player)?;
        let (id, info) = self.view_data(view)?;
        let (colors, cursors, _) = self.render_layers(view, player)?;
        let cursors = Some(self.wire_cursors(&cursors)?);
        let patch = Some(MapPatch {
            x: 0,
            y: 0,
            width: 128,
            height: 128,
            colors,
        });
        self.server_mut()?.send_map_patch(
            viewer,
            MapPacket {
                id,
                scale: info.byte("scale").unwrap_or(0),
                locked: info.boolean("locked").unwrap_or(false),
                cursors,
                patch,
            },
        );
        Ok(())
    }
}
