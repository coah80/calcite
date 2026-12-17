use crate::Message;
use crate::vm::{Execution, Member, Result, Value};
use serde_json::json;

pub(super) const PAPER:&str="com/destroystokyo/paper/PaperConfig";
pub(super) const SPIGOT:&str="org/spigotmc/SpigotConfig";
pub(super) const EXTENSIONS:&str="org/bukkit/Server$Spigot";

impl Execution<'_> {
    pub(super) fn legacy_configuration(&mut self, class:&str) -> Result<Value> {
        let extensions=self.named(EXTENSIONS,"server")?;
        let config=self.field(extensions,class);
        if config!=Value::Null {return Ok(config);}
        let settings=self.server()?.settings();
        let data=match class{
            PAPER=>json!({
                "settings":{"velocity-support":{"enabled":false,"online-mode":self.server()?.online_mode()}},
                "world-settings":{"default":{"keep-spawn-loaded":false}}
            }),
            SPIGOT=>json!({
                "settings":{"bungeecord":false},
                "world-settings":{"default":{"view-distance":settings.view_distance,"simulation-distance":settings.simulation_distance}}
            }),
            _=>json!({"settings":{"allow-end":true,"connection-throttle":0,"shutdown-message":"Server closed"}}),
        };
        let config=self.configuration_map(data)?;
        self.put(extensions,class,config)?;
        Ok(config)
    }

    pub(super) fn settings_api(&mut self,m:Member<'_>)->Result<Option<Value>>{
        use Value::Int;
        let value = match m.name {
            "spigot"=>self.named(EXTENSIONS,"server")?,
            "getPaperConfig" if m.class==EXTENSIONS=>self.legacy_configuration(PAPER)?,
            "getSpigotConfig" if m.class==EXTENSIONS=>self.legacy_configuration(SPIGOT)?,
            "getBukkitConfig" if m.class==EXTENSIONS=>self.legacy_configuration(super::BUKKIT)?,
            "getViewDistance"=>Int(self.server()?.settings().view_distance),
            "getSimulationDistance"=>Int(self.server()?.settings().simulation_distance),
            "getIdleTimeout"=>Int(self.server()?.settings().idle_timeout),
            "getAllowFlight"=>self.server()?.settings().allow_flight.into(),
            "getGenerateStructures"=>self.server()?.settings().generate_structures.into(),
            "isHardcore"=>self.server()?.settings().hardcore.into(),
            "hasWhitelist"=>self.server()?.settings().allowlist.into(),
            "isWhitelistEnforced"=>self.server()?.settings().enforce_allowlist.into(),
            "isEnforcingSecureProfiles"=>self.server()?.settings().enforce_secure_profile.into(),
            "getPort"=>Int(self.server()?.settings().port),
            "getIp"=>self.string(self.server()?.settings().host.to_owned())?,
            "getConnectionThrottle"=>Value::Long(0),
            "getServerName"=>self.string("Calcite")?,
            "getMotd"=>self.string(self.server()?.settings().motd.to_owned())?,
            "motd" if m.descriptor.starts_with("()")=>self.component(Message::legacy(self.server()?.settings().motd,'§'))?,
            "getCompressionThreshold"=>Int(self.server()?.settings().compression_threshold),
            _=>return Ok(None),
        };
        Ok(Some(value))
    }
}
