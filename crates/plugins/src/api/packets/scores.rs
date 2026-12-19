use calcite_protocol::play::{NumberFormat, ObjectiveDisplay};
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use crate::{EntityPacket, message_tag};

pub(super) const CRITERIA: &str = "net/minecraft/world/scores/criteria/ObjectiveCriteria";
const OBJECTIVE: &str = "net/minecraft/world/scores/Objective";
const FORMAT: &str = "net/minecraft/network/chat/numbers/NumberFormat";
const FIXED: &str = "net/minecraft/network/chat/numbers/FixedFormat";
pub(super) const BLANK: &str = "net/minecraft/network/chat/numbers/BlankFormat";
pub(super) const SET: &str = "ClientboundSetObjectivePacket";
pub(super) const DISPLAY: &str = "ClientboundSetDisplayObjectivePacket";
pub(super) const SCORE: &str = "ClientboundSetScorePacket";
pub(super) const RESET: &str = "ClientboundResetScorePacket";

pub(super) fn native(name: &str) -> bool {
    matches!(name, CRITERIA | OBJECTIVE | FORMAT | FIXED | BLANK)
}

pub(super) fn assignable(name: &str, target: &str) -> bool {
    matches!(name, FIXED | BLANK) && target == FORMAT
}

impl Execution<'_> {
    pub(super) fn score_method(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::Null;
        let value = match (m.class, m.name) {
            (OBJECTIVE, "<init>") => {
                for (i, name) in ["Scoreboard", "Name", "Criteria", "DisplayName", "RenderType", "DisplayAutoUpdate", "NumberFormat"].iter().enumerate() {
                    self.put(this, name, arg(args, i)?)?;
                }
                Null
            }
            (OBJECTIVE, "setDisplayName" | "setRenderType" | "setNumberFormat" | "setDisplayAutoUpdate") => {
                self.put(this, &m.name[3..], arg(args, 0)?)?;
                Null
            }
            (OBJECTIVE, name) if name.starts_with("get") && self.object(this)?.get(&name[3..]).is_some() => self.field(this, &name[3..]),
            (FIXED, "<init>") => {
                self.put(this, "value", arg(args, 0)?)?;
                Null
            }
            (class, "<init>") if super::kind(class) == Some(SET) => {
                let objective = self.copy_object(arg(args, 0)?, OBJECTIVE)?;
                self.object_mut(this)?.data = Data::Values(vec![objective, arg(args, 1)?]);
                Null
            }
            (class, "getObjectiveName" | "getSlot" | "getMethod") if matches!(super::kind(class), Some(SET | DISPLAY)) => {
                let display = super::kind(class) == Some(DISPLAY);
                let values = self.vm.heap.values(this)?;
                if m.name == "getObjectiveName" {
                    self.field(arg(&values, usize::from(display))?, "Name")
                } else {
                    arg(&values, usize::from(!display))?
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }

    fn score_number_format(&mut self, value: Value) -> Result<Option<NumberFormat>> {
        if value == Value::Null { return Ok(None); }
        match self.vm.heap.class(value)? {
            BLANK => Ok(Some(NumberFormat::Blank)),
            FIXED => {
                let message = self.message(self.field(value, "value"))?;
                Ok(Some(NumberFormat::Fixed(message_tag(&message))))
            }
            _ => Err(Fault::invalid("unsupported score format")),
        }
    }

    pub(super) fn score_packet(&mut self, kind: &str, values: &[Value]) -> Result<EntityPacket> {
        let at = |i| arg(values, i);
        let text = |exec: &Execution<'_>, v| exec.packet_text(v).map(str::to_owned);
        Ok(match kind {
            SET => {
                let objective = at(0)?;
                let name = text(self, self.field(objective, "Name"))?;
                let display = ObjectiveDisplay {
                    display_name: message_tag(&self.message(self.field(objective, "DisplayName"))?),
                    render_type: self.field(self.field(objective, "RenderType"), "ordinal").int()?,
                    number_format: self.score_number_format(self.field(objective, "NumberFormat"))?,
                };
                EntityPacket::Objective(name, at(1)?.int()?, display)
            }
            DISPLAY => {
                let slot = self.field(at(0)?, "ordinal").int()?;
                let name = if at(1)? == Value::Null { String::new() } else { text(self, self.field(at(1)?, "Name"))? };
                EntityPacket::DisplayObjective(slot, name)
            }
            SCORE => {
                let value = self.field(at(3)?, "value");
                let display = if value == Value::Null { None } else { Some(self.message(value)?) };
                let format = self.score_number_format(self.field(at(4)?, "value"))?;
                EntityPacket::Score(text(self, at(0)?)?, text(self, at(1)?)?, at(2)?.int()?, display, format)
            }
            RESET => {
                let objective = if at(1)? == Value::Null { None } else { Some(text(self, at(1)?)?) };
                EntityPacket::ResetScore(text(self, at(0)?)?, objective)
            }
            _ => return Err(Fault::invalid("unknown score packet")),
        })
    }
}
