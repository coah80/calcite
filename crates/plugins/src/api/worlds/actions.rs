use super::BORDER;
use crate::api::location::illegal;
use crate::java::arg;
use crate::vm::{Execution, Member, Result, Value};
use crate::{Blast, Border, BorderChange, Location, PlayerBorder};
use Value::{Double, Int, Null};

const LIMIT: f64 = 29_999_984.;

impl Execution<'_> {
    pub(super) fn world_action(
        &mut self,
        world: usize,
        m: Member<'_>,
        args: &[Value],
    ) -> Result<Value> {
        let mut location = Location {
            world,
            position: [0.; 3],
            rotation: [0.; 2],
        };
        let source_first = m.arguments().next() == Some("Lorg/bukkit/entity/Entity;");
        if source_first && m.arguments().nth(1) == Some("F") {
            location = self.entity_location(arg(args, 0)?)?;
            if location.world != world {
                return Err(illegal("source is in another world"));
            }
        }
        let mut coordinates = location.position.iter_mut();
        let mut options = [source_first, true, true];
        let mut flags = options.iter_mut();
        let mut source = None;
        let mut power = 0.;
        for (ty, &value) in m.arguments().zip(args) {
            match ty {
                "Lorg/bukkit/Location;" => {
                    let loc = self.location(value)?;
                    if world != loc.world {
                        return Err(illegal("location is in another world"));
                    }
                    for (dest, x) in coordinates.by_ref().zip(loc.position) {
                        *dest = x;
                    }
                }
                "Lorg/bukkit/entity/Entity;" if value != Null => source = Some(self.id(value)?),
                "Lorg/bukkit/entity/Entity;" => (),
                "D" => {
                    *coordinates
                        .next()
                        .ok_or_else(|| illegal("unexpected coordinate"))? = value.double()?
                }
                "F" => power = value.float()?,
                "Z" => {
                    *flags
                        .next()
                        .ok_or_else(|| illegal("unexpected explosion flag"))? = value.truth()
                }
                _ => return Err(illegal("invalid world action arguments")),
            }
        }
        if !location.position.into_iter().all(f64::is_finite) {
            return Err(illegal("invalid location"));
        }
        if m.name == "createExplosion" {
            if !power.is_finite() || power < 0. {
                return Err(illegal("invalid explosion power"));
            }
            self.charge(4096usize.saturating_add((power.powi(3) * 128.) as usize))?;
            return Ok(self
                .server_mut()?
                .create_explosion(Blast {
                    location,
                    power,
                    fire: options[0],
                    breaks: options[1],
                    exclude_source: options[2],
                    source,
                })
                .into());
        }
        self.charge(8192)?;
        let uuid = self
            .server_mut()?
            .strike_lightning(location, m.name == "strikeLightningEffect")
            .ok_or_else(|| illegal("could not spawn lightning"))?;
        self.entity_value(uuid)
    }

    pub(super) fn border_values(&self, object: Value) -> Result<Border> {
        let world = self.field(object, "world");
        if world != Null {
            return Ok(self
                .server()?
                .world(self.level_index(world)?)
                .ok_or_else(|| illegal("world unloaded"))?
                .border);
        }
        let number = |key| self.field(object, key).number().ok();
        let mut size = number("size").unwrap_or(2. * LIMIT);
        if let Some(duration) = number("duration").filter(|&ticks| ticks > 0.) {
            let elapsed = self
                .current_tick()
                .int()?
                .wrapping_sub(self.field(object, "start").int()?);
            let from = self.field(object, "from").double()?;
            size = from + (size - from) * (f64::from(elapsed) / duration).clamp(0., 1.);
        }
        Ok(Border {
            center: [number("x").unwrap_or(0.), number("z").unwrap_or(0.)],
            size,
            damage: number("damage").unwrap_or(0.2),
            buffer: number("buffer").unwrap_or(5.),
            warning_distance: self.field(object, "distance").int().unwrap_or(5),
            warning_time: self.field(object, "time").int().unwrap_or(300),
        })
    }

    pub(super) fn personal_border(&mut self, player: Value, args: &[Value]) -> Result<Value> {
        let Some(&object) = args.first() else {
            return Ok(self.field(player, "personalBorder"));
        };
        let id = self.id(player)?;
        let world = self.field(object, "world");
        let (border, stored) = if object == Null || world != Null {
            if world != Null && self.level_index(world)? != self.entity_location(player)?.world {
                return Err(illegal("border belongs to another world"));
            }
            (PlayerBorder::World, Null)
        } else {
            if self.vm.heap.class(object)? != BORDER {
                return Err(illegal("expected a world border"));
            }
            let border = self.border_values(object)?;
            let target = self.field(object, "size").double().unwrap_or(border.size);
            let duration = self.field(object, "duration").double().unwrap_or_default() as i64;
            let elapsed = self
                .current_tick()
                .int()?
                .wrapping_sub(self.field(object, "start").int().unwrap_or_default());
            let remaining = (duration - i64::from(elapsed)).max(0);
            (
                PlayerBorder::Virtual {
                    border,
                    target,
                    remaining,
                },
                object,
            )
        };
        if !self.server_mut()?.player_border(id, border) {
            return Err(illegal("player unavailable"));
        }
        self.put(player, "personalBorder", stored)?;
        Ok(Null)
    }

    pub(super) fn border_set(
        &mut self,
        object: Value,
        border: Border,
        m: Member<'_>,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use BorderChange::*;
        let first = arg(args, 0)?;
        let change = match m.name {
            "setWarningDistance" => WarningDistance(first.int()?.max(0)),
            "setWarningTime" | "setWarningTimeTicks" => {
                let value = first.int()?;
                if value < 0 {
                    return Err(illegal("negative warning time"));
                }
                WarningTime(
                    if m.name == "setWarningTime" && m.class != super::NATIVE_BORDER {
                        value
                            .checked_mul(20)
                            .ok_or_else(|| illegal("warning time too large"))?
                    } else {
                        value
                    },
                )
            }
            "setDamageAmount" => Damage(first.double()?.max(0.)),
            "setDamageBuffer" => Buffer(first.double()?.max(0.)),
            "setCenter" => {
                let center = if args.len() == 1 {
                    let [x, _, z] = self.coordinates(first)?;
                    [x, z]
                } else {
                    [first.double()?, args[1].double()?]
                };
                if !center.iter().all(|v| v.abs() <= LIMIT) {
                    return Err(illegal("invalid world border center"));
                }
                Center(center)
            }
            "setSize" | "changeSize" => {
                let size = first.double()?;
                if !(1.0..=2. * LIMIT).contains(&size) {
                    return Err(illegal("invalid world border size"));
                }
                let ticks = match args {
                    [_, ticks] if m.name == "changeSize" => ticks.long()?,
                    [_, seconds] => seconds.long()?.saturating_mul(20),
                    [_, unit, duration] => {
                        crate::api::scheduler::time_ticks(self.text(*unit)?, duration.long()?)?
                            .min(i64::MAX as u64) as i64
                    }
                    _ => 0,
                };
                if !(0..=i64::from(i32::MAX)).contains(&ticks) {
                    return Err(illegal("invalid border duration"));
                }
                Size {
                    from: border.size,
                    size,
                    ticks,
                }
            }
            _ => return Ok(None),
        };
        let world = self.field(object, "world");
        if world != Null {
            let index = self.level_index(world)?;
            if !self.server_mut()?.change_border(index, change) {
                return Err(illegal("world unloaded"));
            }
        } else {
            match change {
                Center([x, z]) => {
                    self.put(object, "x", Double(x))?;
                    self.put(object, "z", Double(z))?;
                }
                Size { from, size, ticks } => {
                    self.put(object, "from", Double(from))?;
                    self.put(object, "size", Double(size))?;
                    self.put(object, "duration", Double(ticks as f64))?;
                    self.put(object, "start", self.current_tick())?;
                }
                WarningTime(v) => self.put(object, "time", Int(v))?,
                WarningDistance(v) => self.put(object, "distance", Int(v))?,
                Damage(v) => self.put(object, "damage", Double(v))?,
                Buffer(v) => self.put(object, "buffer", Double(v))?,
            }
            let viewers = self
                .vm
                .bindings
                .senders
                .iter()
                .filter_map(|(&id, &player)| {
                    (self.field(player, "personalBorder") == object).then_some(id)
                })
                .collect::<Vec<_>>();
            for id in viewers {
                if self.server()?.player_name(id).is_some()
                    && !self
                        .server_mut()?
                        .player_border(id, PlayerBorder::Change(change))
                {
                    return Err(illegal("could not update player border"));
                }
            }
        }
        Ok(Some(Null))
    }
}
