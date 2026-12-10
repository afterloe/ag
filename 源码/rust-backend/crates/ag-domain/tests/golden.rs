//! Golden tests: replay the deterministic fixtures produced by the Java engine
//! (`fixtures/caseN.json`, written by `GoldenExportTest`) through the Rust port
//! and compare the resulting report against the Java report structurally.
//!
//! Rules: object keys must match exactly (no missing/extra fields), array
//! lengths must match, strings/bools/null exact, integers exact, and floats
//! within relative/absolute tolerance 1e-9. The first differing JSON path is
//! reported.

use std::fs;
use std::path::{Path, PathBuf};

use ag_domain::{simulate, BattleSnapshot};
use serde_json::Value;

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn approx(expected: f64, actual: f64) -> bool {
    if expected == actual {
        return true;
    }
    let diff = (expected - actual).abs();
    let scale = expected.abs().max(actual.abs());
    diff <= 1e-9 + 1e-9 * scale
}

/// Compare the expected Java report against the actual Rust report. Returns
/// `Err` with the first differing path plus both values.
fn first_diff(expected: &Value, actual: &Value, path: &str) -> Result<(), String> {
    match (expected, actual) {
        (Value::Object(em), Value::Object(am)) => {
            for (key, ev) in em {
                match am.get(key) {
                    Some(av) => first_diff(ev, av, &format!("{path}.{key}"))?,
                    None => {
                        return Err(format!("{path}.{key}: missing in Rust output (Java: {ev})"))
                    }
                }
            }
            for (key, av) in am {
                if !em.contains_key(key) {
                    return Err(format!(
                        "{path}.{key}: unexpected key in Rust output (Rust: {av})"
                    ));
                }
            }
            Ok(())
        }
        (Value::Array(ea), Value::Array(aa)) => {
            if ea.len() != aa.len() {
                return Err(format!(
                    "{path}: array length mismatch (Java {} vs Rust {})",
                    ea.len(),
                    aa.len()
                ));
            }
            for (i, (ev, av)) in ea.iter().zip(aa.iter()).enumerate() {
                first_diff(ev, av, &format!("{path}[{i}]"))?;
            }
            Ok(())
        }
        (Value::Number(en), Value::Number(an)) => {
            let e_int = en.is_i64() || en.is_u64();
            let a_int = an.is_i64() || an.is_u64();
            if e_int != a_int {
                return Err(format!(
                    "{path}: integer/float kind mismatch (Java {en} vs Rust {an})"
                ));
            }
            if e_int {
                if en.as_i64() != an.as_i64() {
                    return Err(format!("{path}: integer mismatch (Java {en} vs Rust {an})"));
                }
                return Ok(());
            }
            let ef = en
                .as_f64()
                .ok_or_else(|| format!("{path}: unparsable Java number {en}"))?;
            let af = an
                .as_f64()
                .ok_or_else(|| format!("{path}: unparsable Rust number {an}"))?;
            if !approx(ef, af) {
                return Err(format!(
                    "{path}: float mismatch (Java {en} vs Rust {an}, diff {:e})",
                    (ef - af).abs()
                ));
            }
            Ok(())
        }
        (Value::String(es), Value::String(as_)) => {
            if es != as_ {
                return Err(format!(
                    "{path}: string mismatch\n  Java: {es:?}\n  Rust: {as_:?}"
                ));
            }
            Ok(())
        }
        (Value::Bool(eb), Value::Bool(ab)) => {
            if eb != ab {
                return Err(format!("{path}: bool mismatch (Java {eb} vs Rust {ab})"));
            }
            Ok(())
        }
        (Value::Null, Value::Null) => Ok(()),
        (e, a) => Err(format!("{path}: kind mismatch (Java {e} vs Rust {a})")),
    }
}

fn run_case(case: u32) {
    let path = fixtures_dir().join(format!("case{case}.json"));
    let raw = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read fixture {}: {e}", path.display()));
    let root: Value = serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("invalid JSON in {}: {e}", path.display()));

    let input: BattleSnapshot = serde_json::from_value(root["input"].clone())
        .unwrap_or_else(|e| panic!("cannot deserialize case{case} input: {e}"));
    let report = simulate(&input);
    let actual = serde_json::to_value(&report)
        .unwrap_or_else(|e| panic!("cannot serialize case{case} report: {e}"));

    if let Err(err) = first_diff(&root["output"], &actual, "$") {
        panic!("golden case{case} ({}) mismatch at {err}", path.display());
    }

    // Sanity check that the fixture actually contains a battle.
    assert!(
        report.total_rounds > 0,
        "case{case}: expected at least one round"
    );
    assert!(
        ["ATTACKER", "DEFENDER", "DRAW"].contains(&report.winner.as_str()),
        "case{case}: unexpected winner {:?}",
        report.winner
    );
}

#[test]
fn golden_case1_plain_attack() {
    run_case(1);
}

#[test]
fn golden_case2_walled_city() {
    run_case(2);
}

#[test]
fn golden_case3_kou_conquest() {
    run_case(3);
}

#[test]
fn golden_case4_navy_sea() {
    run_case(4);
}

#[test]
fn golden_case5_air_vs_land() {
    run_case(5);
}
