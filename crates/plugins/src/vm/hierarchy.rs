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
const FILTER_INPUT: &str = "java/io/FilterInputStream";
const FILTER_OUTPUT: &str = "java/io/FilterOutputStream";
const COMPONENT: &str = "net/kyori/adventure/text/Component";
const HOVER_SOURCE: &str = "net/kyori/adventure/text/event/HoverEventSource";
const EXAMINABLE: &str = "net/kyori/examination/Examinable";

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
        "java/util/zip/ZipInputStream" | "java/util/zip/GZIPInputStream" => &["java/util/zip/InflaterInputStream"],
        "java/util/zip/InflaterInputStream" | "java/util/zip/CheckedInputStream" | "java/security/DigestInputStream"
        | "javax/crypto/CipherInputStream" => &[FILTER_INPUT],
        "java/util/zip/ZipOutputStream" | "java/util/zip/GZIPOutputStream" => &["java/util/zip/DeflaterOutputStream"],
        "java/util/zip/DeflaterOutputStream" | "java/util/zip/CheckedOutputStream" | "java/security/DigestOutputStream"
        | "javax/crypto/CipherOutputStream" => &[FILTER_OUTPUT],
        FILTER_INPUT => &["java/io/InputStream"],
        FILTER_OUTPUT => &["java/io/OutputStream"],
        "java/io/InputStream" | "java/io/OutputStream" => &[CLOSEABLE],
        "io/papermc/paper/threadedregions/scheduler/FoliaGlobalRegionScheduler" => {
            &["io/papermc/paper/threadedregions/scheduler/GlobalRegionScheduler"]
        }
        "net/kyori/adventure/text/event/HoverEvent" => &[
            HOVER_SOURCE,
            "net/kyori/adventure/text/format/StyleBuilderApplicable",
            EXAMINABLE,
        ],
        COMPONENT => &[
            "net/kyori/adventure/text/ComponentLike",
            "net/kyori/adventure/text/ComponentBuilderApplicable",
            HOVER_SOURCE,
            EXAMINABLE,
        ],
        _ if adventure_component(name) => &[COMPONENT],
        _ if crate::java::loaders::classgraph(name) && name.ends_with("/ScanResult") => &[CLOSEABLE],
        "net/minecraft/core/Registry" => &["net/minecraft/core/MappedRegistry", "net/minecraft/core/WritableRegistry"],
        _ if component_builder(name) => &[DATA_BUILDER],
        _ => &[],
    }
}

fn adventure_component(name: &str) -> bool {
    name.strip_prefix("net/kyori/adventure/text/")
        .is_some_and(|rest| rest != "Component" && rest.ends_with("Component") && !rest.contains(['/', '$']))
}

fn component_builder(name: &str) -> bool {
    name.strip_prefix(DATA_ITEMS).and_then(|rest| rest.strip_suffix("$Builder")).is_some_and(|owner| !owner.contains(['/', '$']))
}

pub(super) fn platform_declares(class: &str, member: Member<'_>) -> bool {
    matches!(class, JAVA_PLUGIN | PLUGIN_BASE)
        && crate::java::catalog_methods(JAVA_PLUGIN).iter().any(|(name, desc, _)| *name == member.name && desc == member.descriptor)
}
