use std::fmt::Write;

use calcite_java_core::uuid::name_uuid_from_bytes;

use super::adventure::{PACK_INFO, PACK_REQUEST};
use super::enums;
use crate::java::arg;
use crate::vm::{Execution, Fault, Member, Result, Value};
use crate::{Message, Plugins, Sender, Server};

pub(super) const EVENT: &str = "org/bukkit/event/player/PlayerResourcePackStatusEvent";
pub(super) const SERVER_PACK: &str = "org/bukkit/packs/ResourcePack";
pub(super) const CALLBACK: &str = "net/kyori/adventure/resource/ResourcePackCallback";
pub(super) const INFO_LIKE: &str = "net/kyori/adventure/resource/ResourcePackInfoLike";
pub(super) const REQUEST_LIKE: &str = "net/kyori/adventure/resource/ResourcePackRequestLike";
const STATUS: &str = "org/bukkit/event/player/PlayerResourcePackStatusEvent$Status";
const ADVENTURE_STATUS: &str = "net/kyori/adventure/resource/ResourcePackStatus";
const CALLBACK_DESC: &str = concat!(
    "(Ljava/util/UUID;Lnet/kyori/adventure/resource/ResourcePackStatus;",
    "Lnet/kyori/adventure/audience/Audience;)V"
);

pub(super) fn applies(m: Member<'_>, ty: &str) -> bool {
    matches!(ty, EVENT | SERVER_PACK)
        || m.class == CALLBACK
        || matches!(
            m.name,
            "getResourcePack"
                | "getServerResourcePack"
                | "getResourcePackHash"
                | "getResourcePackPrompt"
                | "isResourcePackRequired"
                | "hasResourcePack"
                | "getResourcePackStatus"
                | "setResourcePack"
                | "addResourcePack"
                | "sendResourcePacks"
                | "removeResourcePack"
                | "removeResourcePacks"
                | "clearResourcePacks"
        )
}

impl Plugins {
    pub fn resource_pack_status(
        &mut self,
        server: &mut dyn Server,
        player: u128,
        id: u128,
        action: i32,
    ) {
        let hash = if self.listens(EVENT) {
            server
                .player_resource_pack_status(player)
                .and_then(|(_, hash)| hash)
        } else {
            None
        };
        let key = (player, id);
        let callback = if matches!(action, 3 | 4) {
            self.bindings.pack_callbacks.get(&key).copied()
        } else {
            self.bindings.pack_callbacks.remove(&key)
        };
        if let Some((owner, callback)) = callback {
            self.attempt(Some(server), owner, "resource pack callback", |exec| {
                let name = enums::variants(STATUS)
                    .and_then(|names| names.get(action as usize))
                    .ok_or_else(|| Fault::invalid("invalid resource pack status"))?;
                let status = exec.enum_value(ADVENTURE_STATUS, name)?;
                let uuid = exec.uuid(id)?;
                let audience = exec.sender(Sender::Player(player))?;
                exec.virtual_call(
                    callback,
                    "packEventReceived",
                    CALLBACK_DESC,
                    &[uuid, status, audience],
                )
            });
        }
        self.event(server, EVENT, |exec, event| {
            let sender = exec.sender(Sender::Player(player))?;
            let uuid = exec.uuid(id)?;
            let status = exec.enum_at(STATUS, action)?;
            exec.put(event, "player", sender)?;
            exec.put(event, "id", uuid)?;
            exec.put(event, "status", status)?;
            if let Some(hash) = hash {
                let hash = exec.string(hash)?;
                exec.put(event, "hash", hash)?;
            }
            exec.fire(event)
        });
    }
}

struct Pack {
    id: u128,
    url: String,
    hash: String,
}

impl Pack {
    fn new(id: u128, url: &str, hash: String) -> Result<Self> {
        if url.encode_utf16().count() > 32767 || hash.encode_utf16().count() > 40 {
            return Err(Fault::new(
                "java/lang/IllegalArgumentException",
                "Resource pack URL or hash too long",
            ));
        }
        Ok(Self {
            id,
            url: url.to_owned(),
            hash,
        })
    }
}

impl Execution<'_> {
    pub(super) fn resource_pack_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
        server: bool,
    ) -> Result<Option<Value>> {
        use Value::Null;
        match self.vm.heap.class(this).ok() {
            Some(EVENT) => {
                return Ok(match m.name {
                    "getID" | "getUniqueId" => Some(self.field(this, "id")),
                    "getStatus" => Some(self.field(this, "status")),
                    "getPlayer" => Some(self.field(this, "player")),
                    "getHash" => Some(self.field(this, "hash")),
                    _ => None,
                });
            }
            Some(SERVER_PACK) => {
                return Ok(match m.name {
                    "getId" | "getUrl" | "getHash" | "getPrompt" | "isRequired" => {
                        Some(self.field(this, m.name))
                    }
                    _ => None,
                });
            }
            _ => {}
        }
        let result = match m.name {
            "noOp" if m.class == CALLBACK => self.named(CALLBACK, "noOp")?,
            "packEventReceived" if m.class == CALLBACK => Null,
            "getResourcePack"
            | "getServerResourcePack"
            | "getResourcePackHash"
            | "getResourcePackPrompt"
            | "isResourcePackRequired"
                if server =>
            {
                self.configured_pack(m.name)?
            }
            "getResourcePackStatus" | "hasResourcePack" | "getResourcePackHash" => {
                let Some(Sender::Player(player)) = self.as_sender(this) else {
                    return Ok(None);
                };
                let latest = self.server()?.player_resource_pack_status(player);
                match (m.name, latest) {
                    ("hasResourcePack", status) => matches!(status, Some((0, _))).into(),
                    ("getResourcePackStatus", Some((action, _))) => self.enum_at(STATUS, action)?,
                    ("getResourcePackHash", Some((_, Some(hash)))) => self.string(hash)?,
                    _ => Null,
                }
            }
            "setResourcePack" | "addResourcePack" => {
                let Some(Sender::Player(player)) = self.as_sender(this) else {
                    return Ok(None);
                };
                self.bukkit_pack(player, m, args)?;
                Null
            }
            "sendResourcePacks"
            | "removeResourcePack"
            | "removeResourcePacks"
            | "clearResourcePacks" => {
                let Some(recipients) = self.audience_members(this, server)? else {
                    return Ok(None);
                };
                let players = recipients.into_iter().filter_map(|sender| match sender {
                    Sender::Player(id) => Some(id),
                    _ => None,
                });
                if m.name == "sendResourcePacks" {
                    self.audience_packs(players, args)?;
                } else if args.is_empty() {
                    for player in players {
                        self.pop_pack(player, None)?;
                    }
                } else {
                    let ids = self.removed_pack_ids(m, args)?;
                    for player in players {
                        self.charge(ids.len())?;
                        for &id in &ids {
                            self.pop_pack(player, Some(id))?;
                        }
                    }
                }
                Null
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    fn configured_pack(&mut self, name: &str) -> Result<Value> {
        let pack = self.server()?.server_resource_pack();
        if name == "getServerResourcePack" && pack.is_none() {
            return Ok(Value::Null);
        }
        let (id, url, hash, required, prompt) = pack.unwrap_or_default();
        match name {
            "getResourcePack" => self.string(url),
            "getResourcePackHash" => self.string(hash.to_ascii_uppercase()),
            "getResourcePackPrompt" => self.string(prompt.unwrap_or_default()),
            "isResourcePackRequired" => Ok(required.into()),
            _ => {
                let value = self.new_object(SERVER_PACK)?;
                let uuid = self.uuid(id)?;
                let url = self.string(url)?;
                self.put(value, "getId", uuid)?;
                self.put(value, "getUrl", url)?;
                self.put(value, "isRequired", required.into())?;
                if !hash.is_empty() {
                    let hash = self.string(hash)?;
                    self.put(value, "getHash", hash)?;
                }
                if let Some(prompt) = prompt {
                    let prompt = self.string(prompt)?;
                    self.put(value, "getPrompt", prompt)?;
                }
                Ok(value)
            }
        }
    }

    fn bukkit_pack(&mut self, player: u128, m: Member<'_>, args: &[Value]) -> Result<()> {
        let explicit = m.descriptor.starts_with("(Ljava/util/UUID;");
        let offset = usize::from(explicit);
        let url = self.text(arg(args, offset)?)?;
        let id = if explicit {
            self.id(arg(args, 0)?)?
        } else {
            name_uuid_from_bytes(url.as_bytes())
        };
        let hash = match args.get(offset + 1).copied().unwrap_or_default() {
            Value::Null => String::new(),
            value if m.descriptor.contains("[B") => {
                let bytes = self.bytes(value)?;
                if bytes.len() != 20 {
                    return Err(Fault::new(
                        "java/lang/IllegalArgumentException",
                        "Resource pack hash must be 20 bytes",
                    ));
                }
                let mut hash = String::with_capacity(40);
                for byte in bytes {
                    write!(hash, "{byte:02x}").unwrap();
                }
                hash
            }
            value => self.text(value)?.to_owned(),
        };
        let pack = Pack::new(id, url, hash)?;
        let mut required = false;
        let mut prompt = None;
        for &value in args.iter().skip(offset + 2) {
            match value {
                Value::Int(_) => required = value.truth(),
                Value::Null => {}
                _ => prompt = Some(self.message(value)?),
            }
        }
        if m.name == "setResourcePack" {
            self.pop_pack(player, None)?;
        }
        self.push_pack(player, &pack, required, prompt.as_ref(), Value::Null)
    }

    fn pop_pack(&mut self, player: u128, id: Option<u128>) -> Result<()> {
        self.server_mut()?.remove_resource_pack(player, id);
        if let Some(id) = id {
            self.vm.bindings.pack_callbacks.remove(&(player, id));
        } else {
            self.vm
                .bindings
                .pack_callbacks
                .retain(|&(target, _), _| target != player);
        }
        Ok(())
    }

    fn push_pack(
        &mut self,
        player: u128,
        pack: &Pack,
        required: bool,
        prompt: Option<&Message>,
        callback: Value,
    ) -> Result<()> {
        self.server_mut()?
            .send_resource_pack(player, pack.id, &pack.url, &pack.hash, required, prompt);
        let key = (player, pack.id);
        if callback == Value::Null {
            self.vm.bindings.pack_callbacks.remove(&key);
        } else {
            self.vm
                .bindings
                .pack_callbacks
                .insert(key, (self.owner, callback));
        }
        Ok(())
    }

    fn pack_request(&mut self, input: Value) -> Result<Value> {
        if self.vm.heap.class(input)? == PACK_REQUEST {
            return Ok(input);
        }
        self.virtual_call(
            input,
            "asResourcePackRequest",
            "()Lnet/kyori/adventure/resource/ResourcePackRequest;",
            &[],
        )
    }

    fn pack_arguments(&mut self, args: &[Value]) -> Result<Vec<Value>> {
        match args {
            [iterable] => self.iterable_items(*iterable),
            [first, rest] => {
                let rest = self.vm.heap.values(*rest)?;
                let mut values = Vec::with_capacity(rest.len() + 1);
                values.push(*first);
                values.extend_from_slice(&rest);
                Ok(values)
            }
            _ => Err(Fault::invalid("expected resource packs")),
        }
    }

    pub(super) fn pack_values(&mut self, args: &[Value]) -> Result<Vec<Value>> {
        let mut values = self.pack_arguments(args)?;
        for value in &mut values {
            if self.vm.heap.class(*value)? != PACK_INFO {
                *value = self.virtual_call(
                    *value,
                    "asResourcePackInfo",
                    "()Lnet/kyori/adventure/resource/ResourcePackInfo;",
                    &[],
                )?;
            }
        }
        Ok(values)
    }

    fn removed_pack_ids(&mut self, m: Member<'_>, args: &[Value]) -> Result<Vec<u128>> {
        if m.name == "removeResourcePack" {
            return Ok(vec![self.id(arg(args, 0)?)?]);
        }
        let values = if m.descriptor.contains("/ResourcePackRequest") {
            let request = self.pack_request(arg(args, 0)?)?;
            self.iterable_items(self.field(request, "packs"))?
        } else if m.descriptor.contains("/ResourcePackInfo") {
            self.pack_values(args)?
        } else {
            return self
                .pack_arguments(args)?
                .into_iter()
                .map(|value| self.id(value))
                .collect();
        };
        values
            .into_iter()
            .map(|value| self.id(self.field(value, "id")))
            .collect()
    }

    fn audience_packs(
        &mut self,
        players: impl Iterator<Item = u128>,
        args: &[Value],
    ) -> Result<()> {
        let (infos, replace, required, prompt, callback) = if let [input] = args {
            let request = self.pack_request(*input)?;
            let infos = self.iterable_items(self.field(request, "packs"))?;
            let prompt = self.field(request, "prompt");
            let prompt = (prompt != Value::Null)
                .then(|| self.message(prompt))
                .transpose()?;
            (
                infos,
                self.field(request, "replace").truth(),
                self.field(request, "required").truth(),
                prompt,
                self.field(request, "callback"),
            )
        } else {
            (self.pack_values(args)?, false, false, None, Value::Null)
        };
        let mut packs = Vec::with_capacity(infos.len());
        for info in infos {
            let id = self.id(self.field(info, "id"))?;
            let url = self.text(self.field(info, "uri"))?;
            let hash = self.text(self.field(info, "hash"))?;
            packs.push(Pack::new(id, url, hash.to_owned())?);
        }
        for player in players {
            self.charge(packs.len() + 1)?;
            if replace {
                self.pop_pack(player, None)?;
            }
            for pack in &packs {
                self.push_pack(player, pack, required, prompt.as_ref(), callback)?;
            }
        }
        Ok(())
    }
}
