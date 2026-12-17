use std::fs;
use std::path::{Path, PathBuf};

const PNG_SIGNATURE: u64 = 0x8950_4e47_0d0a_1a0a;
const IHDR_LENGTH: i32 = 13;
const IHDR: i32 = 0x4948_4452;
const ICON_SIZE: i32 = 64;
const PREFIX: &str = "data:image/png;base64,";
const END_OF_FILE: &str = "java.io.EOFException";

pub fn load(world_dir: &Path) -> Result<Option<Vec<u8>>, String> {
    let Some(path) = [
        PathBuf::from("server-icon.png"),
        world_dir.join("icon.png"),
    ]
    .into_iter()
    .find(|path| path.is_file()) else {
        return Ok(None);
    };
    let failed = |exception: String| format!("Couldn't load server icon\n{exception}");
    let bytes = fs::read(&path).map_err(|error| failed(calcite_java::file_exception(&path, &error)))?;
    check_png(&bytes).map_err(failed)?;
    Ok(Some(bytes))
}

pub fn data_url(bytes: &[u8]) -> String {
    format!("{PREFIX}{}", calcite_java::base64::encode(bytes))
}

fn check_png(bytes: &[u8]) -> Result<(), String> {
    let mut rest = bytes;
    let mut read = |count: usize| take(&mut rest, count);
    let magic = u64::from_be_bytes(read(8)?.try_into().expect("eight bytes"));
    if magic != PNG_SIGNATURE {
        return Err(format!("java.io.IOException: Bad PNG Signature: {magic:016X}"));
    }
    let length = i32::from_be_bytes(read(4)?.try_into().expect("four bytes"));
    if length != IHDR_LENGTH {
        return Err(format!("java.io.IOException: Bad length for IHDR chunk: {length}"));
    }
    let kind = i32::from_be_bytes(read(4)?.try_into().expect("four bytes"));
    if kind != IHDR {
        return Err(format!("java.io.IOException: Bad type for IHDR chunk: {kind:08X}"));
    }
    let width = i32::from_be_bytes(read(4)?.try_into().expect("four bytes"));
    let height = i32::from_be_bytes(read(4)?.try_into().expect("four bytes"));
    let bit_depth = read(1)?[0] as i8;
    if !matches!(bit_depth, 1 | 2 | 4 | 8 | 16) {
        return Err(format!("java.io.IOException: Invalid bit depth: {bit_depth}"));
    }
    let color_type = read(1)?[0] as i8;
    if !matches!(color_type, 0 | 2 | 3 | 4 | 6) {
        return Err(format!("java.io.IOException: Invalid color type: {color_type}"));
    }
    if bit_depth == 16 {
        let estimate = 4i64.wrapping_mul(i64::from(width)).wrapping_mul(i64::from(height)).wrapping_mul(2);
        if estimate != i64::from(estimate as i32) {
            return Err(format!(
                "java.io.IOException: Bounds check failed, {width}x{height}@{bit_depth}, type: {color_type}"
            ));
        }
    }
    if width != ICON_SIZE || height != ICON_SIZE {
        return Err(format!(
            "java.lang.IllegalArgumentException: Invalid world icon size [{width}, {height}], but expected [{ICON_SIZE}, {ICON_SIZE}]"
        ));
    }
    Ok(())
}

fn take<'a>(rest: &mut &'a [u8], count: usize) -> Result<&'a [u8], String> {
    if rest.len() < count {
        return Err(END_OF_FILE.to_owned());
    }
    let (taken, after) = rest.split_at(count);
    *rest = after;
    Ok(taken)
}

