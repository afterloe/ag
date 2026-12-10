//! Smoke tests for the live spectator export (`state()` / `live_units()`).
//!
//! Mirrors Java `BattleEngine.state()`: top-level key order, the 14-field live
//! unit entries, the wall object and the heat counters. Numeric roundings are
//! exercised only structurally here; the golden tests cover exact values.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use ag_domain::model::Command;
use ag_domain::{BattleEngine, BattleSnapshot};
use serde_json::Value;

const STATE_KEYS: [&str; 11] = [
    "round",
    "maxRounds",
    "finished",
    "winner",
    "battlefield",
    "units",
    "wall",
    "rounds",
    "panels",
    "heatStacks",
    "heatActive",
];

const UNIT_KEYS: [&str; 14] = [
    "side",
    "name",
    "label",
    "troopType",
    "count",
    "startCount",
    "pos",
    "hp",
    "armor",
    "atk",
    "speed",
    "range",
    "defenseWeapon",
    "alive",
];

const WALL_KEYS: [&str; 7] = [
    "name", "label", "hp", "startHp", "infinite", "armor", "count",
];

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn load_input(case: u32) -> BattleSnapshot {
    let path = fixtures_dir().join(format!("case{case}.json"));
    let raw = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read fixture {}: {e}", path.display()));
    let root: Value = serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("invalid JSON in {}: {e}", path.display()));
    serde_json::from_value(root["input"].clone())
        .unwrap_or_else(|e| panic!("cannot deserialize case{case} input: {e}"))
}

fn object_keys(v: &Value) -> Vec<String> {
    v.as_object()
        .expect("expected a JSON object")
        .keys()
        .cloned()
        .collect()
}

fn empty_commands() -> HashMap<String, Command> {
    HashMap::new()
}

fn expected_unit_count(snap: &BattleSnapshot) -> usize {
    snap.attacker.units.len()
        + snap.defender.units.len()
        + snap.attacker.defense.as_ref().map_or(0, Vec::len)
        + snap.defender.defense.as_ref().map_or(0, Vec::len)
}

/// HEAT_FROM_ROUND is 28 in Java; the export must agree with the round number.
fn assert_heat(state: &Value) {
    let round = state["round"].as_i64().expect("round is an integer");
    let stacks = state["heatStacks"]
        .as_i64()
        .expect("heatStacks is an integer");
    assert_eq!(stacks, (round - 27).max(0), "heatStacks follows round");
    assert_eq!(
        state["heatActive"].as_bool().expect("heatActive is a bool"),
        round >= 28,
        "heatActive must flip at round 28"
    );
}

#[test]
fn state_shape_before_and_after_first_step() {
    let snap = load_input(1);
    let mut engine = BattleEngine::new();
    engine.init(&snap, 1);

    let state = engine.state();
    assert_eq!(
        object_keys(&state),
        STATE_KEYS.to_vec(),
        "state() key order must match Java LinkedHashMap"
    );
    // Java `state()` reports `roundNo`, which is 0 before the first step.
    assert_eq!(state["round"].as_i64(), Some(0));
    assert_eq!(
        state["maxRounds"].as_i64(),
        Some(snap.max_rounds as i64)
    );
    assert_eq!(state["finished"].as_bool(), Some(false));
    assert!(state["winner"].is_null(), "winner is null until finished");
    assert!(state["battlefield"].is_object());
    assert!(state["rounds"]
        .as_array()
        .expect("rounds is an array")
        .is_empty());
    assert_eq!(
        state["panels"].as_array().expect("panels is an array").len(),
        2
    );
    assert!(state["wall"].is_object());
    assert!(
        state["wall"]
            .as_object()
            .expect("wall is an object")
            .is_empty(),
        "case1 has no wall, so it must be empty"
    );
    assert_heat(&state);

    let units = state["units"].as_array().expect("units is an array");
    assert_eq!(units.len(), expected_unit_count(&snap));
    for unit in units {
        assert_eq!(
            object_keys(unit),
            UNIT_KEYS.to_vec(),
            "live unit key order must match Java"
        );
        assert!(unit["defenseWeapon"].is_boolean());
        assert_eq!(
            unit["alive"].as_bool().expect("alive is a bool"),
            unit["count"].as_i64().expect("count is an integer") > 0
        );
    }
    assert_eq!(
        state["units"],
        engine.live_units(),
        "state().units must be live_units()"
    );

    let log = engine.step(&empty_commands());
    assert!(log.is_some(), "the first step must produce a round log");

    let state = engine.state();
    assert_eq!(state["round"].as_i64(), Some(1));
    let rounds = state["rounds"].as_array().expect("rounds is an array");
    assert_eq!(rounds.len(), 1);
    assert_eq!(rounds[0]["round"].as_i64(), Some(1));
    assert_heat(&state);
    assert_eq!(state["units"], engine.live_units());
}

#[test]
fn wall_object_has_java_fields() {
    let snap = load_input(2);
    assert!(snap.defender.wall_hp > 0, "case2 must have a wall");

    let mut engine = BattleEngine::new();
    engine.init(&snap, 1);
    let state = engine.state();

    assert_eq!(
        object_keys(&state["wall"]),
        WALL_KEYS.to_vec(),
        "wall key order must match Java"
    );
    let wall = state["wall"].as_object().expect("wall is an object");
    assert_eq!(wall.len(), 7);
    assert_eq!(wall["hp"].as_i64(), Some(snap.defender.wall_hp));
    assert_eq!(wall["startHp"].as_i64(), Some(snap.defender.wall_hp));
    assert_eq!(
        wall["infinite"].as_bool(),
        Some(snap.defender.wall_hp as f64 >= 1e11)
    );
    assert_eq!(wall["armor"].as_f64(), Some(snap.defender.wall_armor as f64));
    assert_eq!(wall["count"].as_i64(), Some(1));
    assert_eq!(wall["name"], wall["label"]);

    let units = state["units"].as_array().expect("units is an array");
    assert_eq!(
        units.len(),
        expected_unit_count(&snap),
        "the wall must be excluded from live units"
    );
    for unit in units {
        assert_eq!(object_keys(unit), UNIT_KEYS.to_vec());
    }
}
