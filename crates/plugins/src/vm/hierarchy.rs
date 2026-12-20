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
const ABSTRACT_COLLECTION: &str = "java/util/AbstractCollection";
const ABSTRACT_LIST: &str = "java/util/AbstractList";
const ABSTRACT_SET: &str = "java/util/AbstractSet";
const ABSTRACT_MAP: &str = "java/util/AbstractMap";
const OPEN_OPTION: &str = "java/nio/file/OpenOption";
const COPY_OPTION: &str = "java/nio/file/CopyOption";

pub(super) fn supertypes(name: &str) -> &'static [&'static str] {
    match name {
        "java/lang/Boolean" | "java/lang/Character" => &[SERIALIZABLE, COMPARABLE],
        "java/lang/Byte" | "java/lang/Short" | "java/lang/Integer" | "java/lang/Long" | "java/lang/Float"
        | "java/lang/Double" => &["java/lang/Number", COMPARABLE],
        "java/lang/Number" => &[SERIALIZABLE],
        "java/nio/file/FileSystem" | "java/nio/channels/Selector" => &[CLOSEABLE],
        "java/nio/channels/spi/AbstractSelector" => &["java/nio/channels/Selector"],
        "java/nio/file/SimpleFileVisitor" => &["java/nio/file/FileVisitor"],
        "com/google/gson/JsonSyntaxException" | "com/google/gson/JsonIOException" => &["com/google/gson/JsonParseException"],
        "com/google/gson/JsonParseException" => &["java/lang/RuntimeException"],
        "com/google/gson/stream/MalformedJsonException" => &["java/io/IOException"],
        "java/util/ArrayList" | "java/util/Vector" | "java/util/AbstractSequentialList" => &[ABSTRACT_LIST],
        "java/util/Stack" => &["java/util/Vector"],
        "java/util/LinkedList" => &["java/util/AbstractSequentialList"],
        "java/util/LinkedHashSet" => &["java/util/HashSet"],
        "java/util/LinkedHashMap" => &["java/util/HashMap"],
        ABSTRACT_LIST => &[ABSTRACT_COLLECTION, "java/util/List"],
        "java/util/HashSet" | "java/util/TreeSet" | "java/util/EnumSet" | "java/util/concurrent/ConcurrentSkipListSet"
        | "java/util/concurrent/CopyOnWriteArraySet" => &[ABSTRACT_SET],
        ABSTRACT_SET => &[ABSTRACT_COLLECTION, "java/util/Set"],
        "java/util/ArrayDeque" | "java/util/concurrent/ConcurrentLinkedDeque" => &[ABSTRACT_COLLECTION],
        "java/util/PriorityQueue" | "java/util/concurrent/ConcurrentLinkedQueue" => &["java/util/AbstractQueue"],
        "java/util/AbstractQueue" => &[ABSTRACT_COLLECTION, "java/util/Queue"],
        ABSTRACT_COLLECTION => &["java/util/Collection"],
        "java/util/Collection" => &["java/lang/Iterable"],
        "java/util/HashMap" | "java/util/TreeMap" | "java/util/IdentityHashMap" | "java/util/WeakHashMap" | "java/util/EnumMap"
        | "java/util/concurrent/ConcurrentHashMap" | "java/util/concurrent/ConcurrentSkipListMap" => &[ABSTRACT_MAP],
        ABSTRACT_MAP => &["java/util/Map"],
        "java/nio/file/StandardOpenOption" => &[OPEN_OPTION],
        "java/nio/file/LinkOption" => &[OPEN_OPTION, COPY_OPTION],
        "java/nio/file/StandardCopyOption" => &[COPY_OPTION],
        CLOSEABLE => &["java/lang/AutoCloseable"],
        "java/lang/ThreadGroup" => &["java/lang/Thread$UncaughtExceptionHandler"],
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
        "java/io/LineNumberReader" => &["java/io/BufferedReader"],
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
