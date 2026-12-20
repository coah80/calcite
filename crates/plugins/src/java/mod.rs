mod asm;
mod beans;
mod cloudburst;
mod collections;
pub(crate) mod netty;
pub(crate) mod sql;
pub(crate) use sql::Databases;
mod maven;
pub(crate) mod vectors;
mod relocate;
mod variables;
pub(crate) mod random;
mod random_access;
mod signature;
mod cipher;
mod bundles;
mod geometry;
mod logging;
mod locale;
mod guava;
pub(crate) use guava::{case_format,guava_class};
mod bits;
mod binary;
pub(crate) mod object_stream;
mod base64;
mod uri;
mod network;
pub(crate) use network::{Network, datagram, signaling};
mod concurrent;
pub(crate) use concurrent::ENTITY_COUNTER;
mod scoped;
mod futures;
mod locks;
mod gson;
mod data;
mod typed;
mod types;
mod functions;
mod format;
mod streams;
mod service_loader;
mod pairs;
pub(crate) mod loaders;
mod jars;
mod charset;
pub(crate) mod io;
mod image_io;
pub(crate) mod numbers;
mod number_format;
mod members;
pub(crate) use members::catalog::methods as catalog_methods;
mod tick_data;
pub(crate) use members::PRIMITIVES;
mod handles;
mod method_types;
mod strings;
mod lang3;
mod time;
mod unicode_blocks;
mod properties;
mod reflection;
pub(crate) mod proxy;
mod annotations;
pub(crate) mod digest;
mod decimal;
pub(crate) use decimal::MODES as ROUNDING_MODES;
mod regex;
mod system_info;
mod xml;
mod timers;
mod script;
mod yaml;
mod configurate;
mod hocon;
mod nightconfig;
pub(crate) use yaml::parse_yaml;
mod management;

pub(crate) use regex::Patterns;

use std::time::{Instant,SystemTime, UNIX_EPOCH};
use std::sync::OnceLock;

pub(crate) fn monotonic_nanos()->i64{
    static CLOCK:OnceLock<Instant>=OnceLock::new();
    CLOCK.get_or_init(Instant::now).elapsed().as_nanos().min(i64::MAX as u128) as i64
}

use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use crate::Log;

const STRING: &str = "java/lang/String";

fn enum_constants(class:&str)->&'static [&'static str]{
    match class{
        kind if kind.ends_with("/RemovalCause")&&guava::caffeine(kind)=>guava::REMOVALS,
        time::CHRONO_FIELD=>time::FIELDS,
        logging::STANDARD=>logging::LEVELS,
        logging::SLF_LEVEL=>logging::SLF_LEVELS,
        "java/lang/System$Logger$Level"=>&["ALL","TRACE","DEBUG","INFO","WARNING","ERROR","OFF"],
        "java/util/stream/Collector$Characteristics"=>&["CONCURRENT","UNORDERED","IDENTITY_FINISH"],
        time::RESOLVER=>time::STYLES,
        time::SIGN=>&["NORMAL","ALWAYS","NEVER","NOT_NEGATIVE","EXCEEDS_PAD"],
        configurate::HEADER=>&["PRESERVE","PRESET","NONE"],
        "java/net/Proxy$Type"=>&["DIRECT","HTTP","SOCKS"],
        yaml::COMMENT=>&["BLANK_LINE","BLOCK","IN_LINE"],
        _=>&[]
    }
}

const BOOT_MODULES:&[&str]=&["java.base","java.logging","java.sql","java.desktop","java.xml","java.management","java.net.http","jdk.unsupported"];

fn core_language_class(class: &str) -> bool {
    matches!(class, STRING | "java/lang/StringBuilder" | "java/lang/StringBuffer" | "java/lang/CharSequence"
        | "java/lang/Object" | "java/lang/Character" | "java/lang/Math" | "java/lang/StrictMath")
}

fn direct_library_class(class: &str) -> bool {
    match class.strip_prefix("java/util/") {
        Some(ty) => ty!="stream/Collector$Characteristics" && !ty.starts_with("zip/") && !ty.starts_with("jar/") && !bundles::native(class)
            && !matches!(class, strings::TOKENIZER | service_loader::LOADER | service_loader::PROVIDER | service_loader::ITERATOR),
        None => core_language_class(class),
    }
}

pub(crate) fn native_class(class: &str) -> bool {
    if matches!(class, lang3::NUMBERS | lang3::LEGACY_NUMBERS | "org/apache/commons/lang/StringUtils"
        | "org/apache/commons/lang/Validate" | "org/apache/commons/lang3/Validate"
        | "java/security/AccessControlContext" | "java/security/AccessController"
        | "java/nio/file/SimpleFileVisitor" | "java/nio/file/FileVisitor" | "java/text/ParsePosition"
        | "com/google/gson/JsonParseException" | "com/google/gson/JsonIOException"
        | "com/google/gson/JsonSyntaxException" | "com/google/gson/stream/MalformedJsonException") {
        return true;
    }
    if matches!(class,"com/velocitypowered/proxy/protocol/packet/LegacyPlayerListItemPacket"
        |"com/velocitypowered/proxy/protocol/packet/UpsertPlayerInfoPacket"
        |"com/velocitypowered/proxy/protocol/packet/RemovePlayerInfoPacket"){return true;}
    if logging::native(class)||matches!(class,jars::JAR_OUTPUT|"java/lang/ProcessBuilder"|"java/lang/System$Logger$Level"|"java/net/http/HttpResponse$BodySubscribers"|"java/net/http/HttpResponse$BodySubscriber"|"javax/sound/sampled/AudioFormat"|"javax/sound/sampled/AudioFormat$Encoding"|"java/awt/Color"){return true;}
    if matches!(class,time::SIGN|configurate::HEADER|time::RESOLVER|time::TIME|time::MONTH_DAY|logging::LOG_LEVEL|logging::LOG_CONTEXT|"org/apache/logging/log4j/spi/LoggerContext"|"java/lang/ModuleLayer"|"java/lang/module/ModuleDescriptor$Version"|"java/lang/Runtime$Version"|handles::ELEMENT|"java/net/Authenticator"|"java/security/Provider"|"java/net/Proxy$Type"|"java/util/concurrent/atomic/DoubleAdder"|"kotlin/jdk7/AutoCloseableKt"){return true;}
    if matches!(class,"java/lang/Module"|members::RECORD_COMPONENT|"java/net/ProxySelector"|"java/util/Vector"|"java/util/EventObject"|"java/util/IntSummaryStatistics"|"java/util/LongSummaryStatistics"|"java/util/Spliterators$AbstractSpliterator"|"kotlin/concurrent/ThreadsKt"|"java/time/temporal/ChronoField"|"java/time/temporal/TemporalAdjusters"|"java/util/DoubleSummaryStatistics"|"java/util/logging/LogManager"|"java/util/logging/FileHandler"|"java/nio/file/Path"|"java/nio/file/DirectoryStream"|"org/apache/commons/io/FileUtils"|"kotlin/jvm/internal/FunctionReferenceImpl"|"kotlin/Unit"){return true;}
    if matches!(class,data::OBJECT|data::ARRAY|data::PARSER|data::JSON_VALUE|"java/lang/RuntimePermission"|"java/security/BasicPermission"|"java/security/Permission"){return true;}
    if matches!(class,handles::SITE|handles::MUTABLE|handles::VOLATILE|handles::CONSTANT|handles::HANDLE|handles::TYPE|random_access::FILE|random_access::MAP_MODE|logging::CORE_LOGGER|logging::LOGGER_API|gson::UUID_ADAPTER|gson::ADAPTER|loaders::PAPER|loaders::PLUGIN_LOADER|loaders::SERVER_MAIN|jars::ATTRIBUTE_NAME|collections::KEY_VIEW|"java/lang/Package"|"java/util/concurrent/atomic/AtomicMarkableReference"|"java/util/concurrent/atomic/LongAccumulator"|"kotlin/jvm/internal/Intrinsics"|"org/apache/commons/io/FilenameUtils"|"org/apache/commons/lang/ArrayUtils"){return true;}
    if matches!(class,gson::LINKED_TREE_MAP|lang3::ENUM_UTILS|lang3::EXCEPTION_UTILS|time::PERIOD|"java/security/Permissions"|"java/security/PermissionCollection"
        |"java/security/ProtectionDomain"|"java/security/CodeSource"|"org/bukkit/craftbukkit/scoreboard/CraftCriteria"){return true;}
    if matches!(class,logging::SLF_LEVEL|"java/util/stream/Collector$Characteristics"|"java/util/Collections$UnmodifiableCollection"
        |"java/security/KeyFactorySpi"){return true;}
    if loaders::classgraph(class){return true;}
    if tick_data::native(class){return true;}
    if timers::native(class)||script::native(class)||asm::native(class)||beans::native(class){return true;}
    if class.strip_prefix("java/util/function/").and_then(functions::abstract_method).is_some(){return true;}
    if system_info::native(class)||xml::native(class)||object_stream::native(class)||concurrent::builder(class)||matches!(class,unicode_blocks::SCRIPT|unicode_blocks::CLASS|number_format::COMPACT|"java/text/NumberFormat$Style"|"java/text/NumberFormat"|"java/text/DecimalFormat"|"java/text/DecimalFormatSymbols"){return true;}
    if class==io::matcher::MATCHER||class==loaders::URL_PATH||locks::native(class)||matches!(class,random::SPLIT|random::RANDOM|"java/util/Random"|"java/util/random/RandomGenerator"|"java/util/zip/InflaterInputStream"|io::zlib::INFLATER|io::zlib::DEFLATER|"java/util/zip/GZIPInputStream"|io::compression::GZIP|io::compression::DEFLATE)||netty::native(class)||collections::fastutil(class).is_some()||sql::native(class)||class=="java/lang/annotation/Annotation"||annotations::native(class)||class==strings::TOKENIZER||vectors::native(class)||maven::native(class)||class==maven::version::COMPARABLE||binary::element(class).is_some(){return true;}
    matches!(class,locale::LOCALE|locale::BUILDER)||bundles::native(class)||geometry::native(class)||yaml::native(class)||nightconfig::native(class)||configurate::native(class)||image_io::native(class)||matches!(class, STRING | "java/lang/Object" | "java/lang/StringBuilder" | "java/lang/CharSequence"
        | "java/lang/Class" | "java/lang/ClassValue" | "java/lang/ClassLoader" | "java/lang/Thread" | "java/lang/ThreadLocal" | concurrent::FAST_LOCAL | scoped::KEY | scoped::CARRIER
        | "java/lang/System" | "java/lang/Runtime" | "java/lang/Enum" | "java/lang/Throwable"
        | "java/lang/Boolean" | "java/lang/Character" | "java/lang/Void" | "java/lang/Record"
        | proxy::PROXY | "java/lang/reflect/InvocationHandler" | "java/lang/reflect/Method" | "java/lang/reflect/Constructor" | "java/lang/reflect/Field"
        | "java/lang/invoke/MethodHandles" | handles::LOOKUP | variables::VARIABLE | variables::MEMORY | "jdk/internal/misc/Unsafe"|logging::STANDARD|logging::APPENDER|"java/net/NetworkInterface"|"org/apache/commons/io/IOUtils"| "java/lang/StackWalker" | "java/io/File"
        | "java/io/CharArrayWriter" | "java/io/CharArrayReader" | "java/io/InputStream" | "java/io/OutputStream" | "java/nio/ByteBuffer" | "java/nio/file/FileStore"
        | "java/util/Map" | "java/util/List" | "java/util/Set" | "java/util/UUID" | "java/util/Collection"
        | "java/util/ArrayList" | "java/util/HashMap" | "java/util/HashSet" | "java/util/Optional"
        | "java/util/concurrent/ConcurrentHashMap" | "java/util/concurrent/CompletableFuture"
        | "java/util/stream/ReferencePipeline" | "java/util/stream/Stream" | "java/util/regex/Pattern" | "java/util/regex/Matcher"
        | datagram::SOCKET | datagram::PACKET | network::socket::SOCKET | network::socket::FACTORY | network::socket::CONTEXT
        | network::cookies::MANAGER | network::cookies::STORE | network::cookies::POLICY | "java/net/CookieHandler"|"java/net/HttpCookie"
        | "java/time/Instant" | "java/time/Clock" | "java/time/InstantSource" | "java/time/Duration" | "java/net/URI" | "java/net/URL" | "java/net/http/HttpClient"|network::client::SUBSCRIPTION
        | "org/apache/logging/log4j/util/Strings" | lang3::STRING_UTILS | lang3::OBJECT_UTILS | strings::WORDS_LANG | strings::WORDS_TEXT | strings::WORDS_LEGACY | "com/mojang/logging/LogUtils" | signaling::DEFAULT_HEADERS | signaling::HEADERS | "io/netty/util/NetUtil" | "io/netty/util/internal/logging/InternalLoggerFactory" | "io/netty/util/internal/logging/InternalLogger" | "org/slf4j/LoggerFactory" | "org/slf4j/Logger" | "org/apache/logging/log4j/LogManager"
        | "com/google/gson/JsonDeserializer" | "com/google/gson/JsonDeserializationContext"
        | "com/google/gson/JsonSerializer" | "com/google/gson/JsonSerializationContext"
        | "com/google/gson/stream/JsonReader" | "com/google/gson/stream/JsonWriter" | gson::TYPES| "com/google/gson/Gson" | "com/google/gson/GsonBuilder" | "com/google/gson/JsonParser"
        | "com/google/gson/JsonElement" | "com/google/gson/JsonObject" | "com/google/gson/JsonArray"
        | "com/google/gson/JsonPrimitive" | "com/google/gson/JsonNull" | "com/google/gson/reflect/TypeToken")
        || time::sql_date(class)||class=="java/util/Date"|| cipher::native(class)|| signature::native(class)|| network::tls::native(class)|| network::channels::native(class)|| network::http_server::native(class)|| decimal::is_numeric(class) || numbers::is_number(class) || guava_class(class) || management::native(class)
}

pub(crate) fn assignable(name: &str, target: &str) -> bool {
    if target=="java/lang/Enum"&&!enum_constants(name).is_empty(){return true;}
    if guava::caffeine(name)&&guava::caffeine(target)&&let Some(base)=name.strip_suffix("LoadingCache"){
        return target.strip_suffix("Cache")==Some(base);
    }
    if name==jars::JAR_OUTPUT&&matches!(target,jars::OUTPUT|"java/io/FilterOutputStream"|"java/io/OutputStream"|"java/io/Closeable"|"java/lang/AutoCloseable"){return true;}
    if name=="java/security/Permissions"&&matches!(target,"java/security/PermissionCollection"|"java/io/Serializable"){return true;}
    if name==time::PERIOD&&matches!(target,"java/time/temporal/TemporalAmount"|"java/time/chrono/ChronoPeriod"|"java/io/Serializable"){return true;}
    if name=="java/security/Provider"&&matches!(target,"java/util/Properties"|"java/util/Hashtable"|"java/util/Map"|"java/util/Dictionary"){return true;}
    if name=="java/util/jar/Attributes"&&matches!(target,"java/util/Map"|"java/lang/Cloneable"){return true;}
    if target==handles::SITE && matches!(name,handles::MUTABLE|handles::VOLATILE|handles::CONSTANT){return true;}
    if let Some(base)=data::simple_base(name){return base==target||collections::assignable(base,target)||matches!(target,"org/json/simple/JSONAware"|"org/json/simple/JSONStreamAware");}
    if matches!((name,target),("java/lang/RuntimePermission","java/security/BasicPermission"|"java/security/Permission")|("java/security/BasicPermission","java/security/Permission")){return true;}
    if name==signaling::DEFAULT_HEADERS && target==signaling::HEADERS{return true;}
    if matches!((name,target),
        ("java/nio/file/Path","java/lang/Iterable") |
        ("java/time/DayOfWeek"|time::TIME|"java/time/LocalDate"|time::MONTH_DAY,"java/time/temporal/TemporalAdjuster"|"java/time/temporal/TemporalAccessor") |
        (time::CHRONO_FIELD,"java/time/temporal/TemporalField") |
        ("java/time/ZoneOffset","java/time/ZoneId") |
        ("java/time/temporal/ChronoUnit","java/time/temporal/TemporalUnit") |
        (unicode_blocks::SCRIPT,"java/lang/Enum")){return true;}
    if matches!(target,"java/lang/AutoCloseable"|"java/util/stream/BaseStream")&&streams::stream_type(name){return true;}
    if target=="org/yaml/snakeyaml/nodes/Node"&&matches!(name,"org/yaml/snakeyaml/nodes/ScalarNode"|"org/yaml/snakeyaml/nodes/MappingNode"|"org/yaml/snakeyaml/nodes/SequenceNode"){return true;}
    if timers::assignable(name,target)||script::assignable(name,target)||logging::assignable(name,target){return true;}
    if name==loaders::PAPER&&matches!(target,loaders::URL_LOADER|"java/lang/ClassLoader"|"java/security/SecureClassLoader"|"java/io/Closeable"|"java/lang/AutoCloseable"){return true;}
    if name==beans::PROPERTY && target==beans::FEATURE{return true;}
    if matches!((name,target),("java/net/Inet4Address"|"java/net/Inet6Address","java/net/InetAddress")|
        ("java/net/InetSocketAddress","java/net/SocketAddress")){return true;}
    if nightconfig::assignable(name,target)||configurate::assignable(name,target)||cipher::assignable(name,target)||locks::assignable(name,target)||maven::assignable(name,target)||netty::assignable(name,target)||sql::assignable(name,target){return true;}
    if name==strings::TOKENIZER&&target=="java/util/Enumeration"{return true;}
    if vectors::native(name)&&target.strip_suffix('c')==Some(name){return true;}
    if image_io::assignable(name,target){return true;}
    match target {
        "java/lang/annotation/Annotation"=>annotations::native(name),
        bundles::BUNDLE=>matches!(name,bundles::PROPERTIES|bundles::LIST),
        "java/util/function/IntConsumer"=>matches!(name,"java/util/IntSummaryStatistics"|"java/util/LongSummaryStatistics"),
        "java/util/function/LongConsumer"=>name=="java/util/LongSummaryStatistics",
        "java/util/Spliterator"=>name=="java/util/Spliterators$AbstractSpliterator",
        "java/util/function/DoubleConsumer"=>name=="java/util/DoubleSummaryStatistics",
        "java/net/CookieHandler"=>name==network::cookies::MANAGER,
        "java/net/URLConnection" => matches!(name,"java/net/HttpURLConnection"|"javax/net/ssl/HttpsURLConnection"|"java/net/JarURLConnection"),
        "java/net/HttpURLConnection" => name=="javax/net/ssl/HttpsURLConnection",
        "java/lang/ref/Reference" => name.starts_with("java/lang/ref/") && name.ends_with("Reference"),
        "java/text/Format"=>matches!(name,"java/text/NumberFormat"|"java/text/DecimalFormat"|number_format::COMPACT|"java/text/DateFormat"|"java/text/SimpleDateFormat"|"java/text/MessageFormat"),
        "java/text/NumberFormat"=>matches!(name,"java/text/DecimalFormat"|number_format::COMPACT),
        "java/util/Date"=>time::sql_date(name),
        "java/time/InstantSource"=>name=="java/time/Clock",
        "java/sql/SQLException"=>name.starts_with("java/sql/")&&name.ends_with("Exception"),
        "java/lang/IndexOutOfBoundsException"=>matches!(name,"java/lang/ArrayIndexOutOfBoundsException"|"java/lang/StringIndexOutOfBoundsException"),
        "java/lang/IllegalArgumentException"=>matches!(name,"java/lang/NumberFormatException"|"java/util/regex/PatternSyntaxException"|"java/nio/charset/UnsupportedCharsetException"|"java/nio/charset/IllegalCharsetNameException"),
        "java/lang/IllegalStateException"=>matches!(name,"java/util/concurrent/CancellationException"|"java/nio/channels/AlreadyBoundException"|"java/nio/channels/NotYetConnectedException"),
        "java/lang/Throwable" => name.ends_with("Exception") || name.ends_with("Error"),
        "java/lang/Exception" => name.ends_with("Exception"),
        "java/nio/file/FileSystemException"=>matches!(name,
            "java/nio/file/NoSuchFileException"|"java/nio/file/FileAlreadyExistsException"|"java/nio/file/AccessDeniedException"|
            "java/nio/file/DirectoryNotEmptyException"|"java/nio/file/NotDirectoryException"|"java/nio/file/FileSystemLoopException"),
        "javax/net/ssl/SSLException"=>matches!(name,"javax/net/ssl/SSLHandshakeException"|"javax/net/ssl/SSLProtocolException"|"javax/net/ssl/SSLPeerUnverifiedException"),
        "java/io/IOException"=>assignable(name,"javax/net/ssl/SSLException") || name=="javax/net/ssl/SSLException" || assignable(name,"java/nio/file/FileSystemException") || assignable(name,"java/net/SocketException")
            || assignable(name,"java/nio/charset/CharacterCodingException") || matches!(name,"java/io/FileNotFoundException"|
            "java/net/ProtocolException"|"java/io/InterruptedIOException"|"java/nio/charset/CharacterCodingException"|
            "java/io/EOFException"|"java/io/UnsupportedEncodingException"|"java/io/UTFDataFormatException"|"java/net/MalformedURLException"|
            "java/net/ConnectException"|"java/net/SocketException"|"java/net/UnknownHostException"|"java/net/SocketTimeoutException"|
            "java/nio/file/FileSystemException"|"java/nio/channels/ClosedChannelException"|"java/util/zip/ZipException"),
        "com/google/gson/JsonParseException"=>matches!(name,"com/google/gson/JsonIOException"|"com/google/gson/JsonSyntaxException"),
        "java/lang/RuntimeException" => name.ends_with("Exception") &&
            ((name.starts_with("java/") && !assignable(name,"java/sql/SQLException")
                && !assignable(name,"java/io/IOException") && !assignable(name,"java/lang/ReflectiveOperationException")
                && !assignable(name,"java/security/GeneralSecurityException")
                && !matches!(name, "java/lang/Exception"|"java/io/IOException"|"java/lang/ReflectiveOperationException"|
                    "java/lang/InterruptedException"|"java/util/concurrent/ExecutionException"|"java/util/concurrent/TimeoutException"|
                    "java/net/URISyntaxException"|"java/text/ParseException"|"java/security/GeneralSecurityException"))
                ||matches!(name,"com/google/common/util/concurrent/UncheckedExecutionException"|
                    "com/google/common/cache/CacheLoader$InvalidCacheLoadException"|"org/bukkit/command/CommandException"|
                    "org/bukkit/plugin/IllegalPluginAccessException"|"org/bukkit/plugin/UnknownDependencyException"|"com/google/gson/JsonSyntaxException"|
                    "com/google/gson/JsonIOException"|"com/google/gson/JsonParseException")),
        "javax/crypto/BadPaddingException"=>name=="javax/crypto/AEADBadTagException",
        "java/security/GeneralSecurityException"=>(name.starts_with("java/security/")||name.starts_with("javax/crypto/"))&&name.ends_with("Exception")&&name!="java/security/ProviderException",
        "java/net/SocketException"=>matches!(name,"java/net/ConnectException"|"java/net/BindException"|"java/net/NoRouteToHostException"),
        "java/io/InterruptedIOException"=>name=="java/net/SocketTimeoutException",
        "java/nio/charset/CharacterCodingException"=>matches!(name,"java/nio/charset/MalformedInputException"|"java/nio/charset/UnmappableCharacterException"),
        "java/time/DateTimeException"=>matches!(name,"java/time/format/DateTimeParseException"|"java/time/zone/ZoneRulesException"|"java/time/temporal/UnsupportedTemporalTypeException"),
        "java/lang/ReflectiveOperationException" => matches!(name,
            "java/lang/reflect/InvocationTargetException"|"java/lang/InstantiationException"|
            "java/lang/ClassNotFoundException" | "java/lang/NoSuchMethodException"
            | "java/lang/NoSuchFieldException" | "java/lang/IllegalAccessException"),
        "java/lang/LinkageError" | "java/lang/Error" => name.ends_with("Error"),
        "java/lang/reflect/Type"=>matches!(name,"java/lang/Class"|types::VARIABLE|types::GENERIC|types::WILDCARD|types::ARRAY),
        types::ANNOTATED=>matches!(name,types::ANNOTATED_GENERIC|types::ANNOTATED_WILDCARD|types::ANNOTATED_ARRAY|types::ANNOTATED_VARIABLE),
        "java/lang/reflect/GenericDeclaration"=>matches!(name,"java/lang/Class"|members::METHOD|members::CONSTRUCTOR|"java/lang/reflect/Executable"),
        "java/lang/reflect/Executable"=>matches!(name,members::METHOD|members::CONSTRUCTOR),
        "java/lang/reflect/Member"|"java/lang/reflect/AccessibleObject"=>matches!(name,members::METHOD|members::CONSTRUCTOR|members::FIELD|"java/lang/reflect/Executable"),
        "java/lang/reflect/AnnotatedElement" => name == "java/lang/Class" || name.starts_with("java/lang/reflect/"),
        pairs::PAIR if pairs::native(name)=>true,
        "java/lang/Iterable" if matches!(name,service_loader::LOADER|"java/nio/file/DirectoryStream") => true,
        "java/util/Iterator" if matches!(name,"java/util/ListIterator"|service_loader::ITERATOR)=>true,
        "java/util/regex/MatchResult" => name == regex::MATCHER,
        "java/nio/channels/Channel" => name.starts_with("java/nio/channels/") && name.ends_with("Channel"),
        "java/nio/channels/SelectableChannel"|"java/nio/channels/NetworkChannel"=>matches!(name,"java/nio/channels/SocketChannel"|"java/nio/channels/ServerSocketChannel"),
        "java/nio/channels/SeekableByteChannel"=>name=="java/nio/channels/FileChannel",
        "java/nio/channels/ReadableByteChannel" | "java/nio/channels/WritableByteChannel" | "java/nio/channels/ByteChannel" => matches!(name,"java/nio/channels/FileChannel"|"java/nio/channels/SocketChannel"),
        "java/nio/Buffer" => binary::element(name).is_some(),
        _ if xml::assignable(name,target)||object_stream::assignable(name,target)=>true,
        "java/nio/ByteBuffer"=>name==random_access::MAPPED,
        "java/io/DataInput" => matches!(name,"java/io/DataInputStream"|random_access::FILE),
        "java/io/DataOutput" => matches!(name,"java/io/DataOutputStream"|random_access::FILE),
        "java/util/zip/ZipEntry" => name == jars::ENTRY,
        "java/util/zip/ZipFile" => name == jars::JAR,
        "java/util/zip/ZipInputStream"=>name==jars::JAR_STREAM,
        "java/io/InputStream" => name.ends_with("InputStream"),
        "java/io/Writer" => name.ends_with("Writer"),
        "java/lang/ClassLoader" => name == "java/net/URLClassLoader",
        "java/io/Reader" => name.ends_with("Reader"),
        "java/io/OutputStream" => name.ends_with("OutputStream") || name == "java/io/PrintStream",
        "java/io/Closeable" | "java/lang/AutoCloseable" => name.starts_with("java/io/")
            || matches!(name,"java/nio/file/DirectoryStream"|jars::JAR | "java/util/zip/ZipFile" | "java/net/URLClassLoader" | "java/net/http/HttpClient"),
        "java/lang/Appendable"=>matches!(name,"java/lang/StringBuilder"|"java/lang/StringBuffer"|"java/nio/CharBuffer"|"java/io/PrintStream")||(name.starts_with("java/io/")&&name.ends_with("Writer")),
        "java/lang/CharSequence" => matches!(name, STRING | "java/lang/StringBuffer" | "java/lang/StringBuilder"|"java/nio/CharBuffer"),
        "java/util/random/RandomGenerator"=>matches!(name,random::SPLIT|random::RANDOM|"java/util/Random"|"java/util/concurrent/ThreadLocalRandom"),
        "java/util/random/RandomGenerator$SplittableGenerator"=>name==random::SPLIT,
        "java/lang/Number" => numbers::is_number(name)||decimal::is_numeric(name),
        "java/lang/Comparable" => matches!(name,"java/nio/file/Path"|"java/lang/Enum"|"java/lang/Boolean"|"java/lang/Character") || name==maven::version::COMPARABLE || name == STRING || decimal::is_numeric(name) || numbers::is_number(name) || name == "java/util/UUID",
        "java/io/Serializable" => name == STRING || name.starts_with("java/util/") || numbers::is_number(name),
        _ => signature::assignable(name,target)||network::tls::assignable(name,target)||geometry::assignable(name,target) || guava::assignable(name,target) || concurrent::assignable(name, target) || gson::assignable(name, target) || collections::assignable(name, target) || management::assignable(name, target),
    }
}

pub(crate) fn arg(args: &[Value], index: usize) -> Result<Value> {
    args.get(index).copied().ok_or_else(|| Fault::invalid(format!("missing method argument {index}")))
}

impl Execution<'_> {
    pub(crate) fn describe(&mut self, value: Value, desc: &str) -> Result<String> {
        self.describe_inner(value,desc,&mut Vec::new())
    }

    fn describe_inner(&mut self,value:Value,desc:&str,path:&mut Vec<Value>)->Result<String>{
        Ok(match value {
            Value::Null => "null".into(),
            Value::Int(n) if desc == "Z" => (n != 0).to_string(),
            Value::Int(n) if desc == "C" => String::from_utf16_lossy(&[n as u16]),
            Value::Int(n) => n.to_string(),
            Value::Long(n) => n.to_string(),
            Value::Float(n) => calcite_java_core::number::float_to_string(n),
            Value::Double(n) => calcite_java_core::number::double_to_string(n),
            Value::Ref(index) => {
                let object = self.vm.heap.object(value)?;
                if crate::api::nbt::tag_class(&object.class){return self.tag_text(value);}
                if let Some(buffer)=object.get("stringBuffer"){return Ok(self.text(buffer)?.to_owned());}
                if matches!(object.data,Data::Bytes(_)) &&
                    (self.is_instance(value,"java/io/CharArrayWriter")?||self.is_instance(value,"java/io/ByteArrayOutputStream")?){
                    return Ok(String::from_utf8_lossy(self.bytes(value)?).into_owned());
                }
                let object=self.vm.heap.object(value)?;
                if object.class.as_ref()=="java/nio/CharBuffer"{return self.character_buffer(value);}
                if matches!(object.class.as_ref(),time::DURATION|time::PERIOD){return self.amount_text(value);}
                if object.class.as_ref()=="java/util/StringJoiner" {return self.joined_text(value);}
                if let Some(text) = object.string() {
                    return Ok(text.to_owned());
                }
                if let Data::Id(id) = object.data && object.class.as_ref() == "java/util/UUID" {
                    return Ok(calcite_java_core::uuid::uuid_to_string(id));
                }
                if let Some(inner) = object.get("value") && !matches!(inner, Value::Ref(_)) {
                    let desc = match object.class.as_ref() {
                        "java/lang/Boolean" => "Z",
                        "java/lang/Character" => "C",
                        _ => "",
                    };
                    return self.describe(inner, desc);
                }
                let member = Member::new(&object.class, "toString", "()Ljava/lang/String;");
                if &*object.class==proxy::PROXY||self.vm.classes.resolve(object.owner, &object.class, member)?.is_some() {
                    let text = self.virtual_call(value, "toString", "()Ljava/lang/String;", &[])?;
                    return Ok(self.text(text)?.to_owned());
                }
                if object.get("ordinal").is_some() && let Some(name)=object.get("name"){
                    return Ok(self.text(name)?.to_owned());
                }
                if !object.class.starts_with('[') && (object.class.starts_with("java/util/")||object.class.starts_with("com/google/common/collect/"))
                    && matches!(object.data,Data::Values(_)|Data::Map(_)) {
                    let map=matches!(object.data,Data::Map(_));
                    if path.contains(&value){return Ok(if map{"(this Map)"}else{"(this Collection)"}.into());}
                    if path.len()>=32{return Err(Fault::invalid("collection nesting too deep"));}
                    path.push(value);
                    let mut result=String::from(if map{"{"}else{"["});
                    let entries: Vec<_>=match &object.data{
                        Data::Values(items)=>items.iter().map(|&item|(item,None)).collect(),
                        Data::Map(items)=>items.iter().map(|&(key,value)|(key,Some(value))).collect(),
                        _=>unreachable!(),
                    };
                    for (i,(key,value)) in entries.into_iter().enumerate(){
                        if i>0{result.push_str(", ");}
                        let part=self.describe_inner(key,"",path)?;
                        self.charge(part.len()+1)?;
                        result.push_str(&part);
                        if let Some(value)=value{
                            let part=self.describe_inner(value,"",path)?;
                            self.charge(part.len()+1)?;
                            result.push('=');
                            result.push_str(&part);
                        }
                    }
                    path.pop();
                    result.push(if map{'}'}else{']'});
                    return Ok(result);
                }
                format!("{}@{index:x}", object.class.replace('/', "."))
            }
        })
    }

    pub fn equal(&self, a: Value, b: Value) -> bool {
        if a == b { return true; }
        if let (Ok(left), Ok(right)) = (self.object(a), self.object(b))
            && (left.class==right.class||matches!(left.class.as_ref(),crate::api::inventory::STACK|crate::api::inventory::CRAFT_STACK)&&matches!(right.class.as_ref(),crate::api::inventory::STACK|crate::api::inventory::CRAFT_STACK))
        {
            if left.class.as_ref()==time::DURATION{return ["seconds","nano"].iter().all(|key|left.get(key)==right.get(key));}
            if left.class.as_ref()==time::PERIOD{return ["Years","Months","Days"].iter().all(|key|left.get(key)==right.get(key));}
            if let Some(key)=self.position_key(a){return Some(key)==self.position_key(b);}
            if left.class.starts_with("com/mojang/authlib/")&&let Some(equal)=self.auth_equals(a,b){return equal;}
            return match (&left.data, &right.data) {
                (Data::Text(a), Data::Text(b)) if matches!(&*left.class,"java/lang/reflect/Field"|"java/lang/reflect/Method"|"java/lang/reflect/Constructor") => {
                    a==b && left.get("class")==right.get("class") && left.get("name").and_then(|v|self.text(v).ok())==right.get("name").and_then(|v|self.text(v).ok())
                }
                (Data::Text(a),Data::Text(b)) if left.class.as_ref()==types::VARIABLE=>
                    a==b&&left.get("declaration")==right.get("declaration"),
                (Data::Text(a),Data::Text(b)) if left.class.as_ref()==maven::version::COMPARABLE=>maven::version::compare_versions(a,b).is_eq(),
                (Data::Text(a), Data::Text(b)) => a == b,
                (Data::Rich(a), Data::Rich(b)) => a == b,
                (Data::Id(a), Data::Id(b)) => a == b,
                (Data::Item(_),Data::Item(_))=>self.item_data(a).ok().zip(self.item_data(b).ok()).is_some_and(|(a,b)|a.amount==b.amount&&a.similar(b)),
                (Data::Values(a), Data::Values(b)) if !left.class.starts_with('[') => a == b,
                _ => left.get("value").is_some() && left.get("value") == right.get("value"),
            };
        }
        false
    }

    fn throwable_text(&self,this:Value)->Result<String>{
        let object=self.object(this)?;
        Ok(self.text(self.field(this,"stack")).map(str::to_owned)
            .unwrap_or_else(|_| format!("{}: {}",object.class,object.string().unwrap_or_default())))
    }

    fn enum_class(&mut self, value: Value) -> Result<Value> {
        let object = self.object(value)?;
        let (owner, name) = (object.owner, object.class.clone());
        let class = self.vm.classes.find(owner,&name)?;
        let declaring = class.as_ref().and_then(|c| c.parent.as_deref())
            .filter(|parent| *parent != "java/lang/Enum").unwrap_or(&name);
        self.vm.heap.class_object(owner,declaring)
    }

    pub fn named(&mut self, class: &str, name: &str) -> Result<Value> {
        let key = (class.to_owned(), name.to_owned());
        if let Some(value) = self.vm.heap.constants.get(&key) {
            return Ok(*value);
        }
        let value = self.allocate(class, Data::Text(name.into()))?;
        self.vm.heap.constants.insert(key, value);
        Ok(value)
    }

    fn library_enum(&mut self,class:&str,name:&str,names:&[&str])->Result<Value>{
        let ordinal=names.iter().position(|&item|item==name).ok_or_else(||Fault::new("java/lang/IllegalArgumentException",name))?;
        let value=self.named(class,name)?;
        if self.field(value,"ordinal")!=Value::Null{return Ok(value);}
        let text=self.string(name)?;
        self.put(value,"name",text)?;
        self.put(value,"ordinal",Value::Int(ordinal as i32))?;
        Ok(value)
    }

    pub fn library_field(&mut self, field: Member<'_>) -> Result<Option<Value>> {
        if field.class.ends_with("/RemovalCause")&&guava::caffeine(field.class){
            return self.library_enum(field.class,field.name,guava::REMOVALS).map(Some);
        }
        if field.class=="javax/sound/sampled/AudioFormat$Encoding"&&matches!(field.name,"PCM_SIGNED"|"PCM_UNSIGNED"|"PCM_FLOAT"|"ULAW"|"ALAW"){
            return self.named(field.class,field.name).map(Some);
        }
        if matches!(field.class,"org/apache/logging/log4j/Level"|"org/apache/logging/log4j/core/Filter$Result")
            && field.descriptor.starts_with('L') && field.descriptor.get(1..field.descriptor.len()-1)==Some(field.class){
            return self.named(field.class,field.name).map(Some);
        }
        if field.class==configurate::STYLE && matches!(field.name,"BLOCK"|"FLOW"){return self.named(field.class,field.name).map(Some);}
        if field.class==maven::RESOLVER&&field.name=="MAVEN_CENTRAL_DEFAULT_MIRROR"{return self.string(maven::CENTRAL).map(Some);}
        if netty::native(field.class)&&let Some(value)=self.buffer_field(field)?{return Ok(Some(value));}
        if let Some(value)=self.sqlite_enum(field)?{return Ok(Some(value));}
        let value = match (field.class, field.name) {
            ("com/mojang/authlib/minecraft/client/MinecraftClient", "LOGGER") =>
                self.named("org/slf4j/Logger", "com.mojang.authlib.minecraft.client.MinecraftClient")?,
            ("org/bukkit/Material","BY_NAME") if field.descriptor=="Ljava/util/Map;"=>self.material_by_name()?,
            ("org/bukkit/craftbukkit/scoreboard/CraftCriteria","DEFAULTS")=>self.default_criteria()?,
            (jars::ATTRIBUTE_NAME,name)=>{
                let Some(header)=jars::attribute_name(name) else{return Ok(None)};
                self.named(field.class,header)?
            }
            ("java/util/ResourceBundle$Control","FORMAT_PROPERTIES"|"FORMAT_CLASS"|"FORMAT_DEFAULT")=>{
                let mut formats=Vec::new();
                if field.name!="FORMAT_PROPERTIES"{formats.push(self.string("java.class")?);}
                if field.name!="FORMAT_CLASS"{formats.push(self.string("java.properties")?);}
                let list=self.list(formats)?;
                self.put(list,"immutable",true.into())?;
                list
            }
            ("kotlin/Unit","INSTANCE")=>self.named(field.class,"kotlin.Unit")?,
            (xml::CONSTANTS,"NODE"|"NODESET"|"NUMBER"|"BOOLEAN"|"STRING")=>self.xpath_constant(field.name)?,
            (cipher::MGF,name @ ("SHA1"|"SHA224"|"SHA256"|"SHA384"|"SHA512"|"SHA512_224"|"SHA512_256"|"SHA3_224"|"SHA3_256"|"SHA3_384"|"SHA3_512"))=>{
                let value=self.named(field.class,name)?;
                let algorithm=if name.starts_with("SHA3_"){name.replace('_',"-")}else{format!("SHA-{}",&name[3..].replace('_',"/"))};
                let algorithm=self.string(algorithm)?;
                self.put(value,"algorithm",algorithm)?;
                value
            }
            (cipher::SPECIFIED,"DEFAULT")=>self.named(field.class,field.name)?,
            (handles::LOOKUP,"IMPL_LOOKUP")=>{
                let lookup=self.named(handles::LOOKUP,field.name)?;
                let class=self.vm.heap.class_object(0,"java/lang/Object")?;
                self.put(lookup,"class",class)?;
                lookup
            }
            (variables::MEMORY,"theInternalUnsafe")=>self.named("jdk/internal/misc/Unsafe","theInternalUnsafe")?,
            (variables::MEMORY,"theUnsafe")=>self.named(variables::MEMORY,"theUnsafe")?,
            ("org/apache/logging/log4j/util/Strings"|"org/apache/commons/lang3/ArrayUtils","EMPTY_ARRAY"|"EMPTY_STRING_ARRAY")=>self.allocate("[Ljava/lang/String;",Data::Values(Vec::new()))?,
            ("org/apache/logging/log4j/util/Strings","EMPTY")=>self.string("")?,
            ("org/yaml/snakeyaml/DumperOptions$LineBreak"|"org/yaml/snakeyaml/DumperOptions$FlowStyle"|"org/yaml/snakeyaml/DumperOptions$ScalarStyle"|"org/yaml/snakeyaml/nodes/Tag",name)=>self.named(field.class,name)?,
            ("com/google/gson/JsonNull", "INSTANCE") => self.named(field.class, "null")?,
            ("java/lang/System","in")=>{
                let system=self.named("java/lang/System","streams")?;
                let input=self.field(system,"in");
                if input!=Value::Null{input}else{
                    let stream=self.stream("java/io/ByteArrayInputStream",Vec::new())?;
                    self.put(system,"in",stream)?;
                    stream
                }
            }
            (unicode_blocks::SCRIPT,name)=>self.unicode_script(name)?,
            ("java/io/FileDescriptor", "in" | "out" | "err") => self.named(field.class, field.name)?,
            ("java/lang/System", "out" | "err") => {
                let streams=self.named("java/lang/System","streams")?;
                match self.field(streams,field.name){Value::Null=>self.named("java/io/PrintStream",field.name)?,v=>v}
            }
            (decimal::CONTEXT | decimal::DECIMAL | decimal::INTEGER,_)=>return self.decimal_field(field),
            ("java/lang/String","CASE_INSENSITIVE_ORDER")=>self.named("java/util/Comparator","caseInsensitive")?,
            (locale::LOCALE,name)=>self.named(locale::LOCALE,match name{
                "US"=>"en_US","UK"=>"en_GB","CANADA"=>"en_CA","CANADA_FRENCH"=>"fr_CA",
                "ROOT"=>"","ENGLISH"=>"en","FRENCH"=>"fr","GERMAN"=>"de","ITALIAN"=>"it","CHINESE"=>"zh",
                "GERMANY"=>"de_DE","FRANCE"=>"fr_FR","ITALY"=>"it_IT","JAPAN"=>"ja_JP","KOREA"=>"ko_KR",
                "CHINA"|"PRC"|"SIMPLIFIED_CHINESE"=>"zh_CN","TAIWAN"|"TRADITIONAL_CHINESE"=>"zh_TW",
                "JAPANESE"=>"ja","KOREAN"=>"ko",_=>return Ok(None),
            })?,
            ("java/lang/Boolean", "TRUE" | "FALSE") => self.boxed(field.class, (field.name == "TRUE").into())?,
            ("java/lang/Integer", "MAX_VALUE") => Value::Int(i32::MAX),
            ("java/lang/Integer", "MIN_VALUE") => Value::Int(i32::MIN),
            ("java/lang/Long", "MAX_VALUE") => Value::Long(i64::MAX),
            ("java/lang/Long", "MIN_VALUE") => Value::Long(i64::MIN),
            ("java/lang/Double", "NaN") => Value::Double(f64::NAN),
            ("java/lang/Float", "NaN") => Value::Float(f32::NAN),
            ("java/lang/Math", "PI") => Value::Double(std::f64::consts::PI),
            ("java/io/File", "separator") => self.vm.heap.intern(std::path::MAIN_SEPARATOR_STR)?,
            ("java/io/File", "separatorChar") => Value::Int(std::path::MAIN_SEPARATOR as i32),
            ("java/io/File", "pathSeparator") => self.vm.heap.intern(io::PATH_SEPARATOR)?,
            ("java/io/File", "pathSeparatorChar") => Value::Int(i32::from(io::PATH_SEPARATOR.as_bytes()[0])),
            (format::FIELD,"ARGUMENT")=>self.named(format::FIELD,"ARGUMENT")?,
            (network::cookies::POLICY,"ACCEPT_ALL"|"ACCEPT_NONE"|"ACCEPT_ORIGINAL_SERVER")=>self.named(field.class,field.name)?,
            ("java/net/Proxy","NO_PROXY")=>self.named("java/net/Proxy","DIRECT")?,
            (time::TIME,"MIDNIGHT"|"MIN"|"MAX"|"NOON")=>self.local_time_constant(field.name)?,
            ("java/security/spec/RSAKeyGenParameterSpec","F4")=>self.named(decimal::INTEGER,"65537")?,
            ("java/security/spec/RSAKeyGenParameterSpec","F0")=>self.named(decimal::INTEGER,"3")?,
            ("java/net/Proxy$Type"|time::SIGN|configurate::HEADER|time::RESOLVER|yaml::COMMENT|logging::SLF_LEVEL
                |"java/lang/System$Logger$Level"|"java/util/stream/Collector$Characteristics",name)=>self.library_enum(field.class,name,enum_constants(field.class))?,
            (time::FORMAT,"RFC_1123_DATE_TIME"|"BASIC_ISO_DATE"|"ISO_LOCAL_DATE"|"ISO_DATE"|"ISO_OFFSET_DATE"|"ISO_LOCAL_TIME"|"ISO_OFFSET_TIME"|"ISO_TIME"|"ISO_LOCAL_DATE_TIME"|"ISO_OFFSET_DATE_TIME"|"ISO_DATE_TIME"|"ISO_ZONED_DATE_TIME"|"ISO_ORDINAL_DATE"|"ISO_WEEK_DATE"|"ISO_INSTANT")=>self.named(field.class,field.name)?,
            (time::CHRONO_FIELD,name) if time::FIELDS.contains(&name)=>self.library_enum(field.class,name,time::FIELDS)?,
            (logging::STANDARD,name) if logging::LEVELS.contains(&name)=>self.library_enum(field.class,name,logging::LEVELS)?,
            ("java/awt/AlphaComposite", "Src" | "SrcOver" | "Clear") => self.named(field.class, field.name)?,
            ("java/awt/RenderingHints",name) if name.starts_with("KEY_")||name.starts_with("VALUE_")=>self.named(if name.starts_with("KEY_"){"java/awt/RenderingHints$Key"}else{"java/lang/Object"},name)?,
            (time::PERIOD,"ZERO")=>self.period(0,0,0)?,
            (logging::NOP,"NOP_LOGGER")=>self.named(logging::NOP,"NOP")?,
            ("java/time/Duration","ZERO")=>self.duration(0)?,
            ("java/time/Instant","EPOCH"|"MIN"|"MAX")=>self.instant_constant(field.name)?,
            ("java/time/ZoneOffset","UTC")=>self.zone_offset(jiff::tz::Offset::UTC)?,
            ("java/text/CharacterIterator","DONE")=>Value::Int(65535),
            (image_io::WRITE_PARAM,"MODE_DISABLED"|"MODE_DEFAULT"|"MODE_EXPLICIT"|"MODE_COPY_FROM_METADATA")=>Value::Int(match field.name{
                "MODE_DISABLED"=>0,
                "MODE_DEFAULT"=>1,
                "MODE_EXPLICIT"=>2,
                _=>3,
            }),
            ("java/nio/file/StandardWatchEventKinds",name)=>self.named("java/nio/file/WatchEvent$Kind",name)?,
            (unicode_blocks::CLASS,name)=>{
                let name=self.string(name)?;
                self.char_block(name)?
            }
            ("java/nio/charset/StandardCharsets" | "com/google/common/base/Charsets", name) => self.charset(name)?,
            ("com/google/common/collect/BoundType"|"java/text/Normalizer$Form"|"java/nio/charset/CodingErrorAction" | "java/nio/ByteOrder" | random_access::MAP_MODE | "java/nio/file/StandardOpenOption" | "java/nio/file/StandardCopyOption" | "java/nio/file/LinkOption"
                | "java/util/logging/Level"
                | "java/net/http/HttpClient$Version" | "java/net/http/HttpClient$Redirect"
                | "java/lang/StackWalker$Option", name) => self.named(field.class, name)?,
            (class,"TYPE") if let Some((name,_,_))=members::PRIMITIVES.iter().find(|(_,_,ty)|class==*ty)=>{
                self.vm.heap.class_object(0,name)?
            }
            ("java/util/Collections", "EMPTY_LIST" | "EMPTY_SET" | "EMPTY_MAP") => {
                self.empty_collection(field.result())?
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }


    pub fn library(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let name = m.name;
        if m.class=="java/security/Provider"&&matches!(name,"contains"|"containsKey"|"containsValue"|"keySet"|"entrySet"|"put"|"putAll"|"get"|"getProperty"|"setProperty"|"remove"|"size"|"propertyNames"|"stringPropertyNames"){
            return self.library(Member::new("java/util/Properties",name,m.descriptor),this,args);
        }
        if m.class=="java/lang/Thread"&&name=="dumpStack"{
            let error=self.new_object("java/lang/Exception")?;
            let message=self.string("Stack trace")?;
            self.virtual_call(error,"<init>","(Ljava/lang/String;)V",&[message])?;
            return self.virtual_call(error,"printStackTrace","()V",&[]).map(Some);
        }
        let spliterator = matches!(name, "spliterator" | "tryAdvance" | "trySplit" | "forEachRemaining" | "estimateSize" | "characteristics")
            || m.class.starts_with("java/util/Spliterator");
        if matches!(m.class,guava::ATOMIC|guava::ADDER)||m.class=="java/lang/Number"&&matches!(self.vm.heap.class(this).ok(),Some(guava::ATOMIC|guava::ADDER)){
            if let Some(result)=self.atomic_double(m,this,args)?{return Ok(Some(result));}
        }
        if (m.class==guava::LIMITED||m.class.starts_with("java/io/")||m.class=="java/lang/AutoCloseable")&&self.vm.heap.class(this).ok()==Some(guava::LIMITED){
            return self.limited_read(m,this,args);
        }
        if m.class=="java/security/KeyFactorySpi"&&name=="<init>"&&m.descriptor=="()V"{
            self.object(this)?;
            return Ok(Some(Null));
        }
        if m.class==logging::BUILDER{return self.logging_event(m,this,args);}
        if m.class==gson::LINKED_TREE_MAP{return self.collections(Member::new("java/util/Map",name,m.descriptor),this,args);}
        if m.class==logging::SLF_LEVEL{
            if name=="toInt"{return Ok(Some(Value::Int(40-10*self.field(this,"ordinal").int()?)));}
            if name=="intToLevel"{
                let n=arg(args,0)?.int()?;
                if !(0..=40).contains(&n)||n%10!=0{return Err(Fault::new("java/lang/IllegalArgumentException","invalid logging level"));}
                return self.library_enum(m.class,logging::SLF_LEVELS[4-n as usize/10],logging::SLF_LEVELS).map(Some);
            }
        }
        if direct_library_class(m.class) && !spliterator && !matches!(name, "forEach" | "close")
            && (this == Null || self.vm.heap.class(this).is_ok_and(|ty| ty == m.class || direct_library_class(ty)))
        {
            return self.standard_library(m, this, args);
        }
        let first = || arg(args, 0);
        let names=enum_constants(m.class);
        if !names.is_empty(){
            if this!=Null&&matches!(name,"name"|"ordinal"|"toString"|"getDeclaringClass"|"compareTo"){
                return self.object_library(m,this,args);
            }
            if name=="valueOf"{return self.library_enum(m.class,&self.text(first()?)?.to_owned(),names).map(Some);}
            if name=="values"{
                let values=names.iter().map(|s|self.library_enum(m.class,s,names)).collect::<Result<_>>()?;
                return self.allocate(m.result(),Data::Values(values)).map(Some);
            }
        }
        if m.class.starts_with("org/apache/logging/log4j/")&&let Some(value)=self.log4j(m,this,args)?{return Ok(Some(value));}
        if matches!(m.class,data::OBJECT|data::ARRAY|data::PARSER|data::JSON_VALUE){return self.simple_json(m,this,args);}
        if loaders::classgraph(m.class){return self.classgraph_call(m,this,args);}
        if timers::native(m.class)&&let Some(result)=self.timer_api(m,this,args)?{return Ok(Some(result));}
        if script::native(m.class)&&let Some(result)=self.script_api(m,this,args)?{return Ok(Some(result));}
        if asm::native(m.class){return self.asm(m,this,args);}
        if beans::native(m.class){return self.beans(m,this,args);}
        if system_info::native(m.class)&&let Some(value)=self.system_info(m,this)?{return Ok(Some(value));}
        if let Some(value)=self.tick_data_api(m,this)?{return Ok(Some(value));}
        if xml::native(m.class)&&let Some(value)=self.xml_api(m,this,args)?{return Ok(Some(value));}
        if m.class==random_access::FILE||matches!(m.class,"java/io/DataInput"|"java/io/DataOutput"|"java/io/Closeable"|"java/lang/AutoCloseable")&&self.vm.heap.class(this).ok()==Some(random_access::FILE){
            return self.random_access(m,this,args);
        }
        if m.class==random_access::CHANNEL&&name=="map"&&args.len()==3&&self.text(first()?)?=="READ_ONLY"{
            return self.map_readonly(this,args[1].long()?,args[2].long()?).map(Some);
        }
        if m.class=="java/io/ByteArrayOutputStream"&&name=="writeBytes"&&m.descriptor=="([B)V"{
            return self.io(Member::new(m.class,"write",m.descriptor),this,args);
        }
        if object_stream::native(m.class)||m.class.starts_with("java/io/")&&self.vm.heap.class(this).is_ok_and(object_stream::native)
            &&(matches!(m.name,"flush"|"close"|"reset"|"skip"|"available")||name.starts_with("read")||name.starts_with("write")){
            return self.object_stream(m,this,args);
        }
        if m.class=="net/kyori/adventure/util/Services"&&matches!(m.name,"service"|"serviceWithFallback"){
            let loader=self.service_loader(Member::new(service_loader::LOADER,"load","(Ljava/lang/Class;)Ljava/util/ServiceLoader;"),Null,args)?.ok_or_else(||Fault::missing(&m))?;
            return self.service_loader(Member::new(service_loader::LOADER,"findFirst","()Ljava/util/Optional;"),loader,&[]);
        }
        if (matches!(m.class,service_loader::LOADER|service_loader::PROVIDER|service_loader::ITERATOR)||
            matches!(m.class,"java/lang/Iterable"|"java/util/Iterator"|"java/util/function/Supplier")&&
            matches!(self.vm.heap.class(this).ok(),Some(service_loader::LOADER|service_loader::PROVIDER|service_loader::ITERATOR)))
            &&let Some(value)=self.service_loader(m,this,args)?{return Ok(Some(value));}
        if (pairs::native(m.class)||matches!(name,"hashCode"|"equals"|"toString")&&self.vm.heap.class(this).is_ok_and(pairs::native))
            && let Some(value)=self.pair_api(m,this,args)?{return Ok(Some(value));}
        if maven::native(m.class)&&let Some(value)=self.classpath_api(m,this,args)?{return Ok(Some(value));}
        if matches!(m.class,variables::MEMORY|"jdk/internal/misc/Unsafe"){return self.memory_access(m,this,args);}
        if m.class.starts_with("io/netty/util/")&&let Some(value)=self.netty_util(m,this,args)?{return Ok(Some(value));}
        if netty::is_stream(m.class)||m.class.starts_with("java/io/")&&m.name!="<init>"&&self.vm.heap.class(this).is_ok_and(netty::is_stream){
            return self.netty_stream(m,this,args);
        }
        if (netty::native(m.class)||name=="alloc"&&m.class.starts_with("io/netty/channel/"))&&let Some(value)=self.netty_buffer(m,this,args)?{return Ok(Some(value));}
        if (sql::native(m.class)||m.class.starts_with("java/sql/")||name=="close"&&this!=Null)
            &&let Some(value)=self.jdbc(m,this,args)?{return Ok(Some(value));}
        if (m.class==strings::TOKENIZER||self.vm.heap.class(this).ok()==Some(strings::TOKENIZER))&&let Some(value)=self.tokenizer(m,this,args)?{return Ok(Some(value));}
        if (vectors::native(m.class)||self.vm.heap.class(this).is_ok_and(vectors::native))&&let Some(value)=self.vector_api(m,this,args)?{return Ok(Some(value));}
        if (m.class==maven::version::COMPARABLE||self.vm.heap.class(this).ok()==Some(maven::version::COMPARABLE))&&let Some(value)=self.maven_version(m,this,args)?{return Ok(Some(value));}
        if matches!(m.class,scoped::KEY|scoped::CARRIER){return self.scoped_api(m,this,args);}
        if matches!(m.class,decimal::CONTEXT|decimal::DECIMAL|decimal::INTEGER|decimal::ROUNDING)
            || m.class=="java/lang/Number"&&self.vm.heap.class(this).is_ok_and(decimal::is_numeric){
            return self.decimal_api(m,this,args);
        }
        if spliterator && let Some(value)=self.spliterator(m,this,args)? { return Ok(Some(value)); }
        if this!=Null && name=="forEach" && m.descriptor=="(Ljava/util/function/Consumer;)V"
            && (m.class=="java/lang/Iterable"||self.is_instance(this,"java/lang/Iterable")?){
            for item in self.iterable_items(this)?{
                self.virtual_call(arg(args,0)?,"accept","(Ljava/lang/Object;)V",&[item])?;
            }
            return Ok(Some(Null));
        }
        if matches!(m.class,"java/util/zip/Checksum"|"java/util/zip/CRC32"|"java/util/zip/CRC32C"){
            return self.checksum_api(m,this,args)
        }
        if bundles::native(m.class){return self.resource_bundle(m,this,args);}
        if geometry::native(m.class) { return self.geometry(m,this,args); }
        if image_io::native(m.class)
            || matches!(m.class, "java/awt/Image" | "java/awt/image/RenderedImage")
            || (matches!(m.class, "java/io/Closeable" | "java/lang/AutoCloseable")
                && this != Null
                && matches!(self.vm.heap.class(this).ok(),Some(image_io::OUT_STREAM|image_io::IN_STREAM)))
        {
            return self.image_io(m, this, args);
        }
        if nightconfig::native(m.class){return self.night_config(m,this,args);}
        if configurate::native(m.class){return self.configurate(m,this,args);}
        if yaml::native(m.class){return self.yaml_api(m,this,args);}
        if matches!(m.name,"get"|"apply")&&guava::native_supplier(self.vm.heap.class(this).ok(),m){
            return self.supplier_get(this,args).map(Some);
        }
        let guava_member=if guava_class(m.class){Some(m)}
            else if m.class=="java/util/Comparator"&&this!=Null&&self.vm.heap.class(this).ok()==Some(guava::ORDERING){Some(Member::new(guava::ORDERING,m.name,m.descriptor))}
            else{None};
        if let Some(member)=guava_member&&let Some(result)=self.guava(member,this,args)?{return Ok(Some(result));}
        if network::channels::handles(m.class) || (m.class.starts_with("java/nio/channels/") || matches!(m.class,"java/lang/AutoCloseable"|"java/io/Closeable")) && self.vm.heap.class(this).is_ok_and(network::channels::handles) {
            return self.nio_socket(m,this,args);
        }
        if network::http_server::native(m.class) || (matches!(m.class,"java/lang/Runnable"|"java/lang/AutoCloseable") && self.vm.heap.class(this).is_ok_and(network::http_server::native)) {
            return self.http_server_api(m,this,args);
        }
        if matches!(m.class,jars::OUTPUT|jars::JAR_OUTPUT)||matches!(m.name,"close"|"flush"|"write")&&matches!(self.vm.heap.class(this).ok(),Some(jars::OUTPUT|jars::JAR_OUTPUT)){return self.zip_output(m,this,args);}
        if matches!(m.class,jars::JAR_STREAM|jars::ZIP_STREAM) ||
            matches!(m.class,"java/io/InputStream"|"java/io/FilterInputStream"|"java/io/Closeable"|"java/lang/AutoCloseable")
                && matches!(self.vm.heap.class(this).ok(),Some(jars::JAR_STREAM|jars::ZIP_STREAM)){
            return self.archive_stream(m,this,args);
        }
        if matches!(m.class, jars::JAR | jars::ENTRY | "java/util/zip/ZipFile" | "java/util/zip/ZipEntry"
            | "java/util/jar/Manifest" | "java/util/jar/Attributes" | jars::ATTRIBUTE_NAME)
            || name == "close" && self.vm.heap.class(this).ok() == Some(jars::JAR)
            || name == "toString" && matches!(self.vm.heap.class(this).ok(), Some(jars::ENTRY | jars::ZIP_ENTRY)) {
            return self.jar_method(m,this,args);
        }
        self.standard_library(m, this, args)
    }

    fn standard_library(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Long, Null};
        let name = m.name;
        let first = || arg(args, 0);
        if this != Null && matches!(name,"equals"|"hashCode") && self.field(this, "annotationType") != Null {
            return self.annotation_contract(this,args.first().copied()).map(Some);
        }
        if this != Null && args.is_empty() && self.field(this, "annotationType") != Null
            && let Some(value) = self.object(this)?.get(m.name)
        {
            return Ok(Some(value));
        }
        if matches!(name, "isAnnotationPresent" | "getAnnotation" | "getDeclaredAnnotation" | "getAnnotations"
            | "getDeclaredAnnotations" | "getAnnotationsByType" | "getDeclaredAnnotationsByType" | "getDefaultValue")
            && matches!(m.class, "java/lang/Class" | "java/lang/reflect/AnnotatedElement" | "java/lang/reflect/Method"
                | "java/lang/reflect/Type" | types::WILDCARD | types::ARRAY | types::GENERIC
                | members::RECORD_COMPONENT|types::PARAMETER|types::VARIABLE|types::ANNOTATED|types::ANNOTATED_GENERIC|types::ANNOTATED_WILDCARD|types::ANNOTATED_ARRAY|types::ANNOTATED_VARIABLE|"java/lang/reflect/Executable"
                | "java/lang/reflect/Field" | "java/lang/reflect/Constructor" | "java/lang/reflect/AccessibleObject")
        {
            return self.annotations_api(m,this,args).map(Some);
        }
        if m.class=="java/lang/AutoCloseable"&&name=="close"&&self.vm.heap.class(this).is_ok_and(streams::stream_type)||m.class.starts_with("java/util/stream/") || matches!(name, "stream" | "parallelStream" | "chars" | "lines" | "codePoints") &&
            (m.class.starts_with("java/util/") || matches!(m.class, STRING | "java/lang/CharSequence")) {
            return self.streams(m, this, args);
        }
        if core_language_class(m.class) {
            return self.object_library(m, this, args);
        }
        if matches!(m.class,"java/util/function/IntConsumer"|"java/util/function/LongConsumer")&&name=="accept"&&matches!(self.vm.heap.class(this)?,"java/util/IntSummaryStatistics"|"java/util/LongSummaryStatistics"){
            return self.integral_statistics(m,this,args);
        }
        if m.class=="java/util/function/DoubleConsumer"&&name=="accept"&&self.vm.heap.class(this)?=="java/util/DoubleSummaryStatistics"{
            return self.double_statistics(m,this,args);
        }
        if (m.class.starts_with("java/util/function/") || matches!(m.class, "java/util/Comparator"|"java/util/Map$Entry") ||
            (matches!(name,"sort"|"parallelSort"|"min"|"max"|"binarySearch"|"reverseOrder") && m.class.starts_with("java/util/"))) && let Some(result) = self.functions(m, this, args)? {
            return Ok(Some(result));
        }
        if matches!(m.class, futures::FUTURE | futures::TASK | futures::SCHEDULED | futures::STAGE | "java/util/concurrent/CompletableFuture$Completion")
            || matches!(m.class,"java/util/concurrent/Future"|"java/util/concurrent/ScheduledFuture"|"java/util/concurrent/RunnableFuture"|"java/lang/Runnable") &&
                matches!(self.vm.heap.class(this).ok(),Some(futures::FUTURE|futures::TASK|futures::SCHEDULED|guava::LISTENABLE)) {
            return self.future_api(m, this, args);
        }
        if m.class.starts_with("java/util/concurrent/") && let Some(result) = self.locks(m, this, args)? {
            return Ok(Some(result));
        }
        if (m.class.starts_with("java/util/concurrent/") || concurrent::builder(m.class)|| matches!(m.class,"java/util/Timer"|"java/util/TimerTask"|
            "kotlin/concurrent/ThreadsKt"|"java/lang/Thread" | "java/lang/ThreadGroup" | "java/lang/ThreadLocal" | concurrent::FAST_LOCAL | "java/lang/InheritableThreadLocal" | "io/netty/util/concurrent/DefaultThreadFactory"))
            && let Some(value) = self.concurrent(m, this, args)?
        {
            return Ok(Some(value));
        }
        if m.class.starts_with("java/util/") {
            return self.object_library(m, this, args);
        }
        if management::native(m.class) {
            return self.management(m, this, args);
        }
        let result = match (m.class, name) {
            (gson::UUID_ADAPTER,_)=>return self.gson(m,this,args),
            (crate::api::MINECRAFT_SERVER,"getServerConnection")=>self.virtual_call(this,"getConnection",m.descriptor,&[])?,
            ("java/lang/module/ModuleDescriptor$Version","compareTo")=>Int(maven::version::compare_versions(self.text(this)?,self.text(first()?)?) as i32),
            ("java/awt/Color","RGBtoHSB")=>{
                let hsb=image_io::rgb_hsb(first()?.int()?,arg(args,1)?.int()?,arg(args,2)?.int()?);
                let mut output=arg(args,3)?;
                if output==Null{output=self.array("[F",&[Int(3)])?;}
                let array=&mut self.object_mut(output)?.data;
                for (i,component) in hsb.into_iter().enumerate(){array.array_set(i,Value::Float(component))?;}
                output
            }
            ("java/awt/Color","HSBtoRGB")=>Int(image_io::hsb_rgb(first()?.float()?,arg(args,1)?.float()?,arg(args,2)?.float()?)),
            ("java/lang/ProcessBuilder","<init>"|"command")=>{
                if args.is_empty(){return Ok(Some(self.field(this,"command")));}
                let command=if m.descriptor.starts_with("(["){
                    self.list(self.vm.heap.values(first()?)?.into_owned())?
                }else{first()?};
                if command==Null{return Err(Fault::null());}
                self.put(this,"command",command)?;
                if name=="<init>"{Null}else{this}
            }
            ("java/lang/ProcessBuilder","start"|"startPipeline")=>return Err(Fault::new("java/lang/SecurityException","plugin process execution disabled")),
            ("java/lang/ProcessBuilder","directory"|"redirectErrorStream")=>{
                if args.is_empty(){self.object(this)?.get(name).unwrap_or_else(||Value::zero(m.result()))}
                else{self.put(this,name,first()?)?;this}
            }
            ("java/lang/System$Logger$Level","getName")=>self.field(this,"name"),
            ("java/lang/System$Logger$Level","getSeverity")=>Int(logging::severity(self.text(this)?)),
            ("java/lang/ModuleLayer","findModule")=>{
                let name=self.text(first()?)?;
                let module=if let Some(&name)=BOOT_MODULES.iter().find(|&&module|module==name){self.named_module(name)?}else{Null};
                self.boxed("java/util/Optional",module)?
            }
            ("java/lang/ModuleLayer","modules")=>{
                let mut modules=Vec::new();
                for &module in BOOT_MODULES{
                    modules.push(self.named_module(module)?);
                }
                self.set(modules)?
            }
            ("java/lang/ModuleLayer","boot")=>self.named(m.class,"boot")?,
            ("java/lang/module/ModuleDescriptor$Version","parse")=>{
                let version=self.text(first()?)?.to_owned();
                if !version.as_bytes().first().is_some_and(u8::is_ascii_digit)||version.ends_with(['-','+']){return Err(Fault::new("java/lang/IllegalArgumentException",version));}
                self.named(m.class,&version)?
            }
            ("java/lang/Runtime$Version","build"|"optional"|"pre")=>self.invoke(Member::new("java/util/Optional","empty","()Ljava/util/Optional;"),None,&[],false)?,
            ("java/lang/System","setOut"|"setErr")=>{
                let streams=self.named("java/lang/System","streams")?;
                self.put(streams,if name=="setOut"{"out"}else{"err"},first()?)?;
                Null
            }
            ("javax/sound/sampled/AudioFormat$Encoding","<init>")=>{
                self.object_mut(this)?.data=Data::Text(self.text(first()?)?.to_owned());
                Null
            }
            ("javax/sound/sampled/AudioFormat","<init>")=>{
                let fields=["Encoding","SampleRate","SampleSizeInBits","Channels","FrameSize","FrameRate","BigEndian","Properties"];
                if m.descriptor.starts_with("(F"){
                    let bits=args[1].int()?;
                    let channels=args[2].int()?;
                    let size=if bits<0||channels<0{-1}else{bits.saturating_add(7).saturating_div(8).saturating_mul(channels)};
                    let encoding=self.named("javax/sound/sampled/AudioFormat$Encoding",if args[3].truth(){"PCM_SIGNED"}else{"PCM_UNSIGNED"})?;
                    for (key,v) in fields.iter().zip([encoding,args[0],args[1],args[2],Int(size),args[0],args[4]]){self.put(this,key,v)?;}
                }else{
                    for (key,&v) in fields.iter().zip(args){self.put(this,key,v)?;}
                }
                Null
            }
            ("javax/sound/sampled/AudioFormat","getEncoding"|"getSampleRate"|"getSampleSizeInBits"|"getChannels"|"getFrameSize"|"getFrameRate"|"isBigEndian")=>self.field(this,name.strip_prefix("get").unwrap_or(&name[2..])),
            ("java/net/Authenticator","<init>")=>Null,
            ("java/security/Provider","<init>")=>{
                self.object_mut(this)?.data=Data::Map(Vec::new());
                for (key,&v) in ["Name","Version","Info"].into_iter().zip(args){self.put(this,key,v)?;}
                Null
            }
            ("java/security/Provider","getName"|"getVersion"|"getInfo")=>self.field(this,&name[3..]),
            ("kotlin/jdk7/AutoCloseableKt","closeFinally")=>{
                let cause=arg(args,1)?;
                if first()?!=Null&&let Err(error)=self.virtual_call(first()?,"close","()V",&[]){
                    if cause==Null{return Err(error);}
                    let suppressed=self.exception_object(error)?;
                    self.virtual_call(cause,"addSuppressed","(Ljava/lang/Throwable;)V",&[suppressed])?;
                }
                Null
            }
            ("org/apache/commons/io/FileUtils","writeStringToFile")=>{
                let text=arg(args,1)?;
                let charset=args.get(2).and_then(|&v|self.text(v).ok()).unwrap_or("UTF-8");
                let bytes=if text==Null{Vec::new()}else{charset::encode(self.text(text)?,charset)?};
                let array=self.allocate("[B",Data::Bytes(bytes))?;
                let append=m.descriptor.ends_with("Z)V")&&args.last().is_some_and(|v|v.truth());
                return self.library(Member::new(m.class,"writeByteArrayToFile","(Ljava/io/File;[BZ)V"),this,&[first()?,array,append.into()]);
            }
            ("org/apache/commons/io/FileUtils","writeByteArrayToFile")=>{
                let path=self.private_path(self.principal,&self.file_path(first()?)?)?;
                let bytes=self.bytes(arg(args,1)?)?;
                let (start,len)=if args.len()>=4{(args[2].int()? as usize,args[3].int()? as usize)}else{(0,bytes.len())};
                let bytes=bytes.get(start..start.saturating_add(len)).ok_or_else(||Fault::new("java/lang/IndexOutOfBoundsException","byte range"))?.to_vec();
                let mut output=if m.descriptor.ends_with("Z)V")&&args.last().is_some_and(|v|v.truth())&&path.try_exists()?{self.read_file(&path)?}else{Vec::new()};
                output.extend_from_slice(&bytes);
                self.write_file(&path,&output)?;
                Null
            }
            ("org/apache/commons/io/FileUtils","copyInputStreamToFile")=>{
                let input=first()?;
                let copy=(||{
                    let path=self.private_path(self.principal,&self.file_path(arg(args,1)?)?)?;
                    let bytes=self.remaining_bytes(input)?;
                    self.write_file(&path,&bytes)
                })();
                let close=self.virtual_call(input,"close","()V",&[]);
                copy?;
                close?;
                Null
            }
            ("kotlin/jvm/internal/FunctionReferenceImpl","<init>")=>{
                let bound=m.descriptor.starts_with("(ILjava/lang/Object;");
                self.put(this,"arity",first()?)?;
                if bound{
                    let class=self.vm.heap.class(this)?.to_owned();
                    self.put(this,&format!("{class}.receiver"),arg(args,1)?)?;
                }
                for (key,&value) in ["owner","name","signature","flags"].into_iter().zip(args.iter().skip(1+usize::from(bound))){
                    self.put(this,key,value)?;
                }
                Null
            }
            ("kotlin/jvm/internal/FunctionReferenceImpl","getArity"|"getName"|"getSignature")=>self.field(this,match name{"getArity"=>"arity","getName"=>"name",_=>"signature"}),
            ("org/bukkit/plugin/SimplePluginManager","getEventListeners")=>{
                let class=self.text(first()?)?.to_owned();
                self.invoke(Member::new(&class,"getHandlerList","()Lorg/bukkit/event/HandlerList;"),None,&[],false)?
            }
            (class,"compareTo") if class.ends_with("/inject/spi/Message")=>{
                let other=first()?;
                let mut order=0;
                for getter in ["getSource","getMessage"]{
                    let left=self.virtual_call(this,getter,"()Ljava/lang/String;",&[])?;
                    let right=self.virtual_call(other,getter,"()Ljava/lang/String;",&[])?;
                    order=strings::compare_strings(self.text(left)?,self.text(right)?);
                    if order!=0{break;}
                }
                Int(order)
            }
            ("java/nio/file/Path"|"java/lang/Comparable","compareTo") if self.vm.heap.class(this)?=="java/nio/file/Path"=>{
                if self.vm.heap.class(first()?)?!="java/nio/file/Path"{return Err(Fault::new("java/lang/ClassCastException","expected Path"));}
                Int(self.text(this)?.cmp(self.text(first()?)?) as i32)
            }
            ("kotlin/jvm/internal/Intrinsics","areEqual")=>self.java_equals(first()?,arg(args,1)?)?.into(),
            ("kotlin/jvm/internal/Intrinsics","checkNotNullParameter"|"checkParameterIsNotNull"|"checkNotNullExpressionValue"|"checkExpressionValueIsNotNull"|"checkNotNull"|"checkReturnedValueIsNotNull"|"checkFieldIsNotNull")=>{
                if first()?==Null{
                    let kind=match name{
                        "checkParameterIsNotNull"=>"java/lang/IllegalArgumentException",
                        "checkExpressionValueIsNotNull"|"checkReturnedValueIsNotNull"|"checkFieldIsNotNull"=>"java/lang/IllegalStateException",
                        _=>"java/lang/NullPointerException",
                    };
                    let label=args.get(1).and_then(|&v|self.text(v).ok()).unwrap_or_default();
                    let message=match name{
                        "checkNotNullParameter"|"checkParameterIsNotNull"=>format!("Parameter specified as non-null is null: parameter {label}"),
                        "checkNotNull"=>label.to_owned(),
                        _=>format!("{label} must not be null"),
                    };
                    return Err(Fault::new(kind,message));
                }
                Null
            }
            (unicode_blocks::SCRIPT,"of")=>self.unicode_script(unicode_blocks::script_of(first()?.int()?)?)?,
            (unicode_blocks::SCRIPT,"values")=>{
                let scripts=unicode_blocks::SCRIPTS.iter().map(|name|self.unicode_script(name)).collect::<Result<_>>()?;
                self.allocate("[Ljava/lang/Character$UnicodeScript;",Data::Values(scripts))?
            }
            (unicode_blocks::SCRIPT,"forName")=>{
                let name=self.text(first()?)?.to_ascii_uppercase();
                self.unicode_script(unicode_blocks::script_name(&name))?
            }
            (unicode_blocks::SCRIPT,"valueOf")=>self.unicode_script(&self.text(first()?)?.to_owned())?,
            ("com/mojang/brigadier/context/ParsedArgument","getResult")=>self.field(this,"result"),
            ("com/mojang/brigadier/context/ParsedArgument","getRange")=>self.field(this,"range"),
            ("kotlin/io/FilesKt","writeText$default"|"writeText")=>{
                let path=self.file_path(first()?)?;
                let charset=if name=="writeText$default"&&arg(args,3)?.int()?&2!=0{"UTF-8"}else{self.text(arg(args,2)?)?};
                let bytes=charset::encode(self.text(arg(args,1)?)?,charset)?;
                self.write_file(&path,&bytes)?;
                Null
            }
            ("org/apache/commons/io/IOUtils","toString") if m.descriptor.starts_with("(Ljava/net/URL;")=>{
                let stream=self.virtual_call(first()?,"openStream","()Ljava/io/InputStream;",&[])?;
                let bytes=self.remaining_bytes(stream);
                self.virtual_call(stream,"close","()V",&[])?;
                let encoding=args.get(1).and_then(|&v|self.text(v).ok()).unwrap_or("UTF-8");
                self.string(charset::decode(&bytes?,encoding)?)?
            }
            ("org/apache/commons/io/FilenameUtils","getExtension"|"getBaseName"|"removeExtension")=>{
                if first()?==Null{Null}else{
                    let leaf=self.text(first()?)?.rsplit(['/', '\\']).next().unwrap_or_default();
                    let parts=leaf.rsplit_once('.');
                    let text=if name=="removeExtension"{
                        let path=self.text(first()?)?;
                        parts.map_or(path,|(_,ext)|&path[..path.len()-ext.len()-1])
                    }else if name=="getBaseName"{parts.map_or(leaf,|(base,_)|base)}else{parts.map_or("",|(_,ext)|ext)};
                    self.string(text.to_owned())?
                }
            }
            ("com/google/common/collect/ObjectArrays","concat") |
            ("org/apache/commons/lang/ArrayUtils"|"org/apache/commons/lang3/ArrayUtils","addAll") if args.len()>=2=>{
                let (a,b)=(args[0],args[1]);
                if name=="concat"&&(a==Null||b==Null){return Err(Fault::null());}
                if a==Null&&b==Null{Null}else{
                    let ty=if name=="concat"{crate::vm::array_type(self.text(arg(args,2)?)?)}else{self.vm.heap.class(if a==Null{b}else{a})?.to_owned()};
                    let n=if a==Null{0}else{self.object(a)?.data.array_len()?};
                    let count=if b==Null{0}else{self.object(b)?.data.array_len()?};
                    let array=self.array(&ty,&[Int((n+count) as i32)])?;
                    if n!=0{self.array_copy(a,0,array,0,n)?;}
                    if count!=0{self.array_copy(b,0,array,n,count)?;}
                    array
                }
            }
            (ty, _) if ty.starts_with("com/google/gson/") && !assignable(ty,"java/lang/Throwable") =>
                return self.gson(m, this, args),
            ("java/lang/System","mapLibraryName")=>{
                let name=self.text(first()?)?;
                self.string(format!("{}{}{}",std::env::consts::DLL_PREFIX,name,std::env::consts::DLL_SUFFIX))?
            }
            ("java/lang/System"|"java/lang/Runtime","load"|"loadLibrary")=>{
                let name=self.text(first()?)?;
                return Err(Fault::new("java/lang/UnsatisfiedLinkError",format!("native library loading is unavailable: {name}")));
            }
            ("java/lang/System"|"java/lang/Runtime","gc")=>{self.vm.heap.request_gc();Null}
            ("java/lang/System","exit")|("java/lang/Runtime","exit"|"halt")=>return Err(Fault::new("java/lang/SecurityException","plugin cannot stop the server")),
            ("java/lang/Runtime", "getRuntime") => self.named(m.class, "Calcite")?,
            ("java/lang/Runtime","addShutdownHook"|"removeShutdownHook")=>{
                let hook=first()?;
                if hook==Null {return Err(Fault::null());}
                if self.field(hook,"task")!=Null{return Err(Fault::new("java/lang/IllegalArgumentException","thread already started"));}
                let hooks=&mut self.vm.plugins[self.owner].shutdown_hooks;
                if let Some(index)=hooks.iter().position(|&value|value==hook){
                    if m.name=="addShutdownHook"{return Err(Fault::new("java/lang/IllegalArgumentException","hook already registered"));}
                    hooks.remove(index);
                    true.into()
                }else if m.name=="addShutdownHook"{
                    hooks.push(hook);
                    Null
                }else{false.into()}
            }
            ("java/lang/Runtime", "availableProcessors") => Int(netty::pool::available_processors()),
            ("java/lang/Runtime", "maxMemory" | "freeMemory" | "totalMemory") => {
                let (max, allocated, free) = self.vm.heap.memory();
                Long(match name { "maxMemory" => max, "freeMemory" => free, _ => allocated })
            }
            ("java/lang/Runtime", "version") => self.named("java/lang/Runtime$Version", "25")?,
            ("java/lang/Runtime$Version","version")=>{
                let major=self.boxed("java/lang/Integer",Int(25))?;
                let list=self.list(vec![major])?;
                self.put(list,"immutable",true.into())?;
                list
            }
            ("java/lang/Runtime$Version", "feature" | "major") => Int(25),
            ("java/lang/Enum", "valueOf") => {
                let class = self.text(first()?)?.to_owned();
                let name = self.text(arg(args, 1)?)?.to_owned();
                let descriptor = format!("L{class};");
                let entry = Member::new(&class, &name, &descriptor);
                let owner=self.object(first()?)?.owner;
                self.in_loader(owner,|exec|exec.static_field(entry,None)).map_err(|_| Fault::new("java/lang/IllegalArgumentException",
                    format!("No enum constant {class}.{name}")))?
            }
            ("java/lang/Enum", "<init>") => {
                self.put(this, "name", first()?)?;
                self.put(this, "ordinal", arg(args, 1)?)?;
                Null
            }
            _ => return self.object_library(m, this, args),
        };
        Ok(Some(result))
    }

    fn object_library(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Long, Null};
        let name = m.name;
        let first = || arg(args, 0);
        let result = match (m.class, name) {
            ("java/lang/Object" | "java/lang/Record" | "java/io/OutputStream" | "java/io/InputStream"
                | "java/io/Reader" | "java/io/Writer", "<init>") => Null,
            (_, "wait") if this!=Null=>{
                let millis = args.first().copied().unwrap_or(Long(0)).long()?;
                let nanos = args.get(1).copied().unwrap_or(Int(0)).int()?;
                if self.vm.stopping && self.active_worker().is_none() && millis >= 0
                    && (0..1_000_000).contains(&nanos) && self.step_worker(0)?
                {
                    return Ok(Some(Null));
                }
                return self.monitor_wait(this, millis, nanos).map(Some);
            }
            (_, "notify"|"notifyAll") if this!=Null=>{
                self.monitor_notify(this,name=="notifyAll")?;
                Null
            }
            (_,"equals"|"hashCode"|"toString") if this!=Null&&self.vm.heap.class(this)?==crate::api::CHUNK_POS=>{
                return self.api(Member::new(crate::api::CHUNK_POS,m.name,m.descriptor),this,args);
            }
            (_,"equals"|"hashCode"|"toString") if this!=Null&&crate::api::nbt::tag_class(self.vm.heap.class(this)?)=>return self.nbt_api(m,this,args),
            (_,"equals"|"hashCode"|"toString") if this!=Null&&network::tls::value_identity(self.vm.heap.class(this)?)=>return self.tls_configuration(m,this,args),
            (_,"equals"|"hashCode") if this!=Null&&self.is_instance(this,configurate::TOKEN)?=>{
                return self.configurate(Member::new(configurate::TOKEN,m.name,m.descriptor),this,args);
            }
            (_,"equals"|"hashCode") if self.vm.heap.class(this).ok()==Some(jars::ATTRIBUTE_NAME)=>{
                if name=="hashCode"{Int(calcite_java_core::string_hash(&self.text(this)?.to_ascii_uppercase()))}
                else{(self.vm.heap.class(first()?).ok()==Some(jars::ATTRIBUTE_NAME)&&self.text(this)?.eq_ignore_ascii_case(self.text(first()?)?)).into()}
            }
            (_, "equals") if this != Null && args.len() == 1 => self.value_equals(this, first()?)?.into(),
            (_, "hashCode") if this != Null && args.is_empty() => {
                let object = self.object(this)?;
                Int(match &object.data {
                    _ if object.class.as_ref()==time::DURATION=>{
                        let seconds=self.field(this,"seconds").long()?;
                        ((seconds^(seconds>>32)) as i32).wrapping_add(self.field(this,"nano").int()?.wrapping_mul(51))
                    }
                    _ if object.class.as_ref()==time::PERIOD=>self.field(this,"Years").int()?
                        .wrapping_add(self.field(this,"Months").int()?.rotate_left(8))
                        .wrapping_add(self.field(this,"Days").int()?.rotate_left(16)),
                    Data::Text(s) => calcite_java_core::string_hash(s),
                    Data::Id(id) => calcite_java_core::hash::uuid_hash(*id),
                    Data::Empty if self.position_key(this).is_some()=>self.position_key(this).unwrap_or_default().into_iter().fold(3i32,|sum,n|sum.wrapping_mul(19).wrapping_add((n^(n>>32)) as i32)),
                    Data::Item(item)=>calcite_java_core::string_hash(&item.kind).wrapping_mul(31).wrapping_add(item.amount),
                    _ if object.class.as_ref()=="org/bukkit/Color"||object.class.as_ref()=="java/awt/Color"=>self.field(this,"value").int()?,
                    Data::Map(_) if collections::assignable(&object.class,"java/util/Map")=>self.collection_hash(this)?,
                    Data::Values(_) if collections::assignable(&object.class,"java/util/Set")=>self.collection_hash(this)?,
                    Data::Values(_) if collections::assignable(&object.class,"java/util/List")=>self.array_hash(this,false,0)?,
                    _ if numbers::is_number(&object.class)||matches!(&*object.class,"java/lang/Boolean"|"java/lang/Character")=>{
                        let desc=if &*object.class=="java/lang/Boolean"{"Z"}else{"I"};
                        self.component_hash(self.field(this,"value"),desc)?
                    }
                    _ => this.index()? as i32,
                })
            }
            ("java/util/StringJoiner",_)=>return self.string_joiner(m,this,args),
            (handles::ELEMENT,"toString")=>return self.handles(m,this,args),
            (crate::api::CHAT_COLOR|crate::api::BUNGEE_COLOR,"toString")=>self.string(self.text(this)?.to_owned())?,
            (_,"toString") if this!=Null&&args.is_empty()&&self.vm.heap.class(this)?==crate::api::VELOCITY_PROTOCOL=>{
                return self.api(Member::new(crate::api::VELOCITY_PROTOCOL,m.name,m.descriptor),this,args);
            }
            (_, "toString") if this != Null && args.is_empty() => {
                if m.class == "java/lang/Object" {
                    let class = self.vm.heap.class(this)?.replace('/', ".");
                    self.string(format!("{class}@{:x}", this.index()?))?
                } else if let Some(value) = self.object(this)?.get("name") {
                    value
                } else {
                    let text = self.describe(this, "")?;
                    self.string(text)?
                }
            }
            (crate::api::BUNGEE_COLOR,"name"|"ordinal")=>return self.api(m,this,args),
            (_, "name") if this != Null && self.object(this)?.get("name").is_some() => self.field(this, "name"),
            (_, "getDeclaringClass") if this != Null && self.field(this,"ordinal")!=Null => self.enum_class(this)?,
            (_, "compareTo") if this != Null && self.field(this,"ordinal")!=Null => {
                let other = first()?;
                if self.enum_class(this)?!=self.enum_class(other)? {
                    return Err(Fault::new("java/lang/ClassCastException","distinct enum types"));
                }
                Int(self.field(this,"ordinal").int()?.wrapping_sub(self.field(other,"ordinal").int()?))
            }
            (_, "ordinal") if this != Null && self.object(this)?.get("ordinal").is_some() => self.field(this, "ordinal"),
            ("java/lang/CharSequence"|"java/lang/Appendable",_) if self.vm.heap.class(this).ok()==Some("java/nio/CharBuffer")=>return self.byte_buffer(m,this,args),
            (STRING | "java/lang/StringBuilder" | "java/lang/StringBuffer" | "java/lang/CharSequence", _) =>
                return self.strings(m, this, args),
            ("java/lang/Math" | "java/lang/StrictMath" | "java/lang/Character", _) =>
                return self.numbers(m, this, args),
            ("java/lang/Object", _) => return Ok(None),
            ("java/util/List" | "java/util/ArrayList" | "java/util/Map" | "java/util/HashMap"
                | "java/util/LinkedHashMap" | "java/util/Set" | "java/util/HashSet" | "java/util/LinkedHashSet"
                | "java/util/Iterator" | "java/util/Collection" | "java/util/Collections" | "java/util/Arrays"
                | "java/util/Optional" | "java/util/Random", _) => return self.collections(m, this, args),
            ("java/lang/ref/Cleaner","create")=>{
                let cleaner=self.new_object(m.class)?;
                let queue=self.allocate("java/lang/ref/ReferenceQueue",Data::Values(Vec::new()))?;
                self.put(cleaner,"queue",queue)?;
                if let Some(&factory)=args.first(){self.object(factory)?;self.put(cleaner,"threadFactory",factory)?;}
                cleaner
            }
            ("java/lang/ref/Cleaner","register")=>{
                let referent=first()?;
                let action=arg(args,1)?;
                self.object(referent)?;
                self.object(action)?;
                let cleanable=self.new_object("java/lang/ref/Cleaner$Cleanable")?;
                self.put(cleanable,"weakValues",true.into())?;
                self.put(cleanable,"weakReferent",referent)?;
                self.put(cleanable,"action",action)?;
                self.vm.heap.cleanables.insert(cleanable.index()?,self.principal);
                cleanable
            }
            ("java/lang/ref/Cleaner$Cleanable","clean")=>{
                if self.vm.heap.cleanables.remove(&this.index()?).is_some(){
                    let action=self.field(this,"action");
                    self.put(this,"action",Null)?;
                    self.put(this,"weakReferent",Null)?;
                    self.virtual_call(action,"run","()V",&[])?;
                }
                Null
            }
            ("java/lang/ref/ReferenceQueue","<init>")=>{self.object_mut(this)?.data=Data::Values(Vec::new());Null}
            ("java/lang/ref/ReferenceQueue","poll"|"remove")=>{
                if m.name=="remove"{
                    let millis=args.first().map_or(Ok(0),|millis|millis.long())?;
                    if millis<0{return Err(Fault::new("java/lang/IllegalArgumentException","negative timeout"));}
                    let delay=if millis==0{None}else{Some(crate::api::scheduler::time_ticks("MILLISECONDS",millis)?)};
                    self.await_queue(this,delay)?;
                }
                let values=self.vm.heap.values_mut(this)?;
                if values.is_empty(){Null}else{
                    let reference=values.remove(0);
                    self.put(reference,"enqueued",false.into())?;
                    reference
                }
            }
            ("java/lang/ref/WeakReference"|"java/lang/ref/SoftReference"|"java/lang/ref/PhantomReference"|"java/lang/ref/Reference",method)=>match method{
                "<init>"=>{
                    self.put(this,"weakReferent",first()?)?;
                    self.put(this,if m.class.ends_with("SoftReference"){"softValues"}else{"weakValues"},true.into())?;
                    if let Some(&queue)=args.get(1){self.put(this,"referenceQueue",queue)?;}
                    Null
                }
                "get" if m.class.ends_with("PhantomReference")=>Null,
                "get"=>self.field(this,"weakReferent"),
                "clear"=>{self.put(this,"weakReferent",Null)?;Null}
                "enqueue"=>self.vm.heap.enqueue_reference(this)?.into(),
                "refersTo"=>(self.field(this,"weakReferent")==first()?).into(),
                "isEnqueued"=>self.field(this,"enqueued").truth().into(),
                "reachabilityFence"=>Null,
                _=>return Ok(None)
            },
            ("java/util/Base64"|"java/util/Base64$Encoder"|"java/util/Base64$Decoder",_)=>return self.base64(m,this,args),
            ("java/lang/System", "currentTimeMillis") => Long(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64),
            ("java/lang/System", "nanoTime") => Long(monotonic_nanos()),
            ("java/lang/System", "identityHashCode") => Int(first()?.index().map_or(0, |i| i as i32)),
            ("java/lang/Boolean","logicalAnd"|"logicalOr"|"logicalXor")=>{
                let a=first()?.truth();
                let b=arg(args,1)?.truth();
                match name{"logicalAnd"=>a&&b,"logicalOr"=>a||b,_=>a!=b}.into()
            }
            ("java/lang/Boolean", "getBoolean") => {
                let v = self.virtual_property(self.text(first()?)?);
                v.is_some_and(|s| s.eq_ignore_ascii_case("true")).into()
            }
            ("java/lang/System","getProperties"|"setProperties"|"getProperty"|"setProperty"|"clearProperty")=>self.system_property(m,args)?,
            ("java/security/Permissions"|"java/security/PermissionCollection",_)=>match name{
                "<init>"=>{self.object_mut(this)?.data=Data::Values(Vec::new());Null}
                "setReadOnly"=>{self.put(this,"readOnly",true.into())?;Null}
                "isReadOnly"=>self.field(this,"readOnly").truth().into(),
                "add"=>{
                    if self.field(this,"readOnly").truth(){return Err(Fault::new("java/lang/SecurityException","read-only permissions"));}
                    self.object(first()?)?;
                    self.add_element(this,first()?,true)?;
                    Null
                }
                "elements"=>self.enumeration(self.vm.heap.values(this)?.into_owned())?,
                "implies"=>{
                    let mut granted=false;
                    for permission in self.vm.heap.values(this)?.into_owned(){
                        if self.virtual_call(permission,"implies","(Ljava/security/Permission;)Z",&[first()?])?.truth(){granted=true;break;}
                    }
                    granted.into()
                }
                _=>return Ok(None),
            },
            ("java/lang/RuntimePermission"|"java/security/BasicPermission"|"java/security/Permission",_)=>{
                match name{
                    "<init>"=>{
                        let value=first()?;
                        if self.text(value)?.is_empty(){return Err(Fault::new("java/lang/IllegalArgumentException","empty permission name"));}
                        self.put(this,"name",value)?;
                        Null
                    }
                    "getName"=>self.field(this,"name"),
                    "getActions"=>self.string("")?,
                    "hashCode"=>return self.library(Member::new(STRING,"hashCode","()I"),self.field(this,"name"),&[]),
                    "implies"|"equals"=>{
                        let other=first()?;
                        if other==Null||self.vm.heap.class(other)?!=self.vm.heap.class(this)?{Int(0)}else{
                            let own=self.text(self.field(this,"name"))?;
                            let target=self.text(self.field(other,"name"))?;
                            (own==target||name=="implies"&&(own=="*"||own.strip_suffix('*').is_some_and(|prefix|prefix.ends_with('.')&&target.starts_with(prefix)&&target.len()>prefix.len()))).into()
                        }
                    }
                    _=>return Ok(None),
                }
            }
            ("java/security/MessageDigest"|"java/util/HexFormat",_)=>return self.digests(m,this,args),
            ("java/security/AccessControlContext", "<init>") if m.descriptor == "([Ljava/security/ProtectionDomain;)V" => {
                let domains = self.copy_object(first()?, "[Ljava/security/ProtectionDomain;")?;
                self.put(this, "domains", domains)?;
                self.put(this, "principal", Int(self.principal as i32))?;
                Null
            }
            ("java/security/AccessController","getContext")=>{
                let context=self.new_object("java/security/AccessControlContext")?;
                self.put(context,"principal",Int(self.principal as i32))?;
                context
            }
            ("java/security/AccessController","doPrivileged"|"doPrivilegedWithCombiner")=>{
                self.virtual_call(first()?,"run","()Ljava/lang/Object;",&[])?
            }
            ("java/lang/System","getLogger")=>self.named("java/lang/System$Logger",&self.text(first()?)?.to_owned())?,
            ("java/lang/System", "getSecurityManager" | "console") => Null,
            ("java/lang/System", "getenv") if args.is_empty() => self.empty_collection("Ljava/util/Map;")?,
            ("java/lang/System", "getenv") => Null,
            ("java/lang/System", "lineSeparator") => self.string("\n")?,
            ("java/lang/Package", "getName") => self.string(self.text(this)?.to_owned())?,
            (loaders::PAPER | loaders::PLUGIN_LOADER | "java/lang/ClassLoader" | "java/net/URLClassLoader" | "java/security/SecureClassLoader"
                | "java/lang/Package", _) => return self.loaders(m, this, args),
            ("java/security/ProtectionDomain", "<init>") => {
                self.put(this,"code",first()?)?;
                self.put(this,"permissions",arg(args,1)?)?;
                self.put(this,"loader",args.get(2).copied().unwrap_or(Null))?;
                self.put(this,"principals",args.get(3).copied().unwrap_or(Null))?;
                Null
            }
            ("java/security/ProtectionDomain", "getCodeSource") => self.field(this,"code"),
            ("java/security/ProtectionDomain", "getPermissions") => self.field(this,"permissions"),
            ("java/security/ProtectionDomain", "getClassLoader") => self.field(this,"loader"),
            ("java/security/ProtectionDomain", "getPrincipals") => {
                let principals=self.field(this,"principals");
                let entries=if principals==Null{Vec::new()}else{self.vm.heap.values(principals)?.into_owned()};
                self.allocate(m.result(),Data::Values(entries))?
            }
            ("java/security/CodeSource", "getLocation") => self.field(this,"location"),
            (datagram::SOCKET|datagram::PACKET,_)=>return self.java_datagram(m,this,args),
            (network::socket::SOCKET|network::socket::FACTORY|network::socket::CONTEXT,_)=>return self.socket_api(m,this,args),
            ("java/net/HttpCookie"|"java/net/CookieHandler"|network::cookies::MANAGER|network::cookies::STORE,_)=>return self.cookies(m,this,args),
            ("java/net/ProxySelector","<init>")=>Null,
            ("java/net/ProxySelector","getDefault"|"setDefault")=>{
                let loader=self.loader_object(self.principal)?;
                if name=="setDefault"{self.put(loader,"proxySelector",first()?)?;Null}else{self.field(loader,"proxySelector")}
            }
            ("java/net/Proxy","type")=>self.named("java/net/Proxy$Type",&self.text(this)?.to_owned())?,
            ("java/net/Proxy","address") if self.text(this)?=="DIRECT"=>Null,
            (random::SPLIT|"java/util/random/RandomGenerator"|"java/util/random/RandomGenerator$SplittableGenerator",_) if self.vm.heap.class(this).ok()==Some(random::SPLIT)=>return self.split_random(m,this,args),
            (random::RANDOM,_)=>return self.secure_random(m,this,args),
            (class,_) if cipher::native(class)=>return self.cipher(m,this,args),
            (class,_) if signature::native(class)=>return self.signature(m,this,args),
            (class,_) if network::tls::native(class)=>return self.tls_configuration(m,this,args),
            ("java/net/SocketAddress","<init>") if args.is_empty()=>Null,
            ("java/net/NetworkInterface"|"io/netty/util/NetUtil"|"java/net/InetSocketAddress"|"java/net/InetAddress"|"java/net/Inet4Address"|"java/net/Inet6Address",_)=>return self.address_api(m,this,args),
            (uri::URL,"openConnection") | ("java/net/URLConnection"|"java/net/HttpURLConnection"|"javax/net/ssl/HttpsURLConnection"|"java/net/JarURLConnection",_) => return self.url_connection(m,this,args),
            (uri::URL,"openStream") if self.field(this,"resource")==Null&&!self.text(this)?.starts_with("file:")&&!self.text(this)?.starts_with("jar:") => return self.url_connection(m,this,args),
            (ty,_) if ty==network::client::SUBSCRIPTION||ty.starts_with("java/net/http/")=>return self.http_client(m,this,args),
            (uri::URL | uri::URI | "java/net/IDN" | "java/net/URLDecoder" | "java/net/URLEncoder",_)=>return self.uri_api(m,this,args),
            ("java/text/Normalizer","normalize"|"isNormalized") => {
                use unicode_normalization::UnicodeNormalization;
                let input=self.text(first()?)?;
                let normalized:String=match self.text(arg(args,1)?)? {
                    "NFC"=>input.nfc().collect(),
                    "NFD"=>input.nfd().collect(),
                    "NFKC"=>input.nfkc().collect(),
                    "NFKD"=>input.nfkd().collect(),
                    _=>return Err(Fault::new("java/lang/IllegalArgumentException","invalid normalization form")),
                };
                if m.name=="normalize"{self.string(normalized)?}else{(input==normalized).into()}
            }
            ("java/text/MessageFormat","<init>"|"applyPattern")=>{self.put(this,"pattern",arg(args,0)?)?;Null}
            (format::ITERATOR|"java/text/CharacterIterator",_)=>return self.attributed_iterator(m,this,args),
            ("java/text/MessageFormat"|"java/text/Format","formatToCharacterIterator") if self.vm.heap.class(this).ok()==Some("java/text/MessageFormat")=>
                self.message_format(self.field(this,"pattern"),first()?,true)?,
            ("java/text/MessageFormat","format")=>{
                let (pattern,items)=if this==Null{(arg(args,0)?,arg(args,1)?)}else{(self.field(this,"pattern"),arg(args,0)?)};
                let text=self.message_format(pattern,items,false)?;
                if args.len()==3{
                    let buffer=arg(args,1)?;
                    self.virtual_call(buffer,"append","(Ljava/lang/String;)Ljava/lang/StringBuffer;",&[text])?;
                    buffer
                }else{text}
            }
            (number_format::COMPACT | "java/text/NumberFormat" | "java/text/ParsePosition" | "java/text/DecimalFormat" | "java/text/DecimalFormatSymbols", _) => return self.number_format(m,this,args),
            ("java/text/Format", _) if matches!(self.vm.heap.class(this).ok(),Some("java/text/DecimalFormat"|number_format::COMPACT)) => return self.number_format(m,this,args),
            (ty, _) if time::sql_date(ty) || ty.starts_with("java/time/") || ty.starts_with("java/text/") || matches!(ty,"java/util/Date"|"java/util/TimeZone"|"java/util/GregorianCalendar"|"java/util/Calendar") =>
                return self.time_api(m, this, args),
            (ty, _) if ty.starts_with("java/lang/invoke/") || ty.starts_with("java/lang/Stack") =>
                return self.handles(m, this, args),
            (ty, _) if ty.starts_with("java/lang/reflect/")&&!ty.ends_with("Exception") => return self.reflected_call(m, this, args),
            ("java/lang/Module",_)=>return self.module_api(m,this,args),
            ("java/lang/ClassValue",_)=>return self.class_value(m,this,args),
            ("java/lang/Class", _) => return self.reflection(m, this, args),
            ("java/util/Objects", "checkIndex" | "checkFromIndexSize" | "checkFromToIndex") => {
                let number = |i| match arg(args, i)? {
                    Int(value) => Ok(i64::from(value)),
                    other => other.long(),
                };
                let start = number(0)?;
                let second = number(1)?;
                let valid = start >= 0 && match name {
                    "checkIndex" => start < second,
                    "checkFromToIndex" => start <= second && second <= number(2)?,
                    _ => {
                        let length = number(2)?;
                        second >= 0 && start.checked_add(second).is_some_and(|end| end <= length)
                    }
                };
                if !valid { return Err(io::index_error()); }
                first()?
            }
            ("java/util/Objects", "requireNonNull" | "requireNonNullElse" | "requireNonNullElseGet") => {
                let value = first()?;
                if value!=Null {value} else {
                    let fallback=match name{
                        "requireNonNullElse"=>arg(args,1)?,
                        "requireNonNullElseGet"=>self.virtual_call(arg(args,1)?,"get","()Ljava/lang/Object;",&[])?,
                        _=>{
                            let message=match args.get(1).copied(){
                                Some(supplier) if supplier!=Null&&m.descriptor.contains("Ljava/util/function/Supplier;")=>
                                    self.virtual_call(supplier,"get","()Ljava/lang/Object;",&[])?,
                                other=>other.unwrap_or(Null),
                            };
                            return Err(Fault::new("java/lang/NullPointerException",self.text(message).unwrap_or("null")));
                        }
                    };
                    if fallback==Null{return Err(Fault::new("java/lang/NullPointerException",if name=="requireNonNullElse"{"defaultObj"}else{"supplier.get()"}));}
                    fallback
                }
            }
            (locale::LOCALE|locale::BUILDER,_)=>return self.locale_api(m,this,args),
            ("java/util/Objects", "nonNull" | "isNull") => ((first()? == Null) == (name == "isNull")).into(),
            ("java/util/Objects","hash")=>Int(self.array_hash(first()?,false,0)?),
            ("java/util/Objects","hashCode") if this==Null=>Int(self.component_hash(first()?,"Ljava/lang/Object;")?),
            ("java/util/Objects","deepEquals")=>self.arrays_equal(first()?,arg(args,1)?,true,0)?.into(),
            ("java/util/Objects", "equals") => self.java_equals(first()?, arg(args, 1)?)?.into(),
            ("java/util/Objects", "toString") => {
                if first()? == Null && args.len() == 2 { args[1] } else {
                    let text = self.describe(first()?, "")?;
                    self.string(text)?
                }
            }
            ("java/util/EventObject","<init>")=>{
                if first()?==Null{return Err(Fault::new("java/lang/IllegalArgumentException","null source"));}
                self.put(this,"source",first()?)?;
                Null
            }
            ("java/util/EventObject","getSource")=>self.field(this,"source"),
            ("java/util/IntSummaryStatistics"|"java/util/LongSummaryStatistics",_)=>return self.integral_statistics(m,this,args),
            ("java/util/DoubleSummaryStatistics",_)=>return self.double_statistics(m,this,args),
            ("java/util/Scanner",_)=>return self.scanner(m,this,args),
            ("java/util/BitSet", _) => return self.bit_set(m,this,args),
            ("java/util/UUID", _) => return self.uuid_method(m, this, args),
            ("net/kyori/adventure/text/logger/slf4j/ComponentLogger"
                | "org/bukkit/plugin/PluginLogger" | "java/util/logging/Logger" | "java/lang/System$Logger" | "org/slf4j/Logger"
                | "io/netty/util/internal/logging/InternalLogger" | logging::LOGGER_API | logging::CORE_LOGGER | logging::NOP, _) => return self.logger(m, this, args),
            (class,_) if class.starts_with("java/util/logging/")=>return self.log_api(m,this,args),
            (strings::WORDS_LANG|strings::WORDS_TEXT|strings::WORDS_LEGACY,_)=>return self.word_utils(m,args),
            ("org/apache/commons/lang/Validate"|"org/apache/commons/lang3/Validate","notNull"|"notEmpty"|"isTrue")=>{
                let value=first()?;
                if value==Null || m.name=="isTrue" && !value.truth() || m.name=="notEmpty" && self.lang3_empty(value)?{
                    let class=if m.class.contains("lang3") && m.name=="notNull"{"java/lang/NullPointerException"}else{"java/lang/IllegalArgumentException"};
                    let message=args.get(1).and_then(|&v|self.text(v).ok()).unwrap_or("validation failed");
                    return Err(Fault::new(class,message));
                }
                if m.result()=="V"{Null}else{value}
            }
            ("org/apache/logging/log4j/util/Strings","isEmpty"|"isNotEmpty"|"isBlank"|"isNotBlank") |
            (lang3::NUMBERS | lang3::LEGACY_NUMBERS, _) => return self.number_utils(m, args),
            (lang3::STRING_UTILS|"org/apache/commons/lang/StringUtils",_)=>return self.string_utils(m,args),
            (lang3::ENUM_UTILS,_)=>return self.enum_utils(m,args),
            (lang3::EXCEPTION_UTILS,_)=>return self.exception_utils(m,args),
            (lang3::OBJECT_UTILS,_)=>return self.object_utils(m,args),
            ("io/netty/util/internal/logging/InternalLoggerFactory","getInstance") |
            ("org/slf4j/LoggerFactory" | "org/slf4j/ILoggerFactory" | "com/mojang/logging/LogUtils", "getLogger") => {
                let kind = crate::vm::reference_type(m.result()).ok_or_else(|| Fault::missing(&m))?;
                self.named(kind, &self.vm.plugins[self.owner].info.name.clone())?
            }
            ("org/slf4j/LoggerFactory"|"org/slf4j/spi/SLF4JServiceProvider","getILoggerFactory")=>self.named("org/slf4j/ILoggerFactory","server")?,
            ("org/slf4j/MarkerFactory"|"org/slf4j/IMarkerFactory","getMarker"|"getDetachedMarker")=>{
                let name=self.text(first()?)?.to_owned();
                if m.name=="getMarker"{self.named("org/slf4j/Marker",&name)?}
                else{self.allocate("org/slf4j/Marker",Data::Text(name))?}
            }
            ("org/slf4j/Marker","getName")=>self.string(self.text(this)?.to_owned())?,
            ("org/slf4j/LoggerFactory","getProvider")=>self.named("org/slf4j/spi/SLF4JServiceProvider","server")?,
            ("org/slf4j/spi/SLF4JServiceProvider","getMarkerFactory"|"getMDCAdapter")=>{
                let name=if m.name=="getMarkerFactory"{"org/slf4j/helpers/BasicMarkerFactory"}else{"org/slf4j/helpers/BasicMDCAdapter"};
                let provider=self.loader_object(self.owner)?;
                let existing=self.field(provider,name);
                if existing!=Null{existing}else{
                    let factory=self.new_object(name)?;
                    self.invoke(Member::new(name,"<init>","()V"),Some(factory),&[],true)?;
                    self.put(provider,name,factory)?;
                    factory
                }
            }
            ("java/sql/DriverManager","getLogWriter"|"getLogStream")=>Null,
            (ty,"getSQLState") if ty.starts_with("java/sql/")&&ty.ends_with("Exception")=>self.field(this,"sqlState"),
            (ty,"getErrorCode") if ty.starts_with("java/sql/")&&ty.ends_with("Exception")=>self.field(this,"errorCode").int().map(Int).unwrap_or(Int(0)),
            (ty,"getNextException") if ty.starts_with("java/sql/")&&ty.ends_with("Exception")=>self.field(this,"nextException"),
            (ty,"setNextException") if ty.starts_with("java/sql/")&&ty.ends_with("Exception")=>{
                let mut current=this;
                while self.field(current,"nextException")!=Null{self.charge(1)?;current=self.field(current,"nextException");}
                self.put(current,"nextException",first()?)?;
                Null
            }
            (ty, "<init>") if ty.ends_with("Exception") || ty.ends_with("Error") || ty == "java/lang/Throwable" => {
                if let Some(&item) = args.first() {
                    let message = self.describe(item, "")?;
                    self.object_mut(this)?.data = Data::Text(message);
                    if ty.starts_with("java/sql/")&&m.descriptor.starts_with("(Ljava/lang/String;Ljava/lang/String;"){
                        self.put(this,"sqlState",arg(args,1)?)?;
                        if let Some(&Int(code))=args.get(2){self.put(this,"errorCode",Int(code))?;}
                    }
                    if let Some((_,&cause))=m.arguments().zip(args).find(|(ty,_)|*ty=="Ljava/lang/Throwable;"){self.put(this,"cause",cause)?;}
                }
                Null
            }
            ("java/lang/reflect/InvocationTargetException","getTargetException")=>self.field(this,"cause"),
            (ty, "printStackTrace" | "getCause" | "initCause" | "addSuppressed" | "getSuppressed" | "getStackTrace" | "setStackTrace")
                if assignable(ty, "java/lang/Throwable") || ty == "java/lang/Throwable" => {
                match name {
                    "getCause" => self.field(this,"cause"),
                    "initCause" => { self.put(this,"cause",first()?)?; this }
                    "setStackTrace" => {
                        self.put(this,"stackTrace",first()?)?;
                        Null
                    }
                    "getStackTrace" if self.field(this,"stackTrace") != Null => self.field(this,"stackTrace"),
                    "getStackTrace" => {
                        let frames = self.exception_frames(this)?;
                        self.allocate("[Ljava/lang/StackTraceElement;",Data::Values(frames))?
                    }
                    "getSuppressed"=>{
                        let suppressed=self.vm.heap.values(self.field(this,"suppressed")).unwrap_or_default().to_vec();
                        self.allocate("[Ljava/lang/Throwable;",Data::Values(suppressed))?
                    }
                    "addSuppressed" => {
                        if first()?==this{return Err(Fault::new("java/lang/IllegalArgumentException","self-suppression is not permitted"));}
                        if first()?==Null{return Err(Fault::null());}
                        let previous = self.field(this,"suppressed");
                        let mut all = self.vm.heap.values(previous).unwrap_or_default().to_vec();
                        all.push(first()?);
                        let list = self.list(all)?;
                        self.put(this, "suppressed", list)?;
                        Null
                    }
                    _ => {
                        let text=self.throwable_text(this)?;
                        if let Some(&target)=args.first(){
                            let message=self.string(text)?;
                            self.virtual_call(target,"println","(Ljava/lang/String;)V",&[message])?;
                        }else{self.log(Log::Error,&text);}
                        Null
                    }
                }
            }
            (ty, "getMessage" | "getLocalizedMessage") if assignable(ty, "java/lang/Throwable") || ty == "java/lang/Throwable" => {
                match self.object(this)?.string().map(str::to_owned) {
                    Some(text) => self.string(text)?,
                    None => Null,
                }
            }
            (regex::PATTERN | regex::MATCHER | "java/util/regex/MatchResult", _) => return self.regex_api(m, this, args),
            (unicode_blocks::CLASS,"of"|"forName")=>self.char_block(arg(args,0)?)?,
            ("java/lang/Boolean", _) =>
                return self.numbers(m, this, args),
            ("java/lang/Number","<init>") if args.is_empty()=>Null,
            (ty, _) if numbers::is_number(ty) => return self.numbers(m, this, args),
            (ty, _) if ty.starts_with("java/nio/charset/") => return self.charset_api(m,this,args),
            (ty,_) if matches!(ty,"java/nio/ByteOrder"|"java/nio/Buffer")||binary::element(ty).is_some()=>return self.byte_buffer(m,this,args),
            ("java/io/DataInputStream","<init>") if matches!(self.object(arg(args,0)?)?.data,Data::Bytes(_))=>{
                return self.io(Member::new("java/io/FilterInputStream",m.name,m.descriptor),this,args);
            }
            ("java/io/DataInputStream"|"java/io/DataInput",_) if self.field(this,"in")!=Null=>{
                return self.io(m,self.field(this,"in"),args);
            }
            (ty, _) if ty.starts_with("java/io/") || matches!(ty,"java/security/DigestInputStream"|"java/security/DigestOutputStream"|io::zlib::INFLATER|io::zlib::DEFLATER|"java/util/zip/GZIPInputStream"|io::compression::GZIP|io::compression::DEFLATE|"java/util/zip/InflaterInputStream") || ty.starts_with("java/nio/file/") || ty.starts_with("java/nio/channels/") || ty == "java/lang/AutoCloseable" =>
                return self.io(m, this, args),
            (ty, _) if ty.starts_with("java/util/") || collections::fastutil(ty).is_some() || ty == "java/lang/Iterable" || ty == "java/lang/System" =>
                return self.collections(m, this, args),
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
