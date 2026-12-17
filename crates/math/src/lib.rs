mod extremes;
mod fdlibm;

pub use extremes::{JavaFloat, java_clamp, java_max, java_min};

pub fn log(x: f64) -> f64 {
    pxfm::f_log(x)
}

pub fn pow(x: f64, y: f64) -> f64 {
    pxfm::f_pow(x, y)
}

pub fn sin(x: f64) -> f64 {
    pxfm::f_sin(x)
}

pub fn cos(x: f64) -> f64 {
    pxfm::f_cos(x)
}

pub fn atan2(y: f64, x: f64) -> f64 {
    fdlibm::atan2(y, x)
}

pub fn asin(x: f64) -> f64 {
    libm::asin(x)
}

pub fn acos(x: f64) -> f64 {
    libm::acos(x)
}

pub fn log1p(x: f64) -> f64 {
    fdlibm::log1p(x)
}

pub fn hypot(x: f64, y: f64) -> f64 {
    fdlibm::hypot(x, y)
}

pub fn cos_from_sin(sin: f32, angle: f32) -> f32 {
    let cos = (1.0 - sin * sin).sqrt();
    let a = angle + std::f32::consts::FRAC_PI_2;
    let mut b = a - ((a / std::f32::consts::TAU) as i32) as f32 * std::f32::consts::TAU;
    if b < 0.0 {
        b += std::f32::consts::TAU;
    }
    if b >= std::f32::consts::PI { -cos } else { cos }
}

pub fn rotate_y([x, y, z]: [f32; 3], angle: f32) -> [f32; 3] {
    let sin = sin(f64::from(angle)) as f32;
    let cos = cos_from_sin(sin, angle);
    [x * cos + z * sin, y, -x * sin + z * cos]
}
