use crate::TileFormat;
use crate::api::{entities::ENTITY_TYPE, location::illegal};
use crate::java::arg;
use crate::vm::{Execution, Member, Result, Value};
use calcite_nbt::{Compound, Tag};

pub(in crate::api) const SPAWNER: &str = "org/bukkit/block/CreatureSpawner";
pub(in crate::api) const BLOCK: &str = "minecraft:spawner";
const MIN: &str = "MinSpawnDelay";
const MAX: &str = "MaxSpawnDelay";
const TYPE: &str = "spawnedType";
const CHANGED: &str = "changedSpawnType";
const DELAYS: [(&str, i32); 3] = [(MIN, 200), (MAX, 800), ("Delay", 20)];

impl Execution<'_> {
    pub(in crate::api) fn read_spawner(&mut self, state: Value, data: &Compound) -> Result<()> {
        let entity = data
            .compound("SpawnData")
            .and_then(|data| data.compound("entity"));
        if let Some(key) = entity.and_then(|e| e.string("id")) {
            let ty = self.registry_entry(ENTITY_TYPE, key)?;
            self.put(state, TYPE, ty)?;
        }
        for (key, default) in DELAYS {
            self.put(
                state,
                key,
                Value::Int(data.get(key).and_then(Tag::int_value).unwrap_or(default)),
            )?;
        }
        Ok(())
    }

    pub(in crate::api) fn write_spawner(&self, state: Value, data: &mut Compound) -> Result<()> {
        let ty = self.field(state, TYPE);
        if self.field(state, CHANGED).truth()
            || !data.contains_key("SpawnData") && ty != Value::Null
        {
            let mut spawn = Compound::new();
            let mut entity = Compound::new();
            if ty != Value::Null {
                let key = self.text(self.field(ty, "registryKey"))?;
                entity.insert("id".into(), Tag::String(key.into()));
            }
            spawn.insert("entity".into(), Tag::Compound(entity));
            data.insert("SpawnData".into(), Tag::Compound(spawn));
            data.insert("SpawnPotentials".into(), Tag::List(Vec::new()));
        }
        for (key, _) in DELAYS {
            data.insert(key.into(), Tag::Short(self.field(state, key).int()? as i16));
        }
        Ok(())
    }

    pub(super) fn apply_spawner(
        &mut self,
        state: Value,
        level: usize,
        pos: [i32; 3],
    ) -> Result<bool> {
        if self.vm.heap.class(state)? != SPAWNER {
            return Ok(true);
        }
        let Some(mut data) = self.server_mut()?.tile_data(level, pos, TileFormat::Custom) else {
            return Ok(false);
        };
        self.write_spawner(state, &mut data)?;
        Ok(self.server_mut()?.update_tile(level, pos, &data, true))
    }

    pub(super) fn spawner_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        match m.name {
            "getSpawnedType" => return Ok(Some(self.field(this, TYPE))),
            "setSpawnedType" => {
                let ty = arg(args, 0)?;
                if ty != Value::Null {
                    self.spawned_type_key(ty)?;
                }
                self.put(this, TYPE, ty)?;
                self.put(this, CHANGED, true.into())?;
                return Ok(Some(Value::Null));
            }
            "getMinSpawnDelay" | "getMaxSpawnDelay" | "getDelay" => {
                return Ok(Some(self.field(this, &m.name[3..])));
            }
            "setMinSpawnDelay" | "setMaxSpawnDelay" | "setDelay" => {
                let key = &m.name[3..];
                let ticks = arg(args, 0)?.int()?;
                let invalid = match key {
                    MIN => ticks < 0 || ticks > self.field(this, MAX).int()?,
                    MAX => ticks <= 0 || ticks < self.field(this, MIN).int()?,
                    _ => ticks < -1,
                };
                if invalid || ticks > i32::from(i16::MAX) {
                    return Err(illegal("invalid spawner delay"));
                }
                self.put(this, key, Value::Int(ticks))?;
                return Ok(Some(Value::Null));
            }
            _ => self.snapshot_api(m, this, args),
        }
    }
}
