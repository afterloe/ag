//! Serde models for the battle snapshot (input) and the battle report (output),
//! mirroring `BattleSnapshot` / `BattleEngine.Result` field-for-field so JSON
//! produced by Jackson can be round-tripped.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ------------------------------------------------------------------ input

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BattleSnapshot {
    pub attacker: Side,
    pub defender: Side,
    #[serde(default)]
    pub attacker_officer_id: Option<i64>,
    #[serde(default)]
    pub conquest: bool,
    #[serde(default = "default_max_rounds")]
    pub max_rounds: i32,
}

fn default_max_rounds() -> i32 {
    30
}

impl Default for BattleSnapshot {
    fn default() -> Self {
        Self {
            attacker: Side::default(),
            defender: Side::default(),
            attacker_officer_id: None,
            conquest: false,
            max_rounds: 30,
        }
    }
}

impl BattleSnapshot {
    pub fn side(name: &str, units: Vec<Unit>, formation_id: i32, formation_level: i32) -> Side {
        Side {
            name: Some(name.to_string()),
            units,
            formation_id,
            formation_level,
            ..Side::default()
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Unit {
    #[serde(default)]
    pub troop_type: i32,
    #[serde(default)]
    pub count: i64,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub atk_override: Option<f64>,
    #[serde(default)]
    pub armor_override: Option<f64>,
    #[serde(default)]
    pub speed_override: Option<f64>,
    #[serde(default)]
    pub hp_override: Option<f64>,
    #[serde(default)]
    pub range_override: Option<f64>,
    #[serde(default)]
    pub vs_ground_override: Option<f64>,
    #[serde(default)]
    pub vs_air_override: Option<f64>,
    #[serde(default)]
    pub vs_sea_override: Option<f64>,
    #[serde(default)]
    pub vs_fort_override: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Officer {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub mil: i32,
    #[serde(default)]
    pub scholar: i32,
    #[serde(default)]
    pub logi: i32,
    #[serde(default)]
    pub skills: Option<Vec<Skill>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    #[serde(default)]
    pub id: i32,
    #[serde(default)]
    pub level: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DefenseWeapon {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub count: i64,
    #[serde(default)]
    pub hp: f64,
    #[serde(default)]
    pub armor: f64,
    #[serde(default)]
    pub atk: f64,
    #[serde(default)]
    pub range: i32,
    #[serde(default)]
    pub vs_air: f64,
    #[serde(default)]
    pub vs_ground: f64,
    #[serde(default)]
    pub vs_sea: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Side {
    #[serde(default)]
    pub name: Option<String>,
    /// Account-level race id frozen into the snapshot; `None` for kou/wildland/phantom.
    #[serde(default)]
    pub race_id: Option<i32>,
    #[serde(default)]
    pub units: Vec<Unit>,
    #[serde(default)]
    pub formation_id: i32,
    #[serde(default)]
    pub formation_level: i32,
    #[serde(default)]
    pub officer: Option<Officer>,
    #[serde(default)]
    pub techs: Option<BTreeMap<String, i32>>,
    #[serde(default)]
    pub wall_hp: i64,
    #[serde(default)]
    pub wall_armor: i64,
    #[serde(default)]
    pub wall_label: Option<String>,
    #[serde(default)]
    pub defense: Option<Vec<DefenseWeapon>>,
}

// ------------------------------------------------------------------ report

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BattleReport {
    pub winner: String,
    pub total_rounds: i32,
    pub attacker_loss_by_type: BTreeMap<i32, i64>,
    pub defender_loss_by_type: BTreeMap<i32, i64>,
    pub battlefield: BattlefieldInfo,
    pub panels: Vec<Panel>,
    pub rounds: Vec<RoundLog>,
    pub loss_report: Vec<LossReportSide>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BattlefieldInfo {
    pub length: f64,
    pub max_range: f64,
    pub attacker_fastest: f64,
    pub defender_fastest: f64,
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Panel {
    pub side: String,
    pub name: Option<String>,
    pub officer: Option<String>,
    pub officer_name: Option<String>,
    pub officer_stats: Option<OfficerStats>,
    pub officer_skills: Vec<Skill>,
    pub formation: String,
    pub formation_id: i32,
    pub formation_level: i32,
    pub formation_name: String,
    pub formation_bonus: BTreeMap<String, f64>,
    pub formation_counter: CounterInfo,
    pub race_id: Option<i32>,
    pub race_name: Option<String>,
    pub race_bonus: RaceBonus,
    pub techs: BTreeMap<String, i32>,
    pub units: Vec<PanelUnit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defense: Option<Vec<DefenseSummary>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wall: Option<WallSummary>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficerStats {
    pub mil: i32,
    pub scholar: i32,
    pub logi: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CounterInfo {
    pub mult: f64,
    pub kind: String,
    pub target: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RaceBonus {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_attr_mult: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range_mult: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crit_rate_add: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dodge_rate_add: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counters: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub final_damage_bonus: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelUnit {
    pub troop_type: i32,
    pub name: String,
    pub label: String,
    pub phantom: bool,
    pub count: i64,
    pub atk: f64,
    pub armor: f64,
    pub speed: f64,
    pub hp: f64,
    pub range: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub race_bonus: Option<RaceUnitBonus>,
    pub atk_parts: StatParts,
    pub atk_formula: String,
    pub armor_parts: StatParts,
    pub hp_parts: StatParts,
    pub speed_parts: StatParts,
    pub range_parts: StatParts,
    pub breakdown: Breakdown,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RaceUnitBonus {
    pub branch_attr_mult: f64,
    pub range_mult: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatParts {
    pub base: f64,
    pub race: f64,
    pub officer: f64,
    pub tech: f64,
    pub formation: f64,
    #[serde(rename = "final")]
    pub final_value: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseStats {
    pub atk: i32,
    pub armor: i32,
    pub speed: i32,
    pub hp: i32,
    pub range: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Breakdown {
    pub atk: String,
    pub base: BaseStats,
    pub atk_parts: StatParts,
    pub armor_formula: String,
    pub hp_formula: String,
    pub speed_formula: String,
    pub range_formula: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DefenseSummary {
    pub name: Option<String>,
    pub count: i64,
    pub hp: f64,
    pub armor: f64,
    pub atk: f64,
    pub range: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WallSummary {
    pub hp: i64,
    pub armor: i64,
    pub label: String,
    pub infinite: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoundLog {
    pub round: i32,
    pub declarations: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heat: Option<Heat>,
    pub actions: Vec<Action>,
    pub end_state: BTreeMap<String, BTreeMap<String, EndValue>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Heat {
    pub round: i32,
    pub stacks: i32,
    pub atk_mult: f64,
    pub armor_mult: f64,
}

impl RoundLog {
    pub fn new(round: i32) -> Self {
        Self {
            round,
            ..RoundLog::default()
        }
    }
}

/// `endState` values are either a troop/durability count (long) or display text.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EndValue {
    Num(i64),
    Text(String),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    pub actor: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pos: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(rename = "move", skip_serializing_if = "Option::is_none")]
    pub move_event: Option<MoveEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold: Option<String>,
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dist: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calc: Option<Calc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dodged: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counter: Option<Box<Action>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counter_blocked: Option<CounterBlocked>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub splash: Option<Splash>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reflect: Option<Reflect>,
}

impl Action {
    pub fn new(actor: impl Into<String>, action: impl Into<String>) -> Self {
        Self {
            actor: actor.into(),
            action: action.into(),
            ..Action::default()
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveEvent {
    pub from: f64,
    pub to: f64,
    pub dist: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Calc {
    pub base: i64,
    pub decay: f64,
    pub type_bonus: f64,
    pub formation_counter: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill_bonus: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crit: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub race_counter: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub armor: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub per_unit: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub armor_absorbed: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub real: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub losses: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_left: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CounterBlocked {
    pub reason: String,
    pub dist: f64,
    pub range: f64,
    pub unit: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Splash {
    pub actor: String,
    pub action: String,
    pub target: String,
    pub result: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reflect {
    pub actor: String,
    pub unit: String,
    pub ratio: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dodged: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damage: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub losses: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<i64>,
    pub result: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LossReportSide {
    pub side: String,
    pub lines: Vec<LossLine>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LossLine {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_hp: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_hp: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub infinite: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub armor: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub troop_type: Option<i32>,
}

#[derive(Debug, Clone, Default)]
pub struct Command {
    pub troop_type: Option<i32>,
    pub action: Option<String>,
    pub target_type: Option<i32>,
}
