use crate::vm::{Fault, Result};

const IP: [u8; 64] = [
    58, 50, 42, 34, 26, 18, 10, 2, 60, 52, 44, 36, 28, 20, 12, 4, 62, 54, 46, 38, 30, 22, 14, 6,
    64, 56, 48, 40, 32, 24, 16, 8, 57, 49, 41, 33, 25, 17, 9, 1, 59, 51, 43, 35, 27, 19, 11, 3, 61,
    53, 45, 37, 29, 21, 13, 5, 63, 55, 47, 39, 31, 23, 15, 7,
];
const FP: [u8; 64] = [
    40, 8, 48, 16, 56, 24, 64, 32, 39, 7, 47, 15, 55, 23, 63, 31, 38, 6, 46, 14, 54, 22, 62, 30,
    37, 5, 45, 13, 53, 21, 61, 29, 36, 4, 44, 12, 52, 20, 60, 28, 35, 3, 43, 11, 51, 19, 59, 27,
    34, 2, 42, 10, 50, 18, 58, 26, 33, 1, 41, 9, 49, 17, 57, 25,
];
const PC1: [u8; 56] = [
    57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10, 2, 59, 51, 43, 35, 27, 19, 11, 3, 60,
    52, 44, 36, 63, 55, 47, 39, 31, 23, 15, 7, 62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37, 29,
    21, 13, 5, 28, 20, 12, 4,
];
const PC2: [u8; 48] = [
    14, 17, 11, 24, 1, 5, 3, 28, 15, 6, 21, 10, 23, 19, 12, 4, 26, 8, 16, 7, 27, 20, 13, 2, 41, 52,
    31, 37, 47, 55, 30, 40, 51, 45, 33, 48, 44, 49, 39, 56, 34, 53, 46, 42, 50, 36, 29, 32,
];
const E: [u8; 48] = [
    32, 1, 2, 3, 4, 5, 4, 5, 6, 7, 8, 9, 8, 9, 10, 11, 12, 13, 12, 13, 14, 15, 16, 17, 16, 17, 18,
    19, 20, 21, 20, 21, 22, 23, 24, 25, 24, 25, 26, 27, 28, 29, 28, 29, 30, 31, 32, 1,
];
const P: [u8; 32] = [
    16, 7, 20, 21, 29, 12, 28, 17, 1, 15, 23, 26, 5, 18, 31, 10, 2, 8, 24, 14, 32, 27, 3, 9, 19,
    13, 30, 6, 22, 11, 4, 25,
];
const S: [[u64; 4]; 8] = [
    [
        0xe4d12fb83a6c5907,
        0x0f74e2d1a6cb9538,
        0x41e8d62bfc973a50,
        0xfc8249175b3ea06d,
    ],
    [
        0xf18e6b34972dc05a,
        0x3d47f28ec01a69b5,
        0x0e7ba4d158c6932f,
        0xd8a13f42b67c05e9,
    ],
    [
        0xa09e63f51dc7b428,
        0xd709346a285ecbf1,
        0xd6498f30b12c5ae7,
        0x1ad069874fe3b52c,
    ],
    [
        0x7de3069a1285bc4f,
        0xd8b56f03472c1ae9,
        0xa690cb7df13e5284,
        0x3f06a1d8945bc72e,
    ],
    [
        0x2c417ab6853fd0e9,
        0xeb2c47d150fa3986,
        0x421bad78f9c5630e,
        0xb8c71e2d6f09a453,
    ],
    [
        0xc1af92680d34e75b,
        0xaf427c9561de0b38,
        0x9ef528c3704a1db6,
        0x432c95fabe17608d,
    ],
    [
        0x4b2ef08d3c975a61,
        0xd0b7491ae35c2f86,
        0x14bdc37eaf680592,
        0x6bd814a7950fe23c,
    ],
    [
        0xd2846fb1a93e50c7,
        0x1fd8a374c56b0e92,
        0x7b419ce206adf358,
        0x21e74a8dfc90356b,
    ],
];

fn permute(value: u64, width: u8, table: &[u8]) -> u64 {
    table.iter().fold(0, |output, &bit| {
        (output << 1) | ((value >> (width - bit)) & 1)
    })
}

fn schedule(key: u64) -> [u64; 16] {
    let bits = permute(key, 64, &PC1);
    let mask = (1 << 28) - 1;
    let (mut left, mut right) = (bits >> 28, bits & mask);
    [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1].map(|shift| {
        let rotate = |half: u64| ((half << shift) | (half >> (28 - shift))) & mask;
        left = rotate(left);
        right = rotate(right);
        permute((left << 28) | right, 56, &PC2)
    })
}

fn block(value: u64, keys: &[u64; 16]) -> u64 {
    let bits = permute(value, 64, &IP);
    let (mut left, mut right) = (bits >> 32, bits & 0xffff_ffff);
    for &key in keys {
        let expanded = permute(right, 32, &E) ^ key;
        let mut output = 0;
        for (i, table) in S.iter().enumerate() {
            let chunk = (expanded >> (42 - i * 6)) as usize & 63;
            let row = (chunk >> 4 & 2) | (chunk & 1);
            let col = chunk >> 1 & 15;
            output = (output << 4) | (table[row] >> (60 - col * 4) & 15);
        }
        (left, right) = (right, left ^ permute(output, 32, &P));
    }
    permute((right << 32) | left, 64, &FP)
}

pub(super) fn cbc(key: &[u8], iv: &[u8], input: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    let invalid = || {
        Fault::new(
            "javax/crypto/IllegalBlockSizeException",
            "expected 8-byte DES blocks",
        )
    };
    let mut keys = schedule(u64::from_be_bytes(key.try_into().map_err(|_| invalid())?));
    let mut previous = u64::from_be_bytes(iv.try_into().map_err(|_| invalid())?);
    let mut bytes = input.to_vec();
    if encrypt {
        let padding = 8 - bytes.len() % 8;
        bytes.resize(bytes.len() + padding, padding as u8);
    } else {
        if bytes.is_empty() || !bytes.len().is_multiple_of(8) {
            return Err(invalid());
        }
        keys.reverse();
    }
    for chunk in bytes.as_chunks_mut::<8>().0 {
        let input = u64::from_be_bytes(*chunk);
        let output = if encrypt {
            block(input ^ previous, &keys)
        } else {
            block(input, &keys) ^ previous
        };
        previous = if encrypt { output } else { input };
        *chunk = output.to_be_bytes();
    }
    if !encrypt {
        let padding = bytes[bytes.len() - 1] as usize;
        if !(1..=8).contains(&padding)
            || !bytes[bytes.len() - padding..]
                .iter()
                .all(|&v| v as usize == padding)
        {
            return Err(Fault::new(
                "javax/crypto/BadPaddingException",
                "invalid DES padding",
            ));
        }
        bytes.truncate(bytes.len() - padding);
    }
    Ok(bytes)
}
