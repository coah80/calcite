use super::{Data, Execution, Fault, Member, Result, Value, arg};

pub(super) const LINKED: &str = "com/google/common/collect/LinkedHashMultiset";

impl Execution<'_> {
    pub(super) fn multiset(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let result = match m.name {
            "create" => {
                let set = self.allocate(LINKED, Data::Values(Vec::new()))?;
                if let Some(&source @ Value::Ref(_)) = args.first() {
                    for item in self.iterable_items(source)? {
                        self.multiset(
                            Member::new(LINKED, "add", "(Ljava/lang/Object;)Z"),
                            set,
                            &[item],
                        )?;
                    }
                }
                set
            }
            "elementSet" => {
                let values = self.set(Vec::new())?;
                for item in self.vm.heap.values(this)?.into_owned() {
                    self.add_element(values, item, true)?;
                }
                values
            }
            "count" | "add" | "remove" | "setCount" => {
                let key = arg(args, 0)?;
                let items = self.vm.heap.values(this)?.into_owned();
                self.charge(items.len())?;
                let mut start = items.len();
                let mut count = 0;
                for (i, &v) in items.iter().enumerate() {
                    if self.java_equals(key, v)? {
                        start = start.min(i);
                        count += 1;
                    } else if count != 0 {
                        break;
                    }
                }
                if m.name == "count" {
                    return Ok(Some(Int(count)));
                }
                let delta = if args.len() > 1 {
                    args[args.len() - 1].int()?
                } else {
                    1
                };
                if delta < 0 {
                    return Err(Fault::new(
                        "java/lang/IllegalArgumentException",
                        "negative occurrences",
                    ));
                }
                if args.len() == 3 && args[1].int()? != count {
                    return Ok(Some(false.into()));
                }
                let next = match m.name {
                    "add" => count.checked_add(delta).ok_or_else(|| {
                        Fault::new("java/lang/IllegalArgumentException", "count overflow")
                    })?,
                    "remove" => (count - delta).max(0),
                    _ => delta,
                };
                self.vm
                    .heap
                    .reserve((next - count).max(0) as usize * size_of::<Value>())?;
                self.vm.heap.values_mut(this)?.splice(
                    start..start + count as usize,
                    std::iter::repeat_n(key, next as usize),
                );
                if m.result() == "Z" {
                    (m.name != "remove" || count > 0).into()
                } else {
                    Int(count)
                }
            }
            "clear" => {
                self.vm.heap.values_mut(this)?.clear();
                Null
            }
            _ => {
                return self.collections(
                    Member::new("java/util/Collection", m.name, m.descriptor),
                    this,
                    args,
                );
            }
        };
        Ok(Some(result))
    }
}
