use crate::vm::{Execution,Member,Result,Value};

pub(super) const SYSTEM:&str="oshi/SystemInfo";
pub(super) const FFM:&str="oshi/ffm/SystemInfo";
pub(super) const HARDWARE:&str="oshi/hardware/HardwareAbstractionLayer";
pub(super) const CPU:&str="oshi/hardware/CentralProcessor";
pub(super) const IDENTIFIER:&str="oshi/hardware/CentralProcessor$ProcessorIdentifier";
pub(super) const OS:&str="oshi/software/os/OperatingSystem";
pub(super) const VERSION:&str="oshi/software/os/OperatingSystem$OSVersionInfo";

pub(super) fn native(class:&str)->bool{matches!(class,SYSTEM|FFM|HARDWARE|CPU|IDENTIFIER|OS|VERSION)}

fn cpu_property(key:&str)->String{
    std::fs::read_to_string("/proc/cpuinfo").ok()
        .and_then(|info|info.lines().filter_map(|v|v.split_once(':')).find(|(k,_)|k.trim()==key).map(|(_,v)|v.trim().to_owned()))
        .filter(|v|!v.is_empty()&&v.len()<=512)
        .unwrap_or_else(||if key=="model name"{std::env::consts::ARCH.to_owned()}else{"Unknown".into()})
}

fn version()->String{
    std::fs::read_to_string("/proc/sys/kernel/osrelease").ok().map(|v|v.trim().to_owned()).filter(|v|!v.is_empty()&&v.len()<=512).unwrap_or_else(||std::env::consts::OS.to_owned())
}

impl Execution<'_>{
    pub(super) fn system_info(&mut self,m:Member<'_>,this:Value)->Result<Option<Value>>{
        Ok(Some(match (m.class,m.name){
            (SYSTEM|FFM,"<init>")=>Value::Null,
            (SYSTEM|FFM,"getHardware")=>self.new_object(HARDWARE)?,
            (SYSTEM|FFM,"getOperatingSystem")=>self.new_object(OS)?,
            (HARDWARE,"getProcessor")=>self.new_object(CPU)?,
            (CPU,"getProcessorIdentifier")=>self.new_object(IDENTIFIER)?,
            (CPU,"getLogicalProcessorCount")=>Value::Int(std::thread::available_parallelism().map_or(1,|n|n.get()) as i32),
            (IDENTIFIER,"getName")=>self.string(cpu_property("model name"))?,
            (IDENTIFIER,"getVendor")=>self.string(cpu_property("vendor_id"))?,
            (IDENTIFIER,"isCpu64bit")=>cfg!(target_pointer_width="64").into(),
            (OS,"getFamily")=>self.string(std::env::consts::OS)?,
            (OS,"getVersionInfo")=>self.named(VERSION,&version())?,
            (VERSION,"toString"|"getVersion")=>self.string(self.text(this)?.to_owned())?,
            _=>return Ok(None)
        }))
    }
}
