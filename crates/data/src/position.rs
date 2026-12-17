const HORIZONTAL_BITS: u32 = 26;
const VERTICAL_BITS: u32 = 64 - 2 * HORIZONTAL_BITS;
const HORIZONTAL_MASK: i64 = (1 << HORIZONTAL_BITS) - 1;
const VERTICAL_MASK: i64 = (1 << VERTICAL_BITS) - 1;

pub fn pack_block_position(x: i32, y: i32, z: i32) -> i64 {
    (i64::from(x) & HORIZONTAL_MASK) << (VERTICAL_BITS + HORIZONTAL_BITS)
        | (i64::from(y) & VERTICAL_MASK)
        | (i64::from(z) & HORIZONTAL_MASK) << VERTICAL_BITS
}

pub fn unpack_block_position(value: i64) -> [i32; 3] {
    let x = (value >> (VERTICAL_BITS + HORIZONTAL_BITS)) as i32;
    let y = (value << (64 - VERTICAL_BITS) >> (64 - VERTICAL_BITS)) as i32;
    let z = (value << HORIZONTAL_BITS >> (VERTICAL_BITS + HORIZONTAL_BITS)) as i32;
    [x, y, z]
}
