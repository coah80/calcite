use std::env;
use std::fmt::Write;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;
use calcite_vanilla::Vanilla;

const EXTRACTOR: &str = "build/BlockShapes.java";

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let vanilla = Vanilla::for_build_script(&manifest_dir);
    let extracted = out_dir.join("block_shapes.json");
    if !vanilla.restore_tables(&manifest_dir, &[&extracted]) {
        let classpath = env::join_paths(vanilla.classpath()).expect("classpath entries contain a separator");
        let status = Command::new(vanilla.java())
            .arg("-cp")
            .arg(classpath)
            .arg(manifest_dir.join(EXTRACTOR))
            .arg(&extracted)
            .current_dir(&out_dir)
            .status()
            .unwrap_or_else(|error| panic!("cannot start java for {EXTRACTOR}: {error}"));
        assert!(status.success(), "{EXTRACTOR} failed with {status}");
        vanilla.save_tables(&manifest_dir, &[&extracted]);
    }
    println!("cargo::rerun-if-changed={}", manifest_dir.join(EXTRACTOR).display());
    let text = fs::read_to_string(&extracted).expect("the extractor wrote its output");
    let data: Value = serde_json::from_str(&text).expect("the extractor wrote JSON");
    let mut out = String::new();
    let shapes = list(&data["shapes"]);
    let described: Vec<String> = shapes.iter().map(shape).collect();
    writeln!(out, "pub static SHAPES: [ShapeData; {}] = [{}];", described.len(), described.join(",")).expect("writing to a string works");
    let states: Vec<String> = list(&data["states"])
        .iter()
        .map(|state| {
            let fields = numbers(state);
            let [collision, outline, interaction, visual, flags, detail, fluid] = fields[..] else {
                panic!("an extracted state is [collision, outline, interaction, visual, flags, detail, fluid]");
            };
            format!("StateShapes{{collision:{collision},outline:{outline},interaction:{interaction},visual:{visual},flags:{flags},detail:{detail},fluid:{fluid}}}")
        })
        .collect();
    writeln!(out, "pub static STATE_SHAPES: [StateShapes; {}] = [{}];", states.len(), states.join(",")).expect("writing to a string works");
    let blocks: Vec<String> = list(&data["blocks"])
        .iter()
        .map(|block| {
            let fields = numbers(block);
            let [offset, horizontal, vertical, rule, item] = fields[..] else {
                panic!("an extracted block is [offset, horizontal, vertical, rule, item]");
            };
            format!(
                "BlockShapeRule{{offset:{offset},max_horizontal:f32::from_bits({horizontal:#x}),max_vertical:f32::from_bits({vertical:#x}),rule:{rule},item:{item}}}"
            )
        })
        .collect();
    writeln!(out, "pub static BLOCK_SHAPE_RULES: [BlockShapeRule; {}] = [{}];", blocks.len(), blocks.join(",")).expect("writing to a string works");
    let named = data["named"].as_object().expect("named shapes are an object");
    for (name, id) in named {
        writeln!(out, "pub const {}: usize = {};", name.to_uppercase(), id.as_u64().expect("shape ids are numbers")).expect("writing to a string works");
    }
    fs::write(out_dir.join("shapes.rs"), out).expect("the generated file can be written");
}

fn list(value: &Value) -> &Vec<Value> {
    value.as_array().expect("the extractor wrote a list")
}

fn numbers(value: &Value) -> Vec<u64> {
    list(value).iter().map(|field| field.as_u64().expect("fields are numbers")).collect()
}

fn doubles(value: &Value) -> String {
    let values: Vec<String> = list(value)
        .iter()
        .map(|bits| format!("f64::from_bits({:#x})", bits.as_i64().expect("double bits are longs") as u64))
        .collect();
    values.join(",")
}

fn triple(value: &Value) -> String {
    let values: Vec<String> = list(value).iter().map(|field| field.as_i64().expect("fields are numbers").to_string()).collect();
    format!("[{}]", values.join(","))
}

fn shape(shape: &Value) -> String {
    let sizes: Vec<usize> = list(&shape["sizes"]).iter().map(|size| size.as_u64().expect("sizes are numbers") as usize).collect();
    let mut words: Vec<u64> = vec![0; (sizes[0] * sizes[1] * sizes[2]).div_ceil(64)];
    for cell in list(&shape["full"]) {
        let cell = cell.as_u64().expect("cells are indices") as usize;
        words[cell / 64] |= 1 << (cell % 64);
    }
    let coords: Vec<String> = list(&shape["coords"]).iter().map(|axis| format!("Cow::Borrowed(&[{}])", doubles(axis))).collect();
    let corners: Vec<String> = list(&shape["boxes"])
        .iter()
        .map(|bits| format!("f64::from_bits({:#x})", bits.as_i64().expect("double bits are longs") as u64))
        .collect();
    let boxes: Vec<String> = corners
        .chunks(6)
        .map(|corners| format!("Aabb{{min:[{},{},{}],max:[{},{},{}]}}", corners[0], corners[1], corners[2], corners[3], corners[4], corners[5]))
        .collect();
    let ranges: Vec<String> = list(&shape["ranges"]).iter().map(|range| range.as_bool().expect("ranges are flags").to_string()).collect();
    format!(
        "ShapeData{{coords:[{}],ranges:[{}],cube:{},sizes:{},full:Cow::Borrowed(&{:?}),first:{},last:{},empty:{},boxes:Cow::Borrowed(&[{}])}}",
        coords.join(","),
        ranges.join(","),
        shape["cube"].as_bool().expect("cube is a flag"),
        triple(&shape["sizes"]),
        words,
        triple(&shape["first"]),
        triple(&shape["last"]),
        shape["empty"].as_bool().expect("empty is a flag"),
        boxes.join(",")
    )
}
