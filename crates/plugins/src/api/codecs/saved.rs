use crate::DataHolder;
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const TYPE: &str = "net/minecraft/world/level/saveddata/SavedDataType";
const SAVED: &str = "net/minecraft/world/level/saveddata/SavedData";
const STORAGE: &str = "net/minecraft/world/level/storage/SavedDataStorage";
pub(in crate::api) const ACCESS: &str =
    "net/minecraft/world/level/storage/LevelStorageSource$LevelStorageAccess";
pub(super) const RESOURCE: &str = "net/minecraft/world/level/storage/LevelResource";
pub(super) const FIX_TYPES: &str = "net/minecraft/util/datafix/DataFixTypes";
const LEVEL_RESOURCES: &[(&str, &str)] = &[
    ("PLAYER_ADVANCEMENTS_DIR", "players/advancements"),
    ("PLAYER_STATS_DIR", "players/stats"),
    ("PLAYER_DATA_DIR", "players/data"),
    ("PLAYER_OLD_DATA_DIR", "players"),
    ("LEVEL_DATA_FILE", "level.dat"),
    ("OLD_LEVEL_DATA_FILE", "level.dat_old"),
    ("ICON_FILE", "icon.png"),
    ("LOCK_FILE", "session.lock"),
    ("GENERATED_DIR", "generated"),
    ("DATAPACK_DIR", "datapacks"),
    ("MAP_RESOURCE_FILE", "resourcepacks/resources.zip"),
    ("DATA", "data"),
    ("ROOT", "."),
];

pub(super) fn native(class: &str) -> bool {
    matches!(class, TYPE | SAVED | STORAGE | ACCESS | RESOURCE)
}

pub(super) fn level_resource(field: &str) -> Option<&'static str> {
    LEVEL_RESOURCES.iter().find(|&&(name, _)| name == field).map(|&(_, id)| id)
}

impl Execution<'_> {
    fn saved_data_key(&self, ty: Value) -> Result<String> {
        let name = self.vm.plugins[self.principal]
            .info
            .name
            .to_ascii_lowercase();
        let id = self.text(self.field(ty, "id"))?.replace(':', "/");
        Ok(format!("calcite:saved/{name}/{id}"))
    }

    pub(crate) fn flush_saved_data(&mut self) -> Result<()> {
        let plugin = self.vm.plugins[self.principal].instance;
        let cache = self.field(plugin, "savedData");
        if cache == Value::Null {
            return Ok(());
        }
        for (ty, value) in self.pairs(cache)?.to_vec() {
            if !self.field(value, "dirty").truth() {
                continue;
            }
            let data = self.write_codec(self.field(ty, "codec"), value, 0)?;
            let mut values = self
                .server()?
                .persistent_values(DataHolder::World(0))
                .unwrap_or_default();
            values.insert(self.saved_data_key(ty)?, data);
            if !self
                .server_mut()?
                .set_persistent_values(DataHolder::World(0), values)
            {
                return Err(Fault::invalid("failed to save world data"));
            }
            self.put(value, "dirty", false.into())?;
        }
        Ok(())
    }

    pub(super) fn saved_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        let value = match (m.class, m.name) {
            (RESOURCE, "<init>") => {
                self.object_mut(this)?.data = Data::Text(self.text(first()?)?.into());
                Value::Null
            }
            (RESOURCE, "id" | "toString") => self.string(self.text(this)?.to_owned())?,
            (ACCESS | super::super::MINECRAFT_SERVER, "getLevelPath" | "getWorldPath" | "getDimensionPath") => {
                let path = if m.name != "getDimensionPath" {
                    self.server()?.world_directory().join(self.text(first()?)?)
                } else {
                    let id = self.text(self.field(first()?, "id"))?;
                    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
                    self.server()?.world_directory().join("dimensions").join(namespace).join(path)
                };
                self.allocate(
                    "java/nio/file/Path",
                    Data::Text(path.to_string_lossy().into_owned()),
                )?
            }
            (super::super::MINECRAFT_SERVER, "getDataStorage") => self.named(STORAGE, "server")?,
            (TYPE, "<init>")
                if m.descriptor.starts_with(
                    "(Lnet/minecraft/resources/Identifier;Ljava/util/function/Supplier;",
                ) =>
            {
                for (i, name) in ["id", "constructor", "codec", "dataFixType"]
                    .iter()
                    .enumerate()
                {
                    self.put(this, name, arg(args, i)?)?;
                }
                Value::Null
            }
            (TYPE, "id" | "constructor" | "codec" | "dataFixType") => self.field(this, m.name),
            (SAVED, "<init>") => {
                self.put(this, "dirty", false.into())?;
                Value::Null
            }
            (SAVED, "setDirty") => {
                self.put(this, "dirty", args.first().copied().unwrap_or(true.into()))?;
                Value::Null
            }
            (SAVED, "isDirty") => self.field(this, "dirty"),
            (STORAGE, "get" | "computeIfAbsent" | "set") => {
                let ty = first()?;
                if self.text(ty).ok()==Some("minecraft:maps/last_id") {
                    return self.named(super::super::maps::INDEX,"server").map(Some);
                }
                let plugin = self.vm.plugins[self.principal].instance;
                let mut cache = self.field(plugin, "savedData");
                if cache == Value::Null {
                    cache = self.allocate("java/util/LinkedHashMap", Data::Map(Vec::new()))?;
                    self.put(plugin, "savedData", cache)?;
                }
                let id = self.field(ty, "id");
                let cached = self
                    .pairs(cache)?
                    .iter()
                    .copied()
                    .find(|(k, _)| self.equal(self.field(*k, "id"), id));
                let key = self.saved_data_key(ty)?;
                let value = if m.name == "set" {
                    arg(args, 1)?
                } else if let Some((_, v)) = cached {
                    return Ok(Some(v));
                } else if let Some(values) = self.server()?.persistent_values(DataHolder::World(0))
                    && let Some(data) = values.get(&key)
                {
                    let v = self.read_codec(self.field(ty, "codec"), data, 0)?;
                    self.put(v, "dirty", false.into())?;
                    v
                } else if m.name == "computeIfAbsent" {
                    let v = self.virtual_call(
                        self.field(ty, "constructor"),
                        "get",
                        "()Ljava/lang/Object;",
                        &[],
                    )?;
                    self.put(v, "dirty", true.into())?;
                    v
                } else {
                    return Ok(Some(Value::Null));
                };
                if m.name == "set" {
                    self.put(value, "dirty", true.into())?;
                }
                self.map_put(cache, cached.map_or(ty, |(k, _)| k), value)?;
                if m.name == "set" { Value::Null } else { value }
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }
}
