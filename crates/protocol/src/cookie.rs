use crate::reader::{DecodeError, Reader};

const MAX_PAYLOAD: usize = 5120;

pub fn read_response(reader: &mut Reader) -> Result<(String, Option<Vec<u8>>), DecodeError> {
    let key = reader.identifier()?;
    let value = if reader.bool()? {Some(reader.byte_array(MAX_PAYLOAD)?.to_vec())} else {None};
    Ok((key,value))
}
