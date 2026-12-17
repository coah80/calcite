use super::{MAX_BATCH, Reader, Result, complete, malformed};

fn item(input: &mut Reader<'_>) -> Result<(i16, u16)> {
    let id = input.u16().map_err(malformed)?.swap_bytes() as i16;
    let count = input.u16().map_err(malformed)?.swap_bytes();
    input.varint().map_err(malformed)?;
    if input.bool().map_err(malformed)? {
        input.varint().map_err(malformed)?;
    }
    input.varint().map_err(malformed)?;
    input.byte_array(MAX_BATCH).map_err(malformed)?;
    Ok((id, count))
}

fn container_name(input: &mut Reader<'_>) -> Result<()> {
    input.u8().map_err(malformed)?;
    if input.bool().map_err(malformed)? {
        input.bytes(4).map_err(malformed)?;
    }
    Ok(())
}

pub(super) fn updates(id: i32, input: &mut Reader<'_>) -> Result<Vec<String>> {
    let container = input.varint().map_err(malformed)?;
    let mut changes = Vec::new();
    let mut record = |slot, (kind, count)| {
        changes.push(format!("inventory {container} slot {slot} item {kind} x{count}"));
    };
    if id == 49 {
        for slot in 0..input.length(4096).map_err(malformed)? {
            record(slot, item(input)?);
        }
        container_name(input)?;
        item(input)?;
    } else {
        let slot = input.length(4096).map_err(malformed)?;
        if input.bool().map_err(malformed)? {
            container_name(input)?;
        }
        if input.bool().map_err(malformed)? {
            item(input)?;
        }
        record(slot, item(input)?);
    }
    complete(input)?;
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_slot_includes_the_stack_network_id_and_user_data() {
        let slot = [119, 0, 1, 6, 0, 0, 50, 1, 3, 0, 0, 1, 14, 0, 2, 0, 0];
        let changes = updates(50, &mut Reader::new(&slot)).unwrap();
        assert_eq!(changes, ["inventory 119 slot 0 item 306 x3"]);
        for len in 0..slot.len() {
            assert!(updates(50, &mut Reader::new(&slot[..len])).is_err());
        }
    }
}
