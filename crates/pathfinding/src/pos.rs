pub use calcite_data::{pack_block_position as as_long,unpack_block_position as block_of_long};

const MIX_MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;
const UNMIX_MULTIPLIER: u64 = 0xF1DE_83E1_9937_733D;

pub fn mix(value: i64) -> i64 {
    let mut hash = (value as u64).wrapping_mul(MIX_MULTIPLIER);
    hash ^= hash >> 32;
    (hash ^ (hash >> 16)) as i64
}

pub fn unmix(value: i64) -> i64 {
    let shifted = value as u64 ^ (value as u64 >> 16);
    let unshifted = shifted ^ (shifted >> 32);
    let unhashed = unshifted ^ (unshifted >> 32);
    unhashed.wrapping_mul(UNMIX_MULTIPLIER) as i64
}

pub fn floor(value: f64) -> i32 {
    calcite_java::mth::floor(value)
}

pub fn ceil(value: f64) -> i32 {
    calcite_java::mth::ceil_double(value)
}

pub fn block_of(position: [f64; 3]) -> [i32; 3] {
    position.map(floor)
}
