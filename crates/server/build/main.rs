use std::env;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;

use calcite_mark::Mark;
use flate2::Compression;
use flate2::write::ZlibEncoder;
use serde::Deserialize;

const SETTINGS: &str = "data/server.toml";
const ICON_FILE: &str = "calcite.ico";
const RESOURCE_SCRIPT: &str = "calcite.rc";
const RESOURCE_RES: &str = "calcite-resources.res";
const RESOURCE_OBJECT: &str = "calcite-resources.o";
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
const PNG_RGBA: [u8; 5] = [8, 6, 0, 0, 0];
const PNG_NO_FILTER: u8 = 0;
const RGBA: usize = 4;
const ICON_TYPE: u16 = 1;
const ICON_HEADER: usize = 6;
const ICON_ENTRY: usize = 16;
const ICON_PLANES: u16 = 1;
const ICON_BITS: u16 = 32;
const ICON_FULL_SIDE: u32 = 256;

#[derive(Deserialize)]
struct Settings {
    gui: Gui,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Gui {
    file_icon_pixels: Vec<u32>,
    mark: Mark,
}

fn main() -> Result<(), String> {
    println!("cargo:rerun-if-changed={SETTINGS}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    let text = fs::read_to_string(SETTINGS).map_err(|error| format!("{SETTINGS}: {error}"))?;
    let gui = toml::from_str::<Settings>(&text).map_err(|error| format!("{SETTINGS}: {error}"))?.gui;
    gui.mark.validate()?;
    for &pixels in &gui.file_icon_pixels {
        calcite_mark::validate_pixels(pixels)?;
    }
    let out = PathBuf::from(env::var("OUT_DIR").map_err(|error| format!("OUT_DIR: {error}"))?);
    fs::write(out.join(ICON_FILE), icon(&gui.mark, &gui.file_icon_pixels)?).map_err(|error| format!("{ICON_FILE}: {error}"))?;
    fs::write(out.join(RESOURCE_SCRIPT), format!("1 ICON \"{ICON_FILE}\"\n")).map_err(|error| format!("{RESOURCE_SCRIPT}: {error}"))?;
    let (compiler, args, output) = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        (resource_compiler()?, ["/nologo", "/fo", RESOURCE_RES, RESOURCE_SCRIPT].as_slice(), RESOURCE_RES)
    } else {
        let arch = env::var("CARGO_CFG_TARGET_ARCH").map_err(|error| format!("CARGO_CFG_TARGET_ARCH: {error}"))?;
        (PathBuf::from(format!("{arch}-w64-mingw32-windres")), [RESOURCE_SCRIPT, "-O", "coff", "-o", RESOURCE_OBJECT].as_slice(), RESOURCE_OBJECT)
    };
    let status = Command::new(&compiler)
        .current_dir(&out)
        .args(args)
        .status()
        .map_err(|error| format!("{}: {error}", compiler.display()))?;
    if !status.success() {
        return Err(format!("{} failed: {status}", compiler.display()));
    }
    println!("cargo:rustc-link-arg-bins={}", out.join(output).display());
    Ok(())
}

fn resource_compiler() -> Result<PathBuf, String> {
    for name in ["PATH", "ProgramFiles(x86)", "ProgramFiles"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    if let Some(path) = env::var_os("PATH")
        && let Some(rc) = env::split_paths(&path).map(|dir| dir.join("rc.exe")).find(|file| file.is_file())
    {
        return std::path::absolute(rc).map_err(|error| error.to_string());
    }
    let hosts = match env::consts::ARCH {
        "aarch64" => ["arm64", "x64", "x86"],
        "x86" => ["x86", "x64", "arm64"],
        _ => ["x64", "x86", "arm64"],
    };
    let mut candidates = Vec::new();
    for root in ["ProgramFiles(x86)", "ProgramFiles"].into_iter().filter_map(env::var_os) {
        let bin = PathBuf::from(root).join("Windows Kits").join("10").join("bin");
        let Ok(entries) = fs::read_dir(bin) else { continue };
        for entry in entries.flatten() {
            let Ok(version) = entry.file_name().to_string_lossy().split('.').map(str::parse::<u32>).collect::<Result<Vec<_>, _>>() else { continue };
            for (priority, host) in hosts.iter().enumerate() {
                let rc = entry.path().join(host).join("rc.exe");
                if rc.is_file() {
                    candidates.push((version, std::cmp::Reverse(priority), rc));
                    break;
                }
            }
        }
    }
    candidates.into_iter().max().map(|(_, _, path)| path)
        .ok_or_else(|| "rc.exe missing from PATH and Windows Kits 10 bin directories".into())
}

fn icon(mark: &Mark, sizes: &[u32]) -> Result<Vec<u8>, String> {
    let images = sizes.iter().map(|&pixels| png(pixels, &mark.rgba(pixels))).collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for field in [0, ICON_TYPE, sizes.len() as u16] {
        out.extend(field.to_le_bytes());
    }
    let mut offset = ICON_HEADER + ICON_ENTRY * sizes.len();
    for (&pixels, image) in sizes.iter().zip(&images) {
        let side = if pixels >= ICON_FULL_SIDE { 0 } else { pixels as u8 };
        out.extend([side, side, 0, 0]);
        out.extend(ICON_PLANES.to_le_bytes());
        out.extend(ICON_BITS.to_le_bytes());
        out.extend((image.len() as u32).to_le_bytes());
        out.extend((offset as u32).to_le_bytes());
        offset += image.len();
    }
    for image in images {
        out.extend(image);
    }
    Ok(out)
}

fn png(pixels: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut raw = Vec::with_capacity(rgba.len() + pixels as usize);
    for line in rgba.chunks_exact(pixels as usize * RGBA) {
        raw.push(PNG_NO_FILTER);
        raw.extend_from_slice(line);
    }
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(&raw).map_err(|error| format!("icon: {error}"))?;
    let data = encoder.finish().map_err(|error| format!("icon: {error}"))?;
    let mut header = Vec::new();
    header.extend(pixels.to_be_bytes());
    header.extend(pixels.to_be_bytes());
    header.extend(PNG_RGBA);
    let mut out = PNG_SIGNATURE.to_vec();
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &data);
    chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(kind);
    hasher.update(data);
    out.extend((data.len() as u32).to_be_bytes());
    out.extend(kind);
    out.extend(data);
    out.extend(hasher.finalize().to_be_bytes());
}
