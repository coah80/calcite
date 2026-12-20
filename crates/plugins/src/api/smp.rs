use super::location::illegal;
use crate::{
    Plugins, Server,
    java::arg,
    vm::{Data, Execution, Fault, Member, Result, Value},
};
use calcite_nbt::{Compound, Tag};
use std::collections::{HashMap, VecDeque};

#[derive(Default)]
pub(super) struct Cookies(HashMap<u128, HashMap<String, VecDeque<(usize, Value)>>>);

impl Cookies {
    pub fn roots(&self, roots: &mut Vec<Value>) {
        for queue in self.0.values().flat_map(HashMap::values) {
            roots.extend(queue.iter().map(|&(_, future)| future));
        }
    }

    pub fn remove(&mut self, owner: usize) {
        for queue in self.0.values_mut().flat_map(HashMap::values_mut) {
            for (plugin, _) in queue.iter_mut() {
                if *plugin == owner {
                    *plugin = usize::MAX;
                }
            }
        }
    }
}

impl Plugins {
    pub fn cookie_response(&mut self, server: &mut dyn Server, id: u128, key: &str, data: Option<Vec<u8>>) {
        let Some(pending) = self.bindings.cookies.0.get_mut(&id) else {
            return;
        };
        let Some(queue) = pending.get_mut(key) else { return };
        let Some((owner, future)) = queue.pop_front() else {
            return;
        };
        if queue.is_empty() {
            pending.remove(key);
        }
        self.resolve_cookie(server, owner, future, data);
    }

    pub fn close_cookies(&mut self, server: &mut dyn Server, id: u128) {
        if let Some(pending) = self.bindings.cookies.0.remove(&id) {
            for (owner, future) in pending.into_values().flatten() {
                self.resolve_cookie(server, owner, future, None);
            }
        }
    }

    fn resolve_cookie(
        &mut self,
        server: &mut dyn Server,
        owner: usize,
        future: Value,
        data: Option<Vec<u8>>,
    ) {
        if owner == usize::MAX {
            return;
        }
        self.attempt(Some(server), owner, "cookie response", |exec| {
            let result = match data {
                Some(bytes) => exec.allocate("[B", Data::Bytes(bytes))?,
                None => Value::Null,
            };
            exec.finish_future(future, result, Value::Null)
        });
    }
}

impl Execution<'_> {
    pub(super) fn smp_player(
        &mut self,
        m: Member<'_>,
        player: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::Null;
        let first = || arg(args, 0);
        let offline = || Fault::new("java/lang/IllegalStateException", "player is not connected");
        let id = self.id(player)?;
        Ok(Some(match m.name {
            "transfer" => {
                let host = self.text(first()?)?;
                let port = arg(args, 1)?.int()?;
                if host.is_empty() || !(1..=65535).contains(&port) {
                    return Err(illegal("invalid transfer address"));
                }
                if !self.server()?.player_transfer(id, host, port) {
                    return Err(offline());
                }
                Null
            }
            "storeCookie" => {
                let data = self.bytes(arg(args, 1)?)?;
                if data.len() > 5120 {
                    return Err(illegal("cookie exceeds 5120 bytes"));
                }
                if !self.server()?.player_cookie(id, self.text(first()?)?, Some(data)) {
                    return Err(offline());
                }
                Null
            }
            "retrieveCookie" => {
                let key = self.text(first()?)?.to_owned();
                let future = self.future()?;
                if !self.server()?.player_cookie(id, &key, None) {
                    return Err(offline());
                }
                self.vm
                    .bindings
                    .cookies
                    .0
                    .entry(id)
                    .or_default()
                    .entry(key)
                    .or_default()
                    .push_back((self.owner, future));
                future
            }
            "getSpectatorTarget" => match self.server()?.spectator_target(id) {
                None => Null,
                Some(uuid) => self.entity_value(uuid)?,
            },
            "setSpectatorTarget" => {
                let target = match first()? {
                    Null => None,
                    value => Some(self.id(value)?),
                };
                if !self.server_mut()?.set_spectator_target(id, target) {
                    return Err(Fault::new(
                        "java/lang/IllegalStateException",
                        "invalid spectator or target",
                    ));
                }
                Null
            }
            "openSign" => {
                let sign = first()?;
                let world = self.level_index(self.field(sign, "world"))?;
                let pos = self.position_from(&[sign])?;
                let front = args.get(1).is_none_or(|&v| self.text(v).ok() != Some("BACK"));
                if !self.server_mut()?.open_sign(id, world, pos, front) {
                    return Err(illegal("sign is not placed in player's world"));
                }
                let editor = self.uuid(id)?;
                self.put(sign, "editor", editor)?;
                Null
            }
            "sendSignChange" => {
                let loc = self.location(first()?)?;
                let input = arg(args, 1)?;
                let lines = if input == Null {
                    vec![Null; 4]
                } else {
                    self.iterable_items(input)?
                };
                if lines.len() < 4 {
                    return Err(illegal("sign needs four lines"));
                }
                let messages = lines
                    .into_iter()
                    .take(4)
                    .map(|v| {
                        if v == Null {
                            Ok(Tag::String(String::new()))
                        } else {
                            self.message(v).map(|m| crate::message_tag(&m))
                        }
                    })
                    .collect::<Result<_>>()?;
                let color = args
                    .get(2)
                    .map(|&v| self.text(v))
                    .transpose()?
                    .unwrap_or("black")
                    .to_ascii_lowercase();
                let glow = args.get(3).is_some_and(|v| v.truth());
                let mut front = Compound::new();
                front.insert("messages".into(), Tag::List(messages));
                front.insert("color".into(), Tag::String(color));
                front.insert("has_glowing_text".into(), Tag::Byte(glow as i8));
                let mut data = Compound::new();
                data.insert("front_text".into(), Tag::Compound(front));
                self.server()?.send_sign(id, loc, &data);
                Null
            }
            _ => return Ok(None),
        }))
    }
}
