//! The sonar formulas against values from outside this repo.
use flux_isa_edge::sensor::sonar::{
    francois_garrison_absorption as absorption, mackenzie_sound_speed as sound_speed,
};

/// Ainslie and McColm (1998): another formula for the same thing, fitted to the
/// same measurements in another way. pH 8.
fn ainslie_mccolm(f: f64, t: f64, s: f64, depth: f64) -> f64 {
    let z = depth / 1000.0;
    let (f1, f2) = (
        0.78 * (s / 35.0).sqrt() * (t / 26.0).exp(),
        42.0 * (t / 17.0).exp(),
    );
    let part = |own: f64| own * f * f / (own * own + f * f);
    0.106 * part(f1)
        + 0.52 * (1.0 + t / 43.0) * (s / 35.0) * part(f2) * (-z / 6.0).exp()
        + 0.00049 * f * f * (-(t / 27.0 + z / 17.0)).exp()
}

#[test]
fn absorption_agrees_with_an_independent_formula() {
    for f in [1.0, 3.0, 10.0, 30.0, 50.0, 100.0, 200.0, 500.0, 1000.0] {
        for t in [0.0, 5.0, 10.0, 15.0, 20.0, 25.0, 30.0] {
            for s in [30.0, 35.0] {
                for d in [0.0, 100.0, 1000.0, 3000.0] {
                    let (here, there) = (absorption(f, t, s, d), ainslie_mccolm(f, t, s, d));
                    let off = (here / there - 1.0).abs();
                    assert!(
                        off < 0.11,
                        "{f} kHz, {t} C, {s} PSU, {d} m: {here} against {there}"
                    );
                }
            }
        }
    }
}

/// The formula has one line for cold water and one for warm.
#[test]
fn absorption_does_not_jump_at_20_degrees() {
    let (cold, warm) = (
        absorption(1000.0, 20.0, 35.0, 0.0),
        absorption(1000.0, 20.000001, 35.0, 0.0),
    );
    assert!((cold / warm - 1.0).abs() < 1e-3, "{cold} and {warm}");
}

/// Mackenzie gives this value to check a program with: 25 C, 35 PSU, 1000 m.
#[test]
fn sound_speed_check_value() {
    let c = sound_speed(25.0, 35.0, 1000.0);
    assert!((c - 1550.744).abs() < 0.001, "{c}");
}
