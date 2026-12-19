use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use super::{arg, netty, proxy};
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

const FACTORY: &str = "java/lang/management/ManagementFactory";
const RUNTIME: &str = "java/lang/management/RuntimeMXBean";
const MEMORY: &str = "java/lang/management/MemoryMXBean";
const USAGE: &str = "java/lang/management/MemoryUsage";
const POOL: &str = "java/lang/management/MemoryPoolMXBean";
const MEMORY_TYPE: &str = "java/lang/management/MemoryType";
const GC: &str = "java/lang/management/GarbageCollectorMXBean";
const THREAD: &str = "java/lang/management/ThreadMXBean";
const SUN_THREAD: &str = "com/sun/management/ThreadMXBean";
const THREAD_INFO: &str = "java/lang/management/ThreadInfo";
const THREAD_STATE: &str = "java/lang/Thread$State";
const OS: &str = "java/lang/management/OperatingSystemMXBean";
const SUN_OS: &str = "com/sun/management/OperatingSystemMXBean";
const GC_NOTIFY: &str = "com/sun/management/GarbageCollectionNotificationInfo";
const GC_INFO: &str = "com/sun/management/GcInfo";
const MBEAN_SERVER: &str = "javax/management/MBeanServer";
const MBEAN_CONN: &str = "javax/management/MBeanServerConnection";
const OBJECT_NAME: &str = "javax/management/ObjectName";
const OBJECT_INSTANCE: &str = "javax/management/ObjectInstance";
const JMX: &str = "javax/management/JMX";
const PROXY_HANDLER: &str = "javax/management/JMX$ProxyHandler";
const EMITTER: &str = "javax/management/NotificationEmitter";
const LISTENER: &str = "javax/management/NotificationListener";
const NOTIFICATION: &str = "javax/management/Notification";
const LISTENER_NOT_FOUND: &str = "javax/management/ListenerNotFoundException";
const COMPOSITE_DATA: &str = "javax/management/openmbean/CompositeData";

pub(super) fn native(class: &str) -> bool {
    matches!(
        class,
        FACTORY
            | RUNTIME
            | MEMORY
            | USAGE
            | POOL
            | GC
            | THREAD
            | SUN_THREAD
            | THREAD_INFO
            | OS
            | SUN_OS
            | GC_NOTIFY
            | GC_INFO
            | MBEAN_SERVER
            | MBEAN_CONN
            | OBJECT_NAME
            | OBJECT_INSTANCE
            | JMX
            | PROXY_HANDLER
            | EMITTER
            | LISTENER
            | NOTIFICATION
            | LISTENER_NOT_FOUND
            | COMPOSITE_DATA
    )
}

pub(super) fn assignable(name: &str, target: &str) -> bool {
    matches!(
        (name, target),
        (GC, EMITTER)
            | (GC | RUNTIME | MEMORY | THREAD | SUN_THREAD | OS | SUN_OS | POOL, "java/lang/management/PlatformManagedObject")
            | (THREAD | SUN_THREAD, THREAD | SUN_THREAD)
            | (OS | SUN_OS, OS | SUN_OS)
            | (MBEAN_SERVER, MBEAN_CONN)
            | (PROXY_HANDLER, "java/lang/reflect/InvocationHandler")
            | (
                LISTENER_NOT_FOUND,
                "java/lang/Exception" | "java/lang/Throwable" | "javax/management/OperationsException" | "javax/management/JMException"
            )
    )
}

fn start_epoch_ms() -> i64 {
    static START: OnceLock<i64> = OnceLock::new();
    *START.get_or_init(|| {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis().min(i64::MAX as u128) as i64);
        now.saturating_sub(super::monotonic_nanos() / 1_000_000)
    })
}

fn proc_kb_field(path: &str, key: &str) -> Option<i64> {
    let text = std::fs::read_to_string(path).ok()?;
    let line = text.lines().find(|line| line.starts_with(key))?;
    let rest = line.strip_prefix(key)?;
    let kb = rest.split_whitespace().next()?.parse::<i64>().ok()?;
    Some(kb.saturating_mul(1024))
}

fn system_load_average() -> f64 {
    std::fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
        .unwrap_or(-1.0)
}

fn system_cpu_load() -> f64 {
    let avg = system_load_average();
    if avg < 0.0 {
        return 0.0;
    }
    let cpus = netty::pool::available_processors().max(1) as f64;
    (avg / cpus).clamp(0.0, 1.0)
}

fn process_cpu_load() -> f64 {
    let Ok(stat) = std::fs::read_to_string("/proc/self/stat") else {
        return 0.0;
    };
    let Some((_, tail)) = stat.rsplit_once(')') else {
        return 0.0;
    };
    let fields: Vec<&str> = tail.split_whitespace().collect();
    let (Some(utime), Some(stime), Some(start)) = (
        fields.get(11).and_then(|v| v.parse::<f64>().ok()),
        fields.get(12).and_then(|v| v.parse::<f64>().ok()),
        fields.get(19).and_then(|v| v.parse::<f64>().ok()),
    ) else {
        return 0.0;
    };
    let uptime = std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
        .unwrap_or(0.0);
    let elapsed = (uptime * 100.0 - start).max(1.0);
    let cpus = netty::pool::available_processors().max(1) as f64;
    ((utime + stime) / (elapsed * cpus)).clamp(0.0, 1.0)
}

fn os_metric(name: &str) -> Option<Value> {
    Some(match name {
        "getSystemCpuLoad" | "getCpuLoad" => Value::Double(system_cpu_load()),
        "getProcessCpuLoad" => Value::Double(process_cpu_load()),
        "getTotalPhysicalMemorySize" | "getTotalMemorySize" => {
            Value::Long(proc_kb_field("/proc/meminfo", "MemTotal:").unwrap_or(0))
        }
        "getFreePhysicalMemorySize" | "getFreeMemorySize" => Value::Long(
            proc_kb_field("/proc/meminfo", "MemAvailable:")
                .or_else(|| proc_kb_field("/proc/meminfo", "MemFree:"))
                .unwrap_or(0),
        ),
        "getTotalSwapSpaceSize" => Value::Long(proc_kb_field("/proc/meminfo", "SwapTotal:").unwrap_or(0)),
        "getFreeSwapSpaceSize" => Value::Long(proc_kb_field("/proc/meminfo", "SwapFree:").unwrap_or(0)),
        "getCommittedVirtualMemorySize" => Value::Long(proc_kb_field("/proc/self/status", "VmSize:").unwrap_or(0)),
        "getSystemLoadAverage" => Value::Double(system_load_average()),
        "getAvailableProcessors" => Value::Int(netty::pool::available_processors()),
        _ => return None,
    })
}

fn boxed_primitive_name(value: Value) -> Option<&'static str> {
    match value {
        Value::Double(_) => Some("java/lang/Double"),
        Value::Long(_) => Some("java/lang/Long"),
        Value::Int(_) => Some("java/lang/Integer"),
        _ => None,
    }
}

impl Execution<'_> {
    fn new_usage(&mut self, init: i64, used: i64, committed: i64, max: i64) -> Result<Value> {
        let usage = self.new_object(USAGE)?;
        self.put(usage, "init", Value::Long(init))?;
        self.put(usage, "used", Value::Long(used))?;
        self.put(usage, "committed", Value::Long(committed))?;
        self.put(usage, "max", Value::Long(max))?;
        Ok(usage)
    }

    fn memory_usage(&mut self, heap: bool) -> Result<Value> {
        let (max, allocated, free) = self.vm.heap.memory();
        if heap {
            self.new_usage(allocated, allocated.saturating_sub(free), allocated, max)
        } else {
            self.new_usage(0, 0, 0, -1)
        }
    }

    fn thread_info_value(&mut self, id: i64) -> Result<Value> {
        let info = self.new_object(THREAD_INFO)?;
        self.put(info, "id", Value::Long(id))?;
        let name = self.string(if id == 1 { "Server thread".into() } else { format!("Worker {id}") })?;
        self.put(info, "name", name)?;
        Ok(info)
    }

    pub(super) fn management(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Long, Null};
        let first = || arg(args, 0);
        let result = match (m.class, m.name) {
            (FACTORY, "getPlatformMXBean") if args.len()==1 => {
                let bean=match self.text(first()?)?{
                    RUNTIME=>RUNTIME,
                    MEMORY=>MEMORY,
                    THREAD|SUN_THREAD=>SUN_THREAD,
                    OS|SUN_OS=>SUN_OS,
                    _=>return Err(Fault::new("java/lang/IllegalArgumentException","not a singleton platform MXBean")),
                };
                self.named(bean,"Calcite")?
            }
            (FACTORY, "getPlatformMBeanServer") => self.named(MBEAN_SERVER, "platform")?,
            (FACTORY, "getRuntimeMXBean") => self.named(RUNTIME, "Calcite")?,
            (FACTORY, "getMemoryMXBean") => self.named(MEMORY, "Calcite")?,
            (FACTORY, "getMemoryPoolMXBeans") => {
                let pool = self.named(POOL, "Calcite Heap")?;
                self.list(vec![pool])?
            }
            (FACTORY, "getGarbageCollectorMXBeans") => {
                let gc = self.named(GC, "Calcite GC")?;
                self.list(vec![gc])?
            }
            (FACTORY, "getThreadMXBean") => self.named(SUN_THREAD, "Calcite")?,
            (FACTORY, "getOperatingSystemMXBean") => self.named(SUN_OS, "Calcite")?,
            (RUNTIME, "getSystemProperties") => {
                let properties=self.system_properties()?;
                let entries=self.pairs(properties)?.iter().copied().filter(|&(k,v)|{
                    self.vm.heap.class(k).ok()==Some("java/lang/String")&&self.vm.heap.class(v).ok()==Some("java/lang/String")
                }).collect();
                self.allocate("java/util/HashMap",Data::Map(entries))?
            }
            (RUNTIME, "getInputArguments") => self.list(Vec::new())?,
            (RUNTIME, "getVmName" | "getVmVendor") => self.string("Calcite")?,
            (RUNTIME, "getVmVersion" | "getSpecVersion") => self.string("25")?,
            (RUNTIME, "getUptime") => Long(super::monotonic_nanos() / 1_000_000),
            (RUNTIME, "getStartTime") => Long(start_epoch_ms()),
            (RUNTIME, "getName") => self.string("1@calcite")?,
            (MEMORY, "getHeapMemoryUsage") => self.memory_usage(true)?,
            (MEMORY, "getNonHeapMemoryUsage") => self.memory_usage(false)?,
            (USAGE, "<init>") => {
                self.put(this, "init", first()?)?;
                self.put(this, "used", arg(args, 1)?)?;
                self.put(this, "committed", arg(args, 2)?)?;
                self.put(this, "max", arg(args, 3)?)?;
                Null
            }
            (USAGE, "getInit" | "getUsed" | "getCommitted" | "getMax") => {
                let key = match m.name {
                    "getInit" => "init",
                    "getUsed" => "used",
                    "getCommitted" => "committed",
                    _ => "max",
                };
                self.field(this, key)
            }
            (POOL, "getName") => self.string(self.text(this)?.to_owned())?,
            (POOL, "getType") => self.enum_value(MEMORY_TYPE, "HEAP")?,
            (POOL, "getUsage" | "getCollectionUsage" | "getPeakUsage") => self.memory_usage(true)?,
            (POOL, "isValid") => true.into(),
            (POOL, "isUsageThresholdSupported" | "isCollectionUsageThresholdSupported") => false.into(),
            (GC | EMITTER, "getName") => self.string(self.text(this)?.to_owned())?,
            (GC | EMITTER, "getCollectionCount" | "getCollectionTime") => Long(0),
            (GC | EMITTER, "addNotificationListener" | "removeNotificationListener") => Null,
            (THREAD | SUN_THREAD, "getAllThreadIds") => self.allocate("[J", Data::Values(vec![Long(1)]))?,
            (THREAD | SUN_THREAD, "getThreadInfo") => {
                let id_arg = first()?;
                if let Long(id) = id_arg {
                    self.thread_info_value(id)?
                } else {
                    let ids = self.vm.heap.values(id_arg)?.to_vec();
                    let mut infos = Vec::with_capacity(ids.len());
                    for id in ids {
                        infos.push(self.thread_info_value(id.long()?)?);
                    }
                    self.allocate(&format!("[L{THREAD_INFO};"), Data::Values(infos))?
                }
            }
            (THREAD | SUN_THREAD, "dumpAllThreads") => {
                let info = self.thread_info_value(1)?;
                self.allocate(&format!("[L{THREAD_INFO};"), Data::Values(vec![info]))?
            }
            (THREAD|SUN_THREAD,"setThreadCpuTimeEnabled")=>{self.put(this,"cpuTimeEnabled",arg(args,0)?)?;Value::Null}
            (THREAD|SUN_THREAD,"isThreadCpuTimeEnabled")=>self.field(this,"cpuTimeEnabled").truth().into(),
            (THREAD|SUN_THREAD,"isThreadCpuTimeSupported"|"isCurrentThreadCpuTimeSupported"|"isThreadAllocatedMemorySupported")=>false.into(),
            (THREAD | SUN_THREAD, "setThreadAllocatedMemoryEnabled") => Null,
            (THREAD | SUN_THREAD, "getThreadAllocatedBytes") => {
                let len = self.vm.heap.values(first()?)?.len();
                self.allocate("[J", Data::Values(vec![Long(0); len]))?
            }
            (THREAD_INFO, "getThreadId") => self.field(this, "id"),
            (THREAD_INFO, "getThreadName") => self.field(this, "name"),
            (THREAD_INFO, "getThreadState") => self.enum_value(THREAD_STATE, "RUNNABLE")?,
            (THREAD_INFO, "getStackTrace") => self.allocate("[Ljava/lang/StackTraceElement;", Data::Values(Vec::new()))?,
            (OS | SUN_OS, "getName") => self.string(std::env::consts::OS)?,
            (OS | SUN_OS, "getArch") => self.string(std::env::consts::ARCH)?,
            (OS | SUN_OS, "getVersion") => {
                let ver = std::fs::read_to_string("/proc/sys/kernel/osrelease")
                    .ok()
                    .map(|v| v.trim().to_owned())
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| std::env::consts::OS.to_owned());
                self.string(ver)?
            }
            (OS | SUN_OS, name) => match os_metric(name) {
                Some(v) => v,
                None => return Ok(None),
            },
            (OBJECT_NAME, "<init>") => {
                let text = self.text(first()?)?.to_owned();
                self.object_mut(this)?.data = Data::Text(text);
                Null
            }
            (OBJECT_NAME, "getInstance") => self.named(OBJECT_NAME, &self.text(first()?)?.to_owned())?,
            (OBJECT_NAME, "toString" | "getCanonicalName") => self.string(self.text(this)?.to_owned())?,
            (OBJECT_NAME, "equals") => {
                let other = first()?;
                (other != Null
                    && self.vm.heap.class(other).ok() == Some(OBJECT_NAME)
                    && self.text(other).ok() == self.text(this).ok())
                    .into()
            }
            (OBJECT_NAME, "hashCode") => Int(calcite_java_core::string_hash(self.text(this)?)),
            (MBEAN_SERVER | MBEAN_CONN, "registerMBean") => {
                let instance = self.new_object(OBJECT_INSTANCE)?;
                self.put(instance, "name", arg(args, 1)?)?;
                instance
            }
            (JMX, "newMXBeanProxy") => {
                let obj_name = self.text(arg(args, 1)?).unwrap_or("jmx").to_owned();
                let iface = arg(args, 2)?;
                let interfaces = self.allocate("[Ljava/lang/Class;", Data::Values(vec![iface]))?;
                let handler = self.named(PROXY_HANDLER, &obj_name)?;
                let p = self.new_object(proxy::PROXY)?;
                self.put(p, "interfaces", interfaces)?;
                self.put(p, "handler", handler)?;
                p
            }
            (PROXY_HANDLER, "invoke") => {
                let method = arg(args, 1)?;
                let method_name = self.text(self.field(method, "name"))?.to_owned();
                match method_name.as_str() {
                    "toString" => self.string(self.text(this)?.to_owned())?,
                    "hashCode" => self.boxed("java/lang/Integer", Int(this.index()? as i32))?,
                    "equals" => {
                        let eq = arg(args, 2)
                            .ok()
                            .and_then(|arr| self.vm.heap.values(arr).ok()?.first().copied())
                            .is_some_and(|other| other == arg(args, 0).unwrap_or(Null));
                        self.boxed("java/lang/Boolean", eq.into())?
                    }
                    name => {
                        let os = Member::new(SUN_OS, name, "");
                        let value = self.management(os, Null, &[])?.ok_or_else(|| Fault::missing(&os))?;
                        match boxed_primitive_name(value) {
                            Some(wrapper) => self.boxed(wrapper, value)?,
                            None => value,
                        }
                    }
                }
            }
            (LISTENER_NOT_FOUND, "<init>") => {
                if let Some(&msg) = args.first() && msg != Null {
                    let text = self.describe(msg, "")?;
                    self.object_mut(this)?.data = Data::Text(text);
                }
                Null
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
