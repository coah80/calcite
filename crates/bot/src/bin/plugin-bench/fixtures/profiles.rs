use super::class::{Build, Class};
use ristretto_classfile::attributes::Instruction::*;
use std::path::Path;

const SNEAK: &str = "org/bukkit/event/player/PlayerToggleSneakEvent";
const PLAYER: &str = "org/bukkit/entity/Player";
const PROFILE: &str = "com/destroystokyo/paper/profile/PlayerProfile";
const PROPERTY: &str = "com/destroystokyo/paper/profile/ProfileProperty";
const TEXTURE: &str = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvYzEwNTkxZTY5MDllNmEyODFiMzcxODM2ZTQ2MmQ2N2EyYzc4ZmEwOTUyZTkxMGYzMmI0MWEyNmM0OGMxNzU3YyJ9fX0=";

pub fn run(dir: &Path) -> Build<()> {
    let mut class = Class::listener("example/Profiles")?;
    class.handler(SNEAK, |b| {
        b.op(Aload_1);
        b.invoke(SNEAK, "getPlayer", &format!("()L{PLAYER};"))?;
        b.op(Dup);
        b.interface(PLAYER, "getPlayerProfile", &format!("()L{PROFILE};"), 1)?;
        b.op(Dup);
        b.new_object(PROPERTY)?;
        b.text("textures")?;
        b.text(TEXTURE)?;
        b.init(PROPERTY, "(Ljava/lang/String;Ljava/lang/String;)V")?;
        b.interface(PROFILE, "setProperty", &format!("(L{PROPERTY};)V"), 2)?;
        b.interface(PLAYER, "setPlayerProfile", &format!("(L{PROFILE};)V"), 2)
    })?;
    let jar = class.jar(
        dir,
        "plugin.yml",
        "name: Profiles\nmain: example.Profiles\nversion: '1'\napi-version: '1.21'\n",
    )?;
    let hash = super::super::player::texture_hash(TEXTURE);
    super::super::play(
        &[jar],
        &[],
        &[
            "join Sam",
            "join Alex",
            "expect Alex entity added minecraft:player f532bcd77c7f3a67b5404530d9614222",
            "Sam sneak",
            "expect Alex entity removed minecraft:player f532bcd77c7f3a67b5404530d9614222",
            "expect Alex tab removed f532bcd77c7f3a67b5404530d9614222",
            &format!("expect Alex textures Sam {hash}"),
            &format!("expect Sam textures Sam {hash}"),
            "expect Alex tab added Sam f532bcd77c7f3a67b5404530d9614222",
            "expect Alex entity added minecraft:player f532bcd77c7f3a67b5404530d9614222",
            "quit Sam",
            "quit Alex",
        ],
    )?;
    println!("fixture\tprofiles\tpass");
    Ok(())
}
