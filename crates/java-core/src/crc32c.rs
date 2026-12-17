const CASTAGNOLI: u32 = 0x82F6_3B78;
static TABLE: [u32; 256] = table();

const fn table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut index = 0;
    while index < 256 {
        let mut crc = index as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ CASTAGNOLI } else { crc >> 1 };
            bit += 1;
        }
        table[index] = crc;
        index += 1;
    }
    table
}

pub fn hash(bytes: &[u8]) -> u32 {
    update(0, bytes)
}

pub fn update(previous: u32, bytes: &[u8]) -> u32 {
    !bytes
        .iter()
        .fold(!previous, |crc, byte| TABLE[((crc ^ u32::from(*byte)) & 0xFF) as usize] ^ (crc >> 8))
}

#[cfg(test)]
mod tests {
    #[test]
    fn castagnoli_vectors_and_incremental_input() {
        assert_eq!(super::hash(b""), 0);
        assert_eq!(super::hash(b"123456789"), 0xe306_9283);
        for i in 0..=9 {
            let (start,end)=b"123456789".split_at(i);
            assert_eq!(super::update(super::hash(start), end), 0xe306_9283);
        }
    }
}
