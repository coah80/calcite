use super::arg;
use crate::api::scheduler::time_ticks;
use crate::vm::{Execution, Fault, Member, Result, Value};

const SWING: &str = "javax/swing/Timer";
const ACTION: &str = "java/awt/event/ActionEvent";
const WHEEL: &str = "io/netty/util/HashedWheelTimer";
const TIMER: &str = "io/netty/util/Timer";
const TIMEOUT: &str = "io/netty/util/Timeout";

pub(super) fn native(name: &str) -> bool {
    matches!(name, SWING | ACTION | WHEEL | TIMER | TIMEOUT)
}

pub(super) fn assignable(name: &str, target: &str) -> bool {
    matches!(
        (name, target),
        (WHEEL, TIMER) | (ACTION, "java/util/EventObject")
    )
}

impl Execution<'_> {
    fn timer_cancel(&mut self, action: Value) -> Result<bool> {
        let task = self.field(action, "scheduled");
        if task == Value::Null {
            return Ok(false);
        }
        self.put(action, "scheduled", Value::Null)?;
        self.cancel_task(self.field(task, "id").int()?)
    }

    pub(super) fn timer_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        let delay = |v: Value| {
            if v.int()? < 0 {
                Err(Fault::new(
                    "java/lang/IllegalArgumentException",
                    "negative timer delay",
                ))
            } else {
                Ok(v)
            }
        };
        let result = match (m.class, m.name) {
            (SWING, "<init>") => {
                let delay = delay(first()?)?;
                self.put(this, "Delay", delay)?;
                self.put(this, "InitialDelay", delay)?;
                self.put(this, "Repeats", true.into())?;
                self.put(this, "Coalesce", true.into())?;
                let listeners = self.list(
                    args.get(1)
                        .copied()
                        .filter(|v| *v != Null)
                        .into_iter()
                        .collect(),
                )?;
                self.put(this, "listeners", listeners)?;
                Null
            }
            (SWING, "setDelay" | "setInitialDelay") => {
                self.put(this, &m.name[3..], delay(first()?)?)?;
                Null
            }
            (SWING, "setRepeats" | "setCoalesce" | "setActionCommand") => {
                self.put(this, &m.name[3..], first()?)?;
                Null
            }
            (SWING, "getDelay" | "getInitialDelay" | "getActionCommand") => {
                self.field(this, &m.name[3..])
            }
            (SWING, "isRepeats" | "isCoalesce") => self.field(this, &m.name[2..]),
            (SWING, "addActionListener" | "removeActionListener") => {
                self.virtual_call(
                    self.field(this, "listeners"),
                    if m.name.starts_with("add") {
                        "add"
                    } else {
                        "remove"
                    },
                    "(Ljava/lang/Object;)Z",
                    args,
                )?;
                Null
            }
            (SWING, "start" | "restart") => {
                if m.name == "restart" {
                    self.timer_cancel(this)?;
                }
                if self.field(this, "scheduled") == Null {
                    let ticks = time_ticks(
                        "MILLISECONDS",
                        i64::from(self.field(this, "InitialDelay").int()?),
                    )?;
                    let task = self.defer(this, ticks.max(1), None)?;
                    self.put(this, "scheduled", task)?;
                }
                Null
            }
            (SWING, "stop") => {
                self.timer_cancel(this)?;
                Null
            }
            (SWING, "isRunning") => (self.field(this, "scheduled") != Null).into(),
            (SWING, "run") => {
                self.put(this, "scheduled", Null)?;
                if self.field(this, "Repeats").truth() {
                    let ticks =
                        time_ticks("MILLISECONDS", i64::from(self.field(this, "Delay").int()?))?;
                    let task = self.defer(this, ticks.max(1), None)?;
                    self.put(this, "scheduled", task)?;
                }
                let event = self.new_object(ACTION)?;
                self.put(event, "source", this)?;
                self.put(event, "command", self.field(this, "ActionCommand"))?;
                for listener in self
                    .vm
                    .heap
                    .values(self.field(this, "listeners"))?
                    .into_owned()
                    .into_iter()
                    .rev()
                {
                    self.virtual_call(
                        listener,
                        "actionPerformed",
                        "(Ljava/awt/event/ActionEvent;)V",
                        &[event],
                    )?;
                }
                Null
            }
            (ACTION, "getSource") => self.field(this, "source"),
            (ACTION, "getActionCommand") => self.field(this, "command"),
            (ACTION, "getID") => Int(1001),
            (WHEEL, "<init>") => {
                let pending = self.set(Vec::new())?;
                self.put(this, "pending", pending)?;
                Null
            }
            (WHEEL | TIMER, "start" | "newTimeout") => {
                if self.field(this, "stopped").truth() {
                    return Err(Fault::new(
                        "java/lang/IllegalStateException",
                        "timer stopped",
                    ));
                }
                if m.name == "start" {
                    return Ok(Some(Null));
                }
                let ticks = time_ticks(self.text(arg(args, 2)?)?, arg(args, 1)?.long()?)?;
                let timeout = self.new_object(TIMEOUT)?;
                self.put(timeout, "timer", this)?;
                self.put(timeout, "task", first()?)?;
                let task = self.defer(timeout, ticks.max(1), None)?;
                self.put(timeout, "scheduled", task)?;
                self.add_element(self.field(this, "pending"), timeout, true)?;
                timeout
            }
            (WHEEL, "pendingTimeouts") => {
                Value::Long(self.vm.heap.values(self.field(this, "pending"))?.len() as i64)
            }
            (WHEEL | TIMER, "stop") => {
                let pending = self.field(this, "pending");
                self.put(this, "stopped", true.into())?;
                let items = std::mem::take(self.vm.heap.values_mut(pending)?);
                for &timeout in &items {
                    self.timer_cancel(timeout)?;
                }
                self.set(items)?
            }
            (TIMEOUT, "timer" | "task") => self.field(this, m.name),
            (TIMEOUT, "isExpired" | "isCancelled") => self.field(this, m.name).truth().into(),
            (TIMEOUT, "cancel" | "run") => {
                let cancel = m.name == "cancel";
                if cancel && !self.timer_cancel(this)? {
                    return Ok(Some(false.into()));
                }
                let pending = self.field(self.field(this, "timer"), "pending");
                self.virtual_call(pending, "remove", "(Ljava/lang/Object;)Z", &[this])?;
                self.put(
                    this,
                    if cancel { "isCancelled" } else { "isExpired" },
                    true.into(),
                )?;
                if cancel {
                    true.into()
                } else {
                    self.put(this, "scheduled", Null)?;
                    self.virtual_call(
                        self.field(this, "task"),
                        "run",
                        "(Lio/netty/util/Timeout;)V",
                        &[this],
                    )?;
                    Null
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
