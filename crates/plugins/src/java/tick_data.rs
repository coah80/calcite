use crate::api::MINECRAFT_SERVER;
use crate::vm::{Data, Execution, Member, Result, Value};

pub(super) const MANAGER: &str = "net/minecraft/server/ServerTickRateManager";
pub(super) const DATA: &str = "ca/spottedleaf/moonrise/common/time/TickData";
pub(super) const REPORT: &str = "ca/spottedleaf/moonrise/common/time/TickData$TickReportData";
pub(super) const AVERAGE: &str = "ca/spottedleaf/moonrise/common/time/TickData$SegmentedAverage";
const DESCRIPTOR: &str = "Lca/spottedleaf/moonrise/common/time/TickData;";
pub(super) const FIELDS: &[(&str, &str, u16)] = &[
    ("fuelValues","Lnet/minecraft/world/level/block/entity/FuelValues;",2),
    ("tickTimes5s", DESCRIPTOR, 17),
    ("tickTimes10s", DESCRIPTOR, 17),
    ("tickTimes1m", DESCRIPTOR, 17),
];

pub(super) fn native(class: &str) -> bool {
    matches!(
        class,
        MANAGER | DATA | REPORT | AVERAGE | "ca/spottedleaf/moonrise/common/time/TickTime"
    )
}

impl Execution<'_> {
    pub(super) fn tick_data_api(&mut self, m: Member<'_>, this: Value) -> Result<Option<Value>> {
        let value = match (m.class, m.name) {
            (MINECRAFT_SERVER, "tickRateManager") => self.named(MANAGER, "server")?,
            (MANAGER, "nanosecondsPerTick") => Value::Long(50_000_000),
            (DATA, "generateTickReport") => {
                let count = match self.text(this)? {
                    "tickTimes5s" => 100,
                    "tickTimes10s" => 200,
                    _ => 1200,
                };
                let samples = self.server()?.tick_times();
                let times = samples[samples.len().saturating_sub(count)..]
                    .iter()
                    .filter(|&&time| time != 0)
                    .map(|&time| Value::Long(time as i64))
                    .collect::<Vec<_>>();
                if times.is_empty() {
                    return Ok(Some(Value::Null));
                }
                let average = self.allocate(AVERAGE, Data::Values(times))?;
                let report = self.new_object(REPORT)?;
                self.put(report, "timePerTickData", average)?;
                report
            }
            (REPORT, "timePerTickData") => self.field(this, m.name),
            (AVERAGE, "rawData") => {
                self.allocate("[J", Data::Values(self.vm.heap.values(this)?.into_owned()))?
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }
}
