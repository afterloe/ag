//! Java-compatible numeric formatting / rounding helpers.

/// `Math.round(double)` -> long: `(long) Math.floor(a + 0.5d)`.
pub fn java_round(v: f64) -> i64 {
    (v + 0.5).floor() as i64
}

/// Battle engine's `round2`: `Math.round(v * 100) / 100.0`.
pub fn round2(v: f64) -> f64 {
    java_round(v * 100.0) as f64 / 100.0
}

/// `String.valueOf(double)` close enough for the values the engine prints:
/// integral doubles keep the Java trailing `.0`, others use the shortest repr.
pub fn java_double_to_string(d: f64) -> String {
    if d.is_nan() {
        return "NaN".to_string();
    }
    if d.is_infinite() {
        return if d > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    if d == d.floor() && d.abs() < 1.0e7 {
        return format!("{}.0", d as i64);
    }
    format!("{}", d)
}

/// The engine's `fmt(double)`:
/// `v == Math.floor(v) ? String.valueOf((long) v) : String.valueOf(round2(v))`.
pub fn fmt_num(v: f64) -> String {
    if v == v.floor() {
        format!("{}", v as i64)
    } else {
        java_double_to_string(round2(v))
    }
}
