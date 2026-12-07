//! Trigonometry from the `libm` crate instead of the platform's: glibc and the browser's wasm
//! give different last bits for about 2.5 % of angles, and a client must predict exactly what the
//! server computes (`docs/port/netcode.md`). glam uses `libm` too (its `libm` feature).

pub fn sin_cos(x: f32) -> (f32, f32) {
    (libm::sinf(x), libm::cosf(x))
}

pub fn cos(x: f32) -> f32 {
    libm::cosf(x)
}

pub fn tan(x: f32) -> f32 {
    libm::tanf(x)
}

pub fn atan2(y: f32, x: f32) -> f32 {
    libm::atan2f(y, x)
}

pub fn asin(x: f32) -> f32 {
    libm::asinf(x)
}
