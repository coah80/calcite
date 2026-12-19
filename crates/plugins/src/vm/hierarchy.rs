use super::Member;
use crate::api::JAVA_PLUGIN;
use crate::java::loaders::{PLUGIN_LOADER, URL_LOADER};

const SERIALIZABLE: &str = "java/io/Serializable";
const COMPARABLE: &str = "java/lang/Comparable";
const CLOSEABLE: &str = "java/io/Closeable";
const SECURE_LOADER: &str = "java/security/SecureClassLoader";
const PLUGIN_BASE: &str = "org/bukkit/plugin/PluginBase";
const DATA_BUILDER: &str = "io/papermc/paper/datacomponent/DataComponentBuilder";
const DATA_ITEMS: &str = "io/papermc/paper/datacomponent/item/";

pub(super) fn supertypes(name: &str) -> &'static [&'static str] {
    match name {
        "java/lang/Boolean" | "java/lang/Character" => &[SERIALIZABLE, COMPARABLE],
        "java/lang/Byte" | "java/lang/Short" | "java/lang/Integer" | "java/lang/Long" | "java/lang/Float"
        | "java/lang/Double" => &["java/lang/Number", COMPARABLE],
        "java/lang/Number" => &[SERIALIZABLE],
        "java/nio/file/FileSystem" => &[CLOSEABLE],
        CLOSEABLE => &["java/lang/AutoCloseable"],
        "org/bukkit/command/TabExecutor" => &["org/bukkit/command/CommandExecutor", "org/bukkit/command/TabCompleter"],
        PLUGIN_LOADER => &[URL_LOADER],
        URL_LOADER => &[SECURE_LOADER, CLOSEABLE],
        SECURE_LOADER => &["java/lang/ClassLoader"],
        "org/bukkit/scheduler/BukkitRunnable" => &["java/lang/Runnable"],
        "net/kyori/adventure/text/event/HoverEvent" => &[
            "net/kyori/adventure/text/event/HoverEventSource",
            "net/kyori/adventure/text/format/StyleBuilderApplicable",
            "net/kyori/examination/Examinable",
        ],
        "net/minecraft/core/Registry" => &["net/minecraft/core/MappedRegistry", "net/minecraft/core/WritableRegistry"],
        _ if component_builder(name) => &[DATA_BUILDER],
        _ => &[],
    }
}

fn component_builder(name: &str) -> bool {
    name.strip_prefix(DATA_ITEMS).and_then(|rest| rest.strip_suffix("$Builder")).is_some_and(|owner| !owner.contains(['/', '$']))
}

pub(super) fn platform_declares(class: &str, member: Member<'_>) -> bool {
    matches!(class, JAVA_PLUGIN | PLUGIN_BASE)
        && crate::java::catalog_methods(JAVA_PLUGIN).iter().any(|(name, desc, _)| *name == member.name && desc == member.descriptor)
}
