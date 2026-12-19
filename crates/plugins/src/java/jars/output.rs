use super::{Data, Execution, Fault, Member, Result, Value, arg, zip_error};
use crate::java::io::MAX_TRANSFER;
use std::io::{Cursor, Write};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

pub(in crate::java) const OUTPUT: &str = "java/util/zip/ZipOutputStream";

impl Execution<'_> {
    pub(in crate::java) fn zip_write(&mut self, stream: Value, bytes: &[u8]) -> Result<()> {
        let current = self.field(stream, "current");
        if current == Value::Null {
            return Err(zip_error("no current ZIP entry"));
        }
        let size = self.field(stream, "size").int()? as usize + bytes.len();
        if size > MAX_TRANSFER {
            return Err(zip_error("uncompressed archive exceeds transfer limit"));
        }
        self.put(stream, "size", Value::Int(size as i32))?;
        self.stream_write(current, bytes)
    }

    fn zip_finish(&mut self, stream: Value) -> Result<()> {
        if self.field(stream, "finished").truth() {
            return Ok(());
        }
        self.put(stream, "finished", true.into())?;
        self.put(stream, "current", Value::Null)?;
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let comment = self.field(stream, "comment");
        if comment != Value::Null {
            writer.set_comment(self.text(comment)?).map_err(zip_error)?;
        }
        let level = match self.field(stream, "level") {
            Value::Int(level) if level >= 0 => Some(i64::from(level)),
            _ => None,
        };
        for data in self.vm.heap.values(stream)?.to_vec() {
            let name = self.text(self.field(data, "name"))?;
            let options = if self.field(data, "method") == Value::Int(0) || level == Some(0) {
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored)
            } else {
                SimpleFileOptions::default()
                    .compression_method(CompressionMethod::Deflated)
                    .compression_level(level)
            };
            writer.start_file(name, options).map_err(zip_error)?;
            writer.write_all(self.bytes(data)?)?;
        }
        let output = writer.finish().map_err(zip_error)?.into_inner();
        self.vm.heap.values_mut(stream)?.clear();
        if output.len() > MAX_TRANSFER {
            return Err(zip_error("archive exceeds transfer limit"));
        }
        self.stream_write(self.field(stream, "out"), &output)
    }

    pub(in crate::java) fn zip_output(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        use Value::{Int, Null};
        if self.field(this, "closed").truth() {
            if m.name == "close" {
                return Ok(Some(Null));
            }
            return Err(Fault::new("java/io/IOException", "stream closed"));
        }
        let first = || arg(args, 0);
        match m.name {
            "<init>" => {
                self.object_mut(this)?.data = Data::Values(Vec::new());
                self.put(this, "out", first()?)?;
                self.put(this, "size", Int(0))?;
                self.put(this, "method", Int(8))?;
            }
            "putNextEntry" => {
                if self.field(this, "finished").truth() {
                    return Err(zip_error("archive already finished"));
                }
                let entry = first()?;
                let name = self.text(entry)?.to_owned();
                let size = self.field(this, "size").int()? as usize + name.len();
                if size > MAX_TRANSFER
                    || name.len() > 65535
                    || self.vm.heap.values(this)?.len() >= 65535
                {
                    return Err(zip_error("archive limit exceeded"));
                }
                let method = self.field(entry, "Method");
                let method = if method == Null {
                    self.field(this, "method")
                } else {
                    method
                };
                let data =
                    self.allocate("java/io/ByteArrayOutputStream", Data::Bytes(Vec::new()))?;
                let key = self.string(name)?;
                self.put(data, "name", key)?;
                self.put(data, "method", method)?;
                self.add_element(this, data, false)?;
                self.put(this, "size", Int(size as i32))?;
                self.put(this, "current", data)?;
            }
            "closeEntry" => self.put(this, "current", Null)?,
            "setMethod" => {
                if !matches!(first()?.int()?, 0 | 8) {
                    return Err(zip_error("invalid compression method"));
                }
                self.put(this, "method", first()?)?;
            }
            "setLevel" => {
                if !(-1..=9).contains(&first()?.int()?) {
                    return Err(Fault::new("java/lang/IllegalArgumentException", "invalid compression level"));
                }
                self.put(this, "level", first()?)?;
            }
            "setComment" => self.put(this, "comment", first()?)?,
            "write" => return self.io(m, this, args),
            "flush" => self.stream_flush(self.field(this, "out"))?,
            "finish" => self.zip_finish(this)?,
            "close" => {
                self.zip_finish(this)?;
                self.put(this, "closed", true.into())?;
                self.virtual_call(self.field(this, "out"), "close", "()V", &[])?;
            }
            _ => return Ok(None),
        }
        Ok(Some(Null))
    }
}
