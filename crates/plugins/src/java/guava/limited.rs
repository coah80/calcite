use super::{Execution, Fault, Member, Result, Value, arg};

pub(in crate::java) const LIMITED: &str = "com/google/common/io/ByteStreams$LimitedInputStream";

impl Execution<'_> {
    pub(in crate::java) fn limited_read(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::{Int, Long, Null};
        let input = self.field(this, "input");
        let left = self.field(this, "left").long()?;
        let n = match m.name {
            "read" => {
                if args.is_empty() && left == 0 {
                    return Ok(Some(Int(-1)));
                }
                let count = if args.is_empty() {
                    self.virtual_call(input, "read", "()I", &[])?.int()?
                } else {
                    let buffer = arg(args, 0)?;
                    let (offset, size) = if args.len() == 1 {
                        (Int(0), self.bytes(buffer)?.len() as i32)
                    } else {
                        (arg(args, 1)?, arg(args, 2)?.int()?)
                    };
                    if left == 0 && size > 0 {
                        return Ok(Some(Int(-1)));
                    }
                    self.virtual_call(
                        input,
                        "read",
                        "([BII)I",
                        &[buffer, offset, Int(i64::from(size).min(left) as i32)],
                    )?
                    .int()?
                };
                if count >= 0 {
                    self.put(
                        this,
                        "left",
                        Long(left - if args.is_empty() { 1 } else { i64::from(count) }),
                    )?;
                }
                Int(count)
            }
            "available" => Int(
                i64::from(self.virtual_call(input, "available", "()I", &[])?.int()?).min(left)
                    as i32,
            ),
            "skip" => {
                let skipped = self
                    .virtual_call(
                        input,
                        "skip",
                        "(J)J",
                        &[Long(left.min(arg(args, 0)?.long()?))],
                    )?
                    .long()?;
                self.put(this, "left", Long(left - skipped))?;
                Long(skipped)
            }
            "mark" => {
                self.virtual_call(input, m.name, m.descriptor, args)?;
                self.put(this, "marked", Long(left))?;
                Null
            }
            "reset" => {
                if self.field(this, "marked") == Null {
                    return Err(Fault::new("java/io/IOException", "mark not set"));
                }
                self.virtual_call(input, "reset", "()V", &[])?;
                self.put(this, "left", self.field(this, "marked"))?;
                Null
            }
            "close" | "markSupported" => self.virtual_call(input, m.name, m.descriptor, args)?,
            _ => {
                return self.io(
                    Member::new("java/io/InputStream", m.name, m.descriptor),
                    this,
                    args,
                );
            }
        };
        Ok(Some(n))
    }
}
