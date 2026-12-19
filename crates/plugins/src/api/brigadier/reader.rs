use calcite_brigadier::{BuiltIn, StringReader, SyntaxError};

use crate::java::arg;
use crate::vm::{Execution, Fault, Member, Result, Value};

pub(super) const READER: &str = "com/mojang/brigadier/StringReader";

fn error(e: SyntaxError<BuiltIn>) -> Fault {
    Fault::new(super::SYNTAX, format!("{:?}", e.message))
}

fn invalid() -> Fault {
    Fault::new(super::SYNTAX, "invalid string reader cursor")
}

pub(super) fn byte_offset(text: &str, n: i32) -> Result<usize> {
    if n < 0 { return Err(invalid()); }
    let n = n as usize;
    if text.is_ascii() { return (n <= text.len()).then_some(n).ok_or_else(invalid); }
    let mut offset = 0;
    for (i,c) in text.char_indices() {
        if offset == n { return Ok(i); }
        offset += c.len_utf16();
        if offset > n { return Err(invalid()); }
    }
    (offset == n).then_some(text.len()).ok_or_else(invalid)
}

impl Execution<'_> {
    pub(super) fn command_remaining(&self,reader:Value)->Result<&str>{
        let input=self.text(self.field(reader,"input"))?;
        let start=byte_offset(input,self.field(reader,"cursor").int()?)?;
        Ok(&input[start..])
    }

    pub(super) fn advance_command_reader(&mut self,reader:Value,length:usize)->Result<String>{
        let prefix=self.command_remaining(reader)?.get(..length).ok_or_else(invalid)?.to_owned();
        let cursor=self.field(reader,"cursor").int()?+prefix.encode_utf16().count() as i32;
        self.virtual_call(reader,"setCursor","(I)V",&[Value::Int(cursor)])?;
        Ok(prefix)
    }

    pub(super) fn read_identifier(&mut self,reader:Value)->Result<String>{
        let input=self.command_remaining(reader)?;
        let end=input.bytes().take_while(|c|c.is_ascii_lowercase()||c.is_ascii_digit()||b".-_/:".contains(c)).count();
        let token=&input[..end];
        let name=calcite_data::identifier::parse(token).filter(|_| !token.is_empty() && !token.ends_with(':'))
            .ok_or_else(||Fault::new(super::SYNTAX,"invalid resource identifier"))?;
        self.advance_command_reader(reader,end)?;
        Ok(name)
    }

    pub(super) fn read_custom_argument(&mut self, obj: Value, reader: &mut StringReader) -> Result<Value> {
        let input = self.string(reader.string())?;
        let instance = self.new_object(READER)?;
        self.put(instance, "input", input)?;
        self.put(instance, "cursor", Value::Int(reader.read_so_far().encode_utf16().count() as i32))?;
        let value = self.virtual_call(obj, "parse", "(Lcom/mojang/brigadier/StringReader;)Ljava/lang/Object;", &[instance])?;
        let pos = byte_offset(reader.string(), self.field(instance, "cursor").int()?)?;
        if pos < reader.cursor() { return Err(invalid()); }
        reader.set_cursor(pos);
        Ok(value)
    }

    pub(super) fn command_reader(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        if m.name == "<init>" {
            let source = first()?;
            let (input, cursor) = if self.vm.heap.class(source)? == READER {
                (self.field(source, "input"), self.field(source, "cursor"))
            } else { (source, Int(0)) };
            self.put(this, "input", input)?;
            self.put(this, "cursor", cursor)?;
            return Ok(Some(Null));
        }
        if this == Null {
            let ch = char::from_u32(first()?.int()? as u32).ok_or_else(invalid)?;
            return Ok(Some(match m.name {
                "isAllowedNumber" => StringReader::is_allowed_number(ch).into(),
                "isQuotedStringStart" => StringReader::is_quoted_string_start(ch).into(),
                "isAllowedInUnquotedString" => StringReader::is_allowed_in_unquoted_string(ch).into(),
                _ => return Ok(None),
            }));
        }
        let input = self.field(this, "input");
        let cursor = self.field(this, "cursor").int()?;
        let text = self.text(input)?;
        let n = text.encode_utf16().count() as i32;
        let mut reader = StringReader::new(text);
        reader.set_cursor(byte_offset(text,cursor)?);
        let value = match m.name {
            "getString" => input,
            "getCursor" => Int(cursor),
            "getRead" => return self.string(reader.read_so_far().to_owned()).map(Some),
            "getRemaining" => return self.string(reader.remaining().to_owned()).map(Some),
            "getTotalLength" => Int(n),
            "getRemainingLength" => Int(n - cursor),
            "setCursor" => { reader.set_cursor(byte_offset(text,first()?.int()?)?); Null }
            "canRead" => (n-cursor >= args.first().copied().unwrap_or(Int(1)).int()?).into(),
            "peek" | "read" => {
                let distance = args.first().copied().unwrap_or(Int(0)).int()?;
                let unit = reader.remaining().encode_utf16().nth(distance as usize).ok_or_else(invalid)?;
                if m.name == "read" { reader.skip(); }
                Int(i32::from(unit))
            }
            "skip" => { reader.skip(); Null }
            "skipWhitespace" => { reader.skip_whitespace(); Null }
            "readInt" => Int(reader.read_int().map_err(error)?),
            "readLong" => Value::Long(reader.read_long().map_err(error)?),
            "readFloat" => Value::Float(reader.read_float().map_err(error)?),
            "readDouble" => Value::Double(reader.read_double().map_err(error)?),
            "readBoolean" => reader.read_boolean().map_err(error)?.into(),
            "readString" | "readQuotedString" | "readUnquotedString" => {
                let s = match m.name {
                    "readUnquotedString" => reader.read_unquoted_string().to_owned(),
                    "readString" => reader.read_string().map_err(error)?,
                    _ => reader.read_quoted_string().map_err(error)?,
                };
                let next = reader.read_so_far().encode_utf16().count() as i32;
                self.put(this, "cursor", Int(next))?;
                return self.string(s).map(Some);
            }
            "expect" => {
                let c = char::from_u32(first()?.int()? as u32).ok_or_else(invalid)?;
                reader.expect(c).map_err(error)?;
                Null
            }
            _ => return Ok(None),
        };
        let next = reader.read_so_far().encode_utf16().count() as i32;
        if next != cursor { self.put(this, "cursor", Int(next))?; }
        Ok(Some(value))
    }
}
