use std::sync::LazyLock;

const TABLE_SIZE: i64 = 65536;
const STEPS_PER_RADIAN: f64 = 10430.378350470453;
const QUARTER_TURN: f64 = 16384.0;
const QUADRANT: usize = 16384;
const HALF_STEP: f64 = 0.5;
const FRAC_BIAS: f64 = 17_592_186_044_416.0;
const ATAN2_TABLE: &str = include_str!("../data/atan2_table.txt");
const COMMENT: char = '#';
const HEX: u32 = 16;
const INV_SQRT_MAGIC: i64 = 6_910_469_410_427_058_090;
const ONE_SIXTH: f64 = 0.16666666666666666;
pub const RAD_TO_DEG: f32 = 180.0 / std::f32::consts::PI;
pub const DEG_TO_RAD: f32 = (std::f64::consts::PI / 180.0) as f32;

pub fn rad_to_deg(radians: f64) -> f64 {
    radians * f64::from(RAD_TO_DEG)
}

pub fn rad_to_deg_double_pi(radians: f64) -> f64 {
    radians * 180.0 / std::f64::consts::PI
}

pub fn rad_to_deg_float_pi(radians: f32) -> f32 {
    180.0 * radians / std::f32::consts::PI
}

pub fn deg_to_rad_float_pi(degrees: f32) -> f32 {
    degrees * std::f32::consts::PI / 180.0
}

pub fn sin(radians: f64) -> f32 {
    if radians >= 0.0 {
        table((radians * STEPS_PER_RADIAN + HALF_STEP) as i64)
    } else {
        -table((-radians * STEPS_PER_RADIAN + HALF_STEP) as i64)
    }
}

pub fn cos(radians: f64) -> f32 {
    if radians >= 0.0 {
        table((radians * STEPS_PER_RADIAN + QUARTER_TURN + HALF_STEP) as i64)
    } else {
        table((-radians * STEPS_PER_RADIAN + QUARTER_TURN + HALF_STEP) as i64)
    }
}

static SINES: LazyLock<Vec<f32>> = LazyLock::new(|| {
    let mut sines: Vec<f32> = (0..TABLE_SIZE).map(|index| calcite_math::sin(index as f64 / STEPS_PER_RADIAN) as f32).collect();
    for (quadrant, value) in [0.0, 1.0, 0.0, -1.0].into_iter().enumerate() {
        sines[quadrant * QUADRANT] = value;
    }
    sines
});

fn table(step: i64) -> f32 {
    SINES[(step & (TABLE_SIZE - 1)) as usize]
}

pub fn wrap_degrees(angle: f32) -> f32 {
    let mut normalized = angle % 360.0;
    if normalized >= 180.0 {
        normalized -= 360.0;
    }
    if normalized < -180.0 {
        normalized += 360.0;
    }
    normalized
}

pub fn wrap_degrees_90(angle: f32) -> f32 {
    let mut normalized = angle % 90.0;
    if normalized >= 45.0 {
        normalized -= 90.0;
    }
    if normalized < -45.0 {
        normalized += 90.0;
    }
    normalized
}

pub fn wrap_degrees_double(angle: f64) -> f64 {
    let mut normalized = angle % 360.0;
    if normalized >= 180.0 {
        normalized -= 360.0;
    }
    if normalized < -180.0 {
        normalized += 360.0;
    }
    normalized
}

pub fn atan2(mut y: f64, mut x: f64) -> f64 {
    let squared = x * x + y * y;
    if squared.is_nan() {
        return f64::NAN;
    }
    let negative_y = y < 0.0;
    if negative_y {
        y = -y;
    }
    let negative_x = x < 0.0;
    if negative_x {
        x = -x;
    }
    let steep = y > x;
    if steep {
        (x, y) = (y, x);
    }
    let inverse = fast_inv_sqrt(squared);
    x *= inverse;
    y *= inverse;
    let biased = FRAC_BIAS + y;
    let index = biased.to_bits() as i32 as usize;
    let (phi, cos_phi) = ARCSINES[index];
    let sin_phi = biased - FRAC_BIAS;
    let difference = y * cos_phi - x * sin_phi;
    let correction = (6.0 + difference * difference) * difference * ONE_SIXTH;
    let mut theta = phi + correction;
    if steep {
        theta = std::f64::consts::FRAC_PI_2 - theta;
    }
    if negative_x {
        theta = std::f64::consts::PI - theta;
    }
    if negative_y {
        theta = -theta;
    }
    theta
}

static ARCSINES: LazyLock<Vec<(f64, f64)>> = LazyLock::new(|| {
    ATAN2_TABLE
        .lines()
        .filter(|line| !line.starts_with(COMMENT))
        .map(|line| {
            let bits: Vec<u64> = line
                .split_whitespace()
                .skip(1)
                .map(|value| u64::from_str_radix(value, HEX).expect("the atan2 table holds hex bits"))
                .collect();
            (f64::from_bits(bits[0]), f64::from_bits(bits[1]))
        })
        .collect()
});

fn fast_inv_sqrt(value: f64) -> f64 {
    let half = 0.5 * value;
    let bits = INV_SQRT_MAGIC - ((value.to_bits() as i64) >> 1);
    let estimate = f64::from_bits(bits as u64);
    estimate * (1.5 - half * estimate * estimate)
}

pub use calcite_java_core::number::floor;

pub fn pack_degrees(angle: f32) -> i8 {
    floor(f64::from(angle * 256.0 / 360.0)) as i8
}

pub fn ceil_double(value: f64) -> i32 {
    let truncated = value as i32;
    if value > f64::from(truncated) { truncated + 1 } else { truncated }
}

pub fn ceil(value: f32) -> i32 {
    let truncated = value as i32;
    if value > truncated as f32 {
        truncated + 1
    } else {
        truncated
    }
}
