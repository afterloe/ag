//! Faithful Rust port of `com.ag.domain.battle.BattleEngine` (Java).
//!
//! All numeric conventions mirror Java: `i64` for `long`, `i32` for `int`, `f64`
//! for `double`, integer truncation via `as i64`, `Math.round` via
//! [`crate::util::java_round`], and a bit-exact `java.util.Random`.

use crate::config::{self, FormationDef};
use crate::model::*;
use crate::rng::JavaRandom;
use crate::util::{fmt_num, java_double_to_string, java_round, round2};
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

/// HP tech multiplier by level (10.5.5 table).
const HP_TECH: [f64; 11] = [
    1.0, 1.08, 1.16, 1.25, 1.37, 1.52, 1.71, 1.95, 2.25, 2.60, 3.00,
];

/// Wall durability at/above this is treated as infinite (phantom body).
pub const INFINITE_HP: f64 = 1e11;

const HEAT_FROM_ROUND: i32 = 28;
const HEAT_ATK_MULT: f64 = 1.10;
const HEAT_ARMOR_MULT: f64 = 0.90;

const SKILLS: [&str; 12] = [
    "势如破竹",
    "固若金汤",
    "要塞齐射",
    "军魂不灭",
    "制空",
    "锋线突击",
    "舰阵",
    "一击致命",
    "连战",
    "闪转腾挪",
    "还击",
    "明察秋毫",
];
const SKILL_ROMAN: [&str; 3] = ["I", "II", "III"];

// ------------------------------------------------------------------ internals

#[derive(Debug, Clone)]
pub(crate) struct BUnit {
    pub(crate) side_name: String,
    pub(crate) name: String,
    pub(crate) label: String,
    pub(crate) troop_type: i32,
    pub(crate) count: i64,
    pub(crate) start_count: i64,
    pub(crate) start_hp: f64,
    pub(crate) pos: f64,
    pub(crate) atk: f64,
    pub(crate) armor: f64,
    pub(crate) speed: f64,
    pub(crate) hp: f64,
    pub(crate) range: f64,
    pub(crate) base_atk: f64,
    pub(crate) base_armor: f64,
    pub(crate) base_speed: f64,
    pub(crate) base_hp: f64,
    pub(crate) base_range: f64,
    pub(crate) officer_atk_mult: f64,
    pub(crate) tech_atk_mult: f64,
    pub(crate) formation_atk_mult: f64,
    pub(crate) officer_armor_mult: f64,
    pub(crate) tech_armor_mult: f64,
    pub(crate) formation_armor_mult: f64,
    pub(crate) officer_speed_mult: f64,
    pub(crate) tech_speed_mult: f64,
    pub(crate) formation_speed_mult: f64,
    pub(crate) tech_hp_mult: f64,
    pub(crate) formation_hp_mult: f64,
    pub(crate) tech_range_mult: f64,
    pub(crate) formation_range_add: f64,
    pub(crate) race_attr_mult: f64,
    pub(crate) race_range_mult: f64,
    pub(crate) vs_ground: f64,
    pub(crate) vs_air: f64,
    pub(crate) vs_sea: f64,
    pub(crate) vs_fort: f64,
    pub(crate) truck: bool,
    pub(crate) movable: bool,
    pub(crate) defense_weapon: bool,
    pub(crate) initiative: f64,
}

impl Default for BUnit {
    fn default() -> Self {
        Self {
            side_name: String::new(),
            name: String::new(),
            label: String::new(),
            troop_type: 0,
            count: 0,
            start_count: 0,
            start_hp: 0.0,
            pos: 0.0,
            atk: 0.0,
            armor: 0.0,
            speed: 0.0,
            hp: 0.0,
            range: 0.0,
            base_atk: 0.0,
            base_armor: 0.0,
            base_speed: 0.0,
            base_hp: 0.0,
            base_range: 0.0,
            officer_atk_mult: 1.0,
            tech_atk_mult: 1.0,
            formation_atk_mult: 1.0,
            officer_armor_mult: 1.0,
            tech_armor_mult: 1.0,
            formation_armor_mult: 1.0,
            officer_speed_mult: 1.0,
            tech_speed_mult: 1.0,
            formation_speed_mult: 1.0,
            tech_hp_mult: 1.0,
            formation_hp_mult: 1.0,
            tech_range_mult: 1.0,
            formation_range_add: 0.0,
            race_attr_mult: 1.0,
            race_range_mult: 1.0,
            vs_ground: 0.0,
            vs_air: 0.0,
            vs_sea: 0.0,
            vs_fort: 0.0,
            truck: false,
            movable: false,
            defense_weapon: false,
            initiative: 0.0,
        }
    }
}

impl BUnit {
    fn total_hp(&self) -> f64 {
        self.hp * self.count as f64
    }
}

#[derive(Debug, Clone, Copy)]
struct FormationBonus {
    atk: f64,
    def: f64,
    speed: f64,
    hp: f64,
    range: f64,
    initiative: f64,
}

/// `formationBonus(f, level)` as a map — it also carries non-stat level keys
/// (dodge/crit) because Java copies every unknown level entry with `1 + value`.
fn formation_bonus_map(f: Option<&FormationDef>, level: i32) -> BTreeMap<String, f64> {
    let mut out: BTreeMap<String, f64> = BTreeMap::new();
    for (k, v) in [
        ("atk", 1.0),
        ("def", 1.0),
        ("speed", 1.0),
        ("hp", 1.0),
        ("range", 0.0),
        ("initiative", 0.0),
    ] {
        out.insert(k.to_string(), v);
    }
    let Some(f) = f else {
        return out;
    };
    if f.levels.is_empty() || level < 1 {
        return out;
    }
    let idx = std::cmp::min(4, (level - 1) as usize);
    let Some(lv) = f.levels.get(idx) else {
        return out;
    };
    if let Some(v) = lv.range {
        out.insert("range".to_string(), v);
    }
    if let Some(v) = lv.initiative {
        out.insert("initiative".to_string(), v);
    }
    for (k, v) in [
        ("atk", lv.atk),
        ("def", lv.def),
        ("speed", lv.speed),
        ("hp", lv.hp),
        ("dodge", lv.dodge),
        ("crit", lv.crit),
    ] {
        if let Some(v) = v {
            out.insert(k.to_string(), 1.0 + v);
        }
    }
    out
}

fn bonus_value(m: &BTreeMap<String, f64>, key: &str) -> f64 {
    *m.get(key).unwrap_or(&0.0)
}

fn to_bonus(m: &BTreeMap<String, f64>) -> FormationBonus {
    FormationBonus {
        atk: bonus_value(m, "atk"),
        def: bonus_value(m, "def"),
        speed: bonus_value(m, "speed"),
        hp: bonus_value(m, "hp"),
        range: bonus_value(m, "range"),
        initiative: bonus_value(m, "initiative"),
    }
}

fn side_of<'a>(snap: &'a BattleSnapshot, side_name: &str) -> &'a Side {
    if side_name == "进攻方" {
        &snap.attacker
    } else {
        &snap.defender
    }
}

fn side_formation_id(snap: &BattleSnapshot, side_name: &str) -> i32 {
    side_of(snap, side_name).formation_id
}

fn side_formation_level(snap: &BattleSnapshot, side_name: &str) -> i32 {
    side_of(snap, side_name).formation_level
}

fn skills_flat<'a>(snap: &'a BattleSnapshot, side_name: &str) -> &'a [Skill] {
    side_of(snap, side_name)
        .officer
        .as_ref()
        .and_then(|o| o.skills.as_deref())
        .unwrap_or(&[])
}

fn skill_pct(id: i32, lv: i32) -> i32 {
    match id {
        1 | 2 => match lv {
            1 => 5,
            2 => 10,
            _ => 30,
        },
        4 => match lv {
            1 => 5,
            2 => 10,
            _ => 20,
        },
        _ => 0,
    }
}

fn trigger_pct(id: i32, lv: i32) -> i32 {
    match id {
        8 => match lv {
            1 => 20,
            2 => 40,
            _ => 60,
        },
        9 | 10 => match lv {
            1 => 10,
            2 => 20,
            _ => 30,
        },
        _ => 0,
    }
}

fn counter_coef(lv: i32) -> f64 {
    match lv {
        1 => 0.6,
        2 => 0.8,
        _ => 1.0,
    }
}

fn category_of(troop_type: i32) -> &'static str {
    if troop_type <= 0 {
        return "fort";
    }
    config::troop(troop_type)
        .map(|t| t.category)
        .unwrap_or("land")
}

fn race_dodge_add(snap: &BattleSnapshot, side_name: &str) -> f64 {
    side_of(snap, side_name)
        .race_id
        .and_then(config::race)
        .map(|r| r.dodge_rate_add)
        .unwrap_or(0.0)
}

fn race_crit_add(snap: &BattleSnapshot, side_name: &str) -> f64 {
    side_of(snap, side_name)
        .race_id
        .and_then(config::race)
        .map(|r| r.crit_rate_add)
        .unwrap_or(0.0)
}

fn side_dodge_rate_impl(
    rnd: &mut JavaRandom,
    snap: &BattleSnapshot,
    side_name: &str,
    round: i32,
) -> f64 {
    let mut rate = 0.0;
    if let Some(f) = config::formation(side_formation_id(snap, side_name)) {
        if !f.levels.is_empty() && side_formation_level(snap, side_name) >= 1 {
            let idx = std::cmp::min(4, (side_formation_level(snap, side_name) - 1) as usize);
            if let Some(lv) = f.levels.get(idx) {
                if let Some(d) = lv.dodge {
                    rate = d;
                }
            }
        }
    }
    for sk in skills_flat(snap, side_name) {
        if sk.id == 10
            && round <= sk.level
            && rnd.next_double() * 100.0 < trigger_pct(10, sk.level) as f64
        {
            rate += skill_pct(10, sk.level) as f64 / 100.0;
        }
    }
    rate + race_dodge_add(snap, side_name)
}

fn side_crit_rate_impl(
    rnd: &mut JavaRandom,
    snap: &BattleSnapshot,
    side_name: &str,
    round: i32,
) -> f64 {
    let mut rate = 0.0;
    if let Some(f) = config::formation(side_formation_id(snap, side_name)) {
        if !f.levels.is_empty() {
            let level = side_formation_level(snap, side_name);
            if level >= 1 {
                let idx = std::cmp::min(4, (level - 1) as usize);
                if let Some(lv) = f.levels.get(idx) {
                    if let Some(c) = lv.crit {
                        rate = c;
                    }
                }
            }
        }
    }
    for sk in skills_flat(snap, side_name) {
        if sk.id == 8
            && round <= sk.level
            && rnd.next_double() * 100.0 < trigger_pct(8, sk.level) as f64
        {
            rate += skill_pct(8, sk.level) as f64 / 100.0;
        }
    }
    rate + race_crit_add(snap, side_name)
}

// ------------------------------------------------------------------ phantom extension

/// Runtime state for `PhantomBattleEngine` (activity rules layered on the core engine).
#[derive(Debug, Clone)]
pub struct PhantomOptions {
    pub allowed_skill_ids: Vec<i32>,
    pub skill_levels: Vec<i32>,
    pub revive_after_rounds: i32,
    pub revive_base_chance: i32,
    pub revive_chance_step: i32,
    pub reflect_start_round: i32,
    pub reflect_chance_percent: i32,
    pub reflect_ratio_percent: i32,
}

impl Default for PhantomOptions {
    fn default() -> Self {
        Self {
            allowed_skill_ids: Vec::new(),
            skill_levels: vec![1, 2, 3],
            revive_after_rounds: 3,
            revive_base_chance: 20,
            revive_chance_step: 20,
            reflect_start_round: 20,
            reflect_chance_percent: 30,
            reflect_ratio_percent: 30,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct PhantomExt {
    pub(crate) rnd: JavaRandom,
    pub(crate) allowed_skill_ids: Vec<i32>,
    pub(crate) skill_levels: Vec<i32>,
    pub(crate) revive_after_rounds: i32,
    pub(crate) revive_base_chance: i32,
    pub(crate) revive_chance_step: i32,
    pub(crate) dead_since_round: i32,
    pub(crate) revive_attempts: i32,
    pub(crate) revived_this_round: bool,
    pub(crate) reflect_start_round: i32,
    pub(crate) reflect_chance_percent: i32,
    pub(crate) reflect_ratio_percent: i32,
}

// ------------------------------------------------------------------ engine

pub struct BattleEngine {
    pub(crate) units: Vec<BUnit>,
    pub(crate) wall: Option<usize>,
    pub(crate) l: f64,
    pub(crate) snap: BattleSnapshot,
    pub(crate) rnd: JavaRandom,
    pub(crate) round_no: i32,
    pub(crate) finished: bool,
    pub(crate) finished_winner: Option<String>,
    pub(crate) finished_round: i32,
    pub(crate) commands: HashMap<String, Command>,
    pub(crate) round_log: Vec<RoundLog>,
    pub(crate) current_round: i32,
    pub(crate) ext: Option<PhantomExt>,
}

impl Default for BattleEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl BattleEngine {
    pub fn new() -> Self {
        let mut rnd = JavaRandom::new(0);
        rnd.set_seed(0);
        Self {
            units: Vec::new(),
            wall: None,
            l: 0.0,
            snap: BattleSnapshot::default(),
            rnd,
            round_no: 0,
            finished: false,
            finished_winner: None,
            finished_round: 0,
            commands: HashMap::new(),
            round_log: Vec::new(),
            current_round: 1,
            ext: None,
        }
    }

    // -------------------------------------------------------------- lifecycle

    pub fn fight(&mut self, snap: &BattleSnapshot, seed: i64) -> BattleReport {
        self.init(snap, seed);
        let empty: HashMap<String, Command> = HashMap::new();
        while !self.finished && self.round_no < self.snap.max_rounds {
            self.step(&empty);
        }
        if !self.finished {
            self.finish("DRAW", self.round_no);
        }
        self.result()
    }

    pub fn init(&mut self, snap: &BattleSnapshot, seed: i64) {
        self.snap = snap.clone();
        let mut r0 = if seed == 0 {
            JavaRandom::unseeded()
        } else {
            JavaRandom::new(seed)
        };
        let derived = r0.next_long();
        self.rnd.set_seed(derived);
        self.units.clear();
        self.round_log.clear();
        self.round_no = 0;
        self.finished = false;
        self.finished_winner = None;
        self.finished_round = 0;
        self.commands = HashMap::new();
        self.wall = None;
        self.current_round = 1;

        let attacker = self.snap.attacker.clone();
        self.prepare_side(&attacker, "进攻方", true);
        let defender = self.snap.defender.clone();
        self.prepare_side(&defender, "防守方", false);

        self.l = self.max_range_buffed()
            + self.max_speed_buffed("进攻方")
            + self.max_speed_buffed("防守方")
            + 1.0;
        let l = self.l;
        for u in &mut self.units {
            if u.side_name == "进攻方" {
                u.pos = l;
            }
        }
    }

    fn finish(&mut self, winner: &str, rounds: i32) {
        self.finished = true;
        self.finished_winner = Some(winner.to_string());
        self.finished_round = rounds;
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    pub fn winner(&self) -> Option<&str> {
        self.finished_winner.as_deref()
    }

    pub fn current_round_no(&self) -> i32 {
        self.round_no
    }

    pub fn max_rounds(&self) -> i32 {
        self.snap.max_rounds
    }

    // -------------------------------------------------------------- live state

    /// Java `state()`: live spectator snapshot.
    ///
    /// Keys are inserted in the exact `LinkedHashMap` order used by Java. With
    /// `serde_json`'s `preserve_order` feature the produced [`Value`] keeps that
    /// order (`Map` is backed by `IndexMap`).
    pub fn state(&self) -> Value {
        let mut m = Map::new();
        // Java uses `roundNo`, which this port stores in `round_no`
        // (`current_round` mirrors it after the first `step`, but is 1 before).
        let round_no = self.round_no;
        m.insert("round".to_string(), Value::from(round_no));
        m.insert("maxRounds".to_string(), Value::from(self.snap.max_rounds));
        m.insert("finished".to_string(), Value::from(self.finished));
        m.insert(
            "winner".to_string(),
            serde_json::to_value(&self.finished_winner).unwrap_or(Value::Null),
        );
        m.insert(
            "battlefield".to_string(),
            serde_json::to_value(self.battlefield_info()).unwrap_or(Value::Null),
        );
        m.insert("units".to_string(), self.live_units());

        let mut w = Map::new();
        if let Some(idx) = self.wall {
            if let Some(wall) = self.units.get(idx) {
                w.insert("name".to_string(), Value::from(wall.label.clone()));
                w.insert("label".to_string(), Value::from(wall.label.clone()));
                w.insert(
                    "hp".to_string(),
                    Value::from(java_round(wall.hp.max(0.0))),
                );
                w.insert("startHp".to_string(), Value::from(java_round(wall.start_hp)));
                w.insert(
                    "infinite".to_string(),
                    Value::from(wall.start_hp >= INFINITE_HP),
                );
                w.insert("armor".to_string(), Value::from(round2(wall.armor)));
                w.insert("count".to_string(), Value::from(wall.count));
            }
        }
        m.insert("wall".to_string(), Value::Object(w));

        m.insert(
            "rounds".to_string(),
            serde_json::to_value(&self.round_log).unwrap_or(Value::Null),
        );
        m.insert(
            "panels".to_string(),
            serde_json::to_value(self.panels()).unwrap_or(Value::Null),
        );
        m.insert(
            "heatStacks".to_string(),
            Value::from((round_no - (HEAT_FROM_ROUND - 1)).max(0)),
        );
        m.insert(
            "heatActive".to_string(),
            Value::from(round_no >= HEAT_FROM_ROUND),
        );
        Value::Object(m)
    }

    /// Java `liveUnits()`: one entry per non-wall unit, in unit order.
    ///
    /// Field order matches Java's `LinkedHashMap`; numeric stats use the
    /// engine's Java-compatible `round2` (`Math.round(v * 100) / 100.0`).
    pub fn live_units(&self) -> Value {
        let mut out: Vec<Value> = Vec::new();
        for (idx, u) in self.units.iter().enumerate() {
            if Some(idx) == self.wall {
                continue;
            }
            let mut m = Map::new();
            m.insert("side".to_string(), Value::from(u.side_name.clone()));
            m.insert("name".to_string(), Value::from(u.label.clone()));
            m.insert("label".to_string(), Value::from(u.label.clone()));
            m.insert("troopType".to_string(), Value::from(u.troop_type));
            m.insert("count".to_string(), Value::from(u.count));
            m.insert("startCount".to_string(), Value::from(u.start_count));
            m.insert("pos".to_string(), Value::from(round2(u.pos)));
            m.insert("hp".to_string(), Value::from(round2(u.hp)));
            m.insert("armor".to_string(), Value::from(round2(u.armor)));
            m.insert("atk".to_string(), Value::from(round2(u.atk)));
            m.insert("speed".to_string(), Value::from(round2(u.speed)));
            m.insert("range".to_string(), Value::from(round2(u.range)));
            m.insert("defenseWeapon".to_string(), Value::from(u.defense_weapon));
            m.insert("alive".to_string(), Value::from(u.count > 0));
            out.push(Value::Object(m));
        }
        Value::Array(out)
    }

    /// End a still-unfinished fight with a draw, mirroring `fight()`'s tail.
    pub fn finish_draw(&mut self) {
        if !self.finished {
            self.finish("DRAW", self.round_no);
        }
    }

    // -------------------------------------------------------------- prepare

    fn prepare_side(&mut self, s: &Side, side_name: &str, is_attacker: bool) {
        let f = config::formation(s.formation_id);
        let fb_map = formation_bonus_map(f, s.formation_level);
        let fb = to_bonus(&fb_map);
        let race = s.race_id.and_then(config::race);
        let tech_atk = tech(s, "武器");
        let tech_ar = tech(s, "装甲");
        let tech_rg = tech(s, "火控");
        let tech_sp = tech(s, "推进");
        let tech_hp = tech(s, "生命");
        let (o_mil, o_sch, o_logi) = match &s.officer {
            Some(of) => (of.mil as f64, of.scholar as f64, of.logi as f64),
            None => (0.0, 0.0, 0.0),
        };

        for su in &s.units {
            let Some(t) = config::troop(su.troop_type) else {
                continue;
            };
            let race_attr = match race {
                Some(r) if t.category == r.branch => r.branch_attr_mult,
                _ => 1.0,
            };
            let race_range = race.map(|r| r.range_mult).unwrap_or(1.0);
            let base_atk = su.atk_override.unwrap_or(t.atk as f64);
            let base_armor = su.armor_override.unwrap_or(t.armor as f64);
            let base_speed = su.speed_override.unwrap_or(t.speed as f64);
            let base_hp = su.hp_override.unwrap_or(t.hp as f64);
            let base_range = su.range_override.unwrap_or(t.range as f64);

            let mut u = BUnit::default();
            u.side_name = side_name.to_string();
            u.name = t.name.to_string();
            u.label = su.label.clone().unwrap_or_else(|| t.name.to_string());
            u.troop_type = su.troop_type;
            u.count = su.count;
            u.start_count = su.count;
            u.pos = if is_attacker { f64::NAN } else { 0.0 };
            u.truck = t.name == "卡车";
            u.movable = base_speed > 0.0;
            u.vs_ground = su.vs_ground_override.unwrap_or(t.vs_ground);
            u.vs_air = su.vs_air_override.unwrap_or(t.vs_air);
            u.vs_sea = su.vs_sea_override.unwrap_or(t.vs_sea);
            u.vs_fort = su.vs_fort_override.unwrap_or(t.vs_fort);
            u.base_atk = base_atk;
            u.base_armor = base_armor;
            u.base_speed = base_speed;
            u.base_hp = base_hp;
            u.base_range = base_range;
            u.race_attr_mult = race_attr;
            u.race_range_mult = race_range;
            u.officer_atk_mult = 1.0 + o_mil * 0.004;
            u.tech_atk_mult = 1.0 + 0.10 * tech_atk as f64;
            u.formation_atk_mult = fb.atk;
            u.officer_armor_mult = 1.0 + o_sch * 0.004;
            u.tech_armor_mult = 1.0 + 0.10 * tech_ar as f64;
            u.formation_armor_mult = fb.def;
            u.officer_speed_mult = 1.0 + o_logi * 0.003;
            u.tech_speed_mult = 1.0 + 0.10 * tech_sp as f64;
            u.formation_speed_mult = fb.speed;
            let hp_idx = std::cmp::min(10, tech_hp.max(0) as usize);
            u.tech_hp_mult = HP_TECH[hp_idx];
            u.formation_hp_mult = fb.hp;
            u.tech_range_mult = 1.0 + 0.10 * tech_rg as f64;
            u.formation_range_add = fb.range;
            u.atk =
                base_atk * race_attr * u.officer_atk_mult * u.tech_atk_mult * u.formation_atk_mult;
            u.armor = base_armor
                * race_attr
                * u.officer_armor_mult
                * u.tech_armor_mult
                * u.formation_armor_mult;
            u.speed = base_speed
                * race_attr
                * u.officer_speed_mult
                * u.tech_speed_mult
                * u.formation_speed_mult;
            if let Some(f) = f {
                if let Some(sm) = f.speed_mod {
                    u.speed *= 1.0 + sm;
                }
            }
            u.hp = base_hp * race_attr * u.tech_hp_mult * u.formation_hp_mult;
            u.range = base_range * race_range * u.tech_range_mult + u.formation_range_add;
            u.initiative = u.speed * (1.0 + fb.initiative);
            u.defense_weapon = false;
            self.units.push(u);
        }

        if let Some(def) = &s.defense {
            for dw in def {
                let mut u = BUnit::default();
                u.side_name = side_name.to_string();
                u.name = dw.name.clone().unwrap_or_default();
                u.label = dw.name.clone().unwrap_or_default();
                u.troop_type = -1;
                u.count = dw.count;
                u.start_count = dw.count;
                u.pos = 0.0;
                u.hp = dw.hp;
                u.armor = dw.armor;
                u.atk = dw.atk;
                u.range = dw.range as f64;
                u.speed = 0.0;
                u.vs_ground = dw.vs_ground;
                u.vs_air = dw.vs_air;
                u.vs_sea = dw.vs_sea;
                u.vs_fort = 0.0;
                u.movable = false;
                u.truck = true;
                u.defense_weapon = true;
                self.units.push(u);
            }
        }

        if s.wall_hp > 0 {
            let mut wall = BUnit::default();
            wall.side_name = side_name.to_string();
            wall.name = "城墙".to_string();
            wall.label = s.wall_label.clone().unwrap_or_else(|| "城墙".to_string());
            wall.troop_type = -1;
            wall.count = 1;
            wall.start_count = 1;
            wall.start_hp = s.wall_hp as f64;
            wall.pos = 0.0;
            wall.hp = s.wall_hp as f64;
            wall.armor = s.wall_armor as f64;
            wall.atk = 0.0;
            wall.range = 0.0;
            wall.movable = false;
            wall.truck = true;
            wall.defense_weapon = false;
            wall.vs_ground = 1.0;
            wall.vs_air = 1.0;
            wall.vs_sea = 1.0;
            wall.vs_fort = 1.0;
            self.wall = Some(self.units.len());
            self.units.push(wall);
        }
    }

    fn max_range_buffed(&self) -> f64 {
        let mut m: f64 = 0.0;
        for u in &self.units {
            if u.troop_type > 0 || u.defense_weapon {
                m = m.max(u.range);
            }
        }
        m
    }

    fn max_speed_buffed(&self, side_name: &str) -> f64 {
        let mut m: f64 = 0.0;
        for u in &self.units {
            if u.side_name == side_name && u.movable && !u.truck && u.troop_type > 0 {
                m = m.max(u.speed);
            }
        }
        m
    }

    // -------------------------------------------------------------- rounds

    pub fn step(&mut self, cmds: &HashMap<String, Command>) -> Option<RoundLog> {
        if self.finished {
            return None;
        }
        self.commands = cmds.clone();
        if self.round_no >= self.snap.max_rounds {
            self.finish("DRAW", self.round_no);
            return None;
        }
        self.round_no += 1;
        self.current_round = self.round_no;

        let mut declarations = self.skill_declarations(self.round_no);
        let mut heat = None;
        self.apply_heat(&mut heat, &mut declarations);
        let mut actions: Vec<Action> = Vec::new();

        let mut order: Vec<usize> = self
            .units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.count > 0 && !u.defense_weapon)
            .map(|(i, _)| i)
            .collect();
        self.sort_units_java(&mut order);
        let defenses: Vec<usize> = self
            .units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.count > 0 && u.defense_weapon)
            .map(|(i, _)| i)
            .collect();

        let mut rd = RoundLog::new(self.round_no);
        for &idx in &order {
            if self.units[idx].count <= 0 {
                continue;
            }
            if Some(idx) == self.wall {
                continue;
            }
            self.act(idx, &mut actions);
            if let Some(w) = self.check_end() {
                rd.declarations = declarations;
                rd.heat = heat;
                rd.actions = actions;
                rd.end_state = self.end_state();
                self.finish(&w, self.round_no);
                self.round_log.push(rd);
                return self.round_log.last().cloned();
            }
        }
        for &idx in &defenses {
            if self.units[idx].count <= 0 {
                continue;
            }
            self.act_defense(idx, &mut actions);
            if let Some(w) = self.check_end() {
                rd.declarations = declarations;
                rd.heat = heat;
                rd.actions = actions;
                rd.end_state = self.end_state();
                self.finish(&w, self.round_no);
                self.round_log.push(rd);
                return self.round_log.last().cloned();
            }
        }
        rd.declarations = declarations;
        rd.heat = heat;
        rd.actions = actions;
        rd.end_state = self.end_state();
        self.round_log.push(rd);
        self.round_log.last().cloned()
    }

    /// Java `List.sort` for small arrays: `countRunAndMakeAscending` + `binarySort`.
    /// (TimSort's merge phase is only reached for >= 32 units; practical armies are
    /// smaller, and for those the comparator is applied through Rust's stable sort.)
    fn sort_units_java(&self, a: &mut Vec<usize>) {
        let n = a.len();
        if n < 2 {
            return;
        }
        if n >= 32 {
            a.sort_by(|&x, &y| self.cmp_unit(x, y));
            return;
        }
        let run_len = self.count_run_and_make_ascending(a, 0, n);
        self.binary_sort(a, 0, n, run_len);
    }

    fn cmp_unit(&self, a: usize, b: usize) -> Ordering {
        let c = self.units[b]
            .initiative
            .total_cmp(&self.units[a].initiative);
        if c != Ordering::Equal {
            return c;
        }
        if self.units[a].side_name == "进攻方" {
            Ordering::Less
        } else {
            Ordering::Greater
        }
    }

    fn count_run_and_make_ascending(&self, a: &mut [usize], lo: usize, hi: usize) -> usize {
        let mut run_hi = lo + 1;
        if run_hi == hi {
            return 1;
        }
        if self.cmp_unit(a[run_hi], a[lo]) == Ordering::Less {
            run_hi += 1;
            while run_hi < hi && self.cmp_unit(a[run_hi], a[run_hi - 1]) == Ordering::Less {
                run_hi += 1;
            }
            a[lo..run_hi].reverse();
        } else {
            run_hi += 1;
            while run_hi < hi && self.cmp_unit(a[run_hi], a[run_hi - 1]) != Ordering::Less {
                run_hi += 1;
            }
        }
        run_hi - lo
    }

    fn binary_sort(&self, a: &mut [usize], lo: usize, hi: usize, start: usize) {
        let mut start = start;
        while start < hi {
            let pivot = a[start];
            let mut left = lo;
            let mut right = start;
            while left < right {
                let mid = (left + right) >> 1;
                if self.cmp_unit(pivot, a[mid]) == Ordering::Less {
                    right = mid;
                } else {
                    left = mid + 1;
                }
            }
            let mut i = start;
            while i > left {
                a[i] = a[i - 1];
                i -= 1;
            }
            a[left] = pivot;
            start += 1;
        }
    }

    fn apply_heat(&mut self, heat_out: &mut Option<Heat>, declarations: &mut Vec<String>) {
        if self.round_no < HEAT_FROM_ROUND {
            return;
        }
        let stacks = self.round_no - HEAT_FROM_ROUND + 1;
        for u in &mut self.units {
            if u.count <= 0 {
                continue;
            }
            u.atk *= HEAT_ATK_MULT;
            u.armor *= HEAT_ARMOR_MULT;
        }
        *heat_out = Some(Heat {
            round: self.round_no,
            stacks,
            atk_mult: java_round(HEAT_ATK_MULT.powi(stacks) * 1000.0) as f64 / 1000.0,
            armor_mult: java_round(HEAT_ARMOR_MULT.powi(stacks) * 1000.0) as f64 / 1000.0,
        });
        if self.round_no == HEAT_FROM_ROUND {
            declarations.push(
                "第28回合起进入白热化：每回合双方攻击 +10%、防御 -10%，回合越久差距越大。"
                    .to_string(),
            );
        }
    }

    fn check_end(&self) -> Option<String> {
        let atk_alive = self
            .units
            .iter()
            .any(|u| u.count > 0 && u.side_name == "进攻方");
        if !atk_alive {
            return Some("DEFENDER".to_string());
        }
        let troops_alive = self.units.iter().any(|u| {
            u.count > 0 && u.side_name == "防守方" && !u.defense_weapon && u.name != "城墙"
        });
        let defense_alive = self.units.iter().any(|u| u.count > 0 && u.defense_weapon);
        if self.snap.conquest {
            if !troops_alive
                && !defense_alive
                && (self.wall.is_none() || self.units[self.wall.unwrap()].hp <= 0.0)
            {
                return Some("ATTACKER".to_string());
            }
        } else if !troops_alive && !defense_alive {
            return Some("ATTACKER".to_string());
        }
        None
    }

    // -------------------------------------------------------------- skills

    fn side_skills(&self, side_name: &str) -> &[Skill] {
        skills_flat(&self.snap, side_name)
    }

    fn skill_declarations(&self, round: i32) -> Vec<String> {
        let mut out = Vec::new();
        for side_name in ["进攻方", "防守方"] {
            let s = side_of(&self.snap, side_name);
            let Some(of) = &s.officer else { continue };
            let Some(skills) = &of.skills else { continue };
            let officer_name = of.name.clone().unwrap_or_else(|| "null".to_string());
            for sk in skills {
                let id = sk.id;
                let lv = sk.level;
                let roman = SKILL_ROMAN[std::cmp::min(2, std::cmp::max(0, lv - 1) as usize)];
                match id {
                    1 => {
                        if (round - 1) % 3 == 0 {
                            out.push(format!(
                                "第{}回合 {}军官{}发动技能【势如破竹】{}：{}全军攻击 +{}%（本回合生效，每3回合爆发1次）",
                                round, side_name, officer_name, roman, side_name,
                                skill_pct(id, lv)
                            ));
                        }
                    }
                    2 => {
                        if (round - 1) % 3 == 0 {
                            out.push(format!(
                                "第{}回合 {}军官{}发动技能【固若金汤】{}：{}全军防御 +{}%（本回合生效）",
                                round, side_name, officer_name, roman, side_name,
                                skill_pct(id, lv)
                            ));
                        }
                    }
                    4 => {
                        if (round - 1) % 3 == 0 {
                            out.push(format!(
                                "第{}回合 {}军官{}发动技能【军魂不灭】{}：{}部队战损 −{}（本回合生效）",
                                round, side_name, officer_name, roman, side_name,
                                skill_pct(id, lv)
                            ));
                        }
                    }
                    5 | 6 | 7 => {
                        if round == 1 {
                            out.push(format!(
                                "第1回合 {}军官{}发动技能【{}】{}：前 3 回合生效（速度 +{}%、附加属性 +5%）",
                                side_name,
                                officer_name,
                                SKILLS[(id - 1) as usize],
                                roman,
                                lv * 10
                            ));
                        }
                    }
                    8 | 9 | 10 => {
                        if round <= lv {
                            out.push(format!(
                                "第{}回合 {}军官{}的【{}】{}进入第 {}/{} 回合窗口，按 {}% 判定本回合是否触发",
                                round,
                                side_name,
                                officer_name,
                                SKILLS[(id - 1) as usize],
                                roman,
                                round,
                                lv,
                                trigger_pct(id, lv)
                            ));
                        }
                    }
                    11 => {
                        if round == 1 {
                            out.push(format!(
                                "{}军官{}持有全程被动【还击】{}：受到伤害时必定反击，反击伤害 ×{}",
                                side_name,
                                officer_name,
                                roman,
                                java_double_to_string(counter_coef(lv))
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
        out
    }

    fn skill_atk_mult(&self, side_name: &str, round: i32) -> f64 {
        for sk in self.side_skills(side_name) {
            if sk.id == 1 && (round - 1) % 3 == 0 {
                return 1.0 + skill_pct(1, sk.level) as f64 / 100.0;
            }
        }
        1.0
    }

    fn skill_def_mult(&self, side_name: &str, round: i32) -> f64 {
        for sk in self.side_skills(side_name) {
            if sk.id == 2 && (round - 1) % 3 == 0 {
                return 1.0 + skill_pct(2, sk.level) as f64 / 100.0;
            }
        }
        1.0
    }

    fn skill_loss_reduce(&self, side_name: &str, round: i32) -> f64 {
        for sk in self.side_skills(side_name) {
            if sk.id == 4 && (round - 1) % 3 == 0 {
                return skill_pct(4, sk.level) as f64 / 100.0;
            }
        }
        0.0
    }

    fn b_group_bonus(&self, side_name: &str, category: &str, round: i32) -> Option<[f64; 2]> {
        if round > 3 {
            return None;
        }
        let want_id = match category {
            "air" => 5,
            "land" => 6,
            "sea" => 7,
            _ => -1,
        };
        for sk in self.side_skills(side_name) {
            if sk.id == want_id {
                return Some([1.0 + sk.level as f64 * 0.10, 1.05]);
            }
        }
        None
    }

    fn b_group_def_bonus(&self, side_name: &str, category: &str, round: i32) -> f64 {
        if round > 3 {
            return 1.0;
        }
        let want_id = if category == "sea" { 7 } else { -1 };
        for sk in self.side_skills(side_name) {
            if sk.id == want_id {
                return 1.05;
            }
        }
        1.0
    }

    fn b_group_range_fix(&self, u_idx: usize, round: i32) -> f64 {
        if round > 3 {
            return 1.0;
        }
        let cat = category_of(self.units[u_idx].troop_type);
        let bg = self.b_group_bonus(&self.units[u_idx].side_name.clone(), cat, round);
        if cat == "land" && bg.is_some() {
            1.05
        } else {
            1.0
        }
    }

    fn c_skill_active(&self, side_name: &str, round: i32) -> bool {
        self.side_skills(side_name)
            .iter()
            .any(|sk| sk.id == 8 && round <= sk.level)
    }

    fn counter_skill_coef(&self, side_name: &str) -> f64 {
        for sk in self.side_skills(side_name) {
            if sk.id == 11 {
                return counter_coef(sk.level);
            }
        }
        0.0
    }

    fn counter_mult(&self, atk_idx: usize, target_idx: usize) -> f64 {
        let fa = config::formation(side_formation_id(
            &self.snap,
            &self.units[atk_idx].side_name,
        ));
        let fd = config::formation(side_formation_id(
            &self.snap,
            &self.units[target_idx].side_name,
        ));
        let (Some(fa), Some(fd)) = (fa, fd) else {
            return 1.0;
        };
        if fa.big_counter.contains(&fd.id) {
            return 1.10;
        }
        if fa.small_counter.contains(&fd.id) {
            return 1.05;
        }
        1.0
    }

    fn race_counter_mult(&self, attacker_side: &str, defender_side: &str) -> f64 {
        let a = side_of(&self.snap, attacker_side)
            .race_id
            .and_then(config::race);
        let d = side_of(&self.snap, defender_side)
            .race_id
            .and_then(config::race);
        match (a, d) {
            (Some(a), Some(d)) if a.counters == d.id => 1.0 + a.final_damage_bonus,
            _ => 1.0,
        }
    }

    // -------------------------------------------------------------- actions

    fn act(&mut self, u_idx: usize, actions: &mut Vec<Action>) {
        let round = self.current_round;
        let side = self.units[u_idx].side_name.clone();
        let troop_type = self.units[u_idx].troop_type;
        let key = format!("{}:{}", side, troop_type);
        let cmd = self.commands.get(&key).cloned();
        let cmd_action = cmd
            .as_ref()
            .and_then(|c| c.action.clone())
            .unwrap_or_else(|| "ADVANCE".to_string());
        let preferred = cmd.as_ref().and_then(|c| c.target_type);

        let my_range = self.units[u_idx].range * self.b_group_range_fix(u_idx, round);
        let in_range = self.choose_target(u_idx, preferred, my_range);
        let kite_hold = match in_range {
            Some(t) => self.units[t].troop_type > 0 && self.shot_decay(u_idx, t, my_range) >= 0.9,
            None => false,
        };

        let mut move_ev: Option<MoveEvent> = None;
        if self.units[u_idx].movable && !self.units[u_idx].truck && cmd_action != "HOLD" {
            let mut sp = self.units[u_idx].speed;
            if let Some(bg) = self.b_group_bonus(&side, category_of(troop_type), round) {
                sp *= bg[0];
            }
            if cmd_action == "BACK" {
                let pos = self.units[u_idx].pos;
                let mut np = if side == "进攻方" {
                    pos + sp
                } else {
                    pos - sp
                };
                np = np.max(0.0).min(self.l);
                if np != pos {
                    move_ev = Some(self.move_event(u_idx, np));
                }
            } else if !kite_hold {
                if let Some(aim) = self.choose_move_target(u_idx, preferred) {
                    let desired = if self.units[aim].troop_type < 0 {
                        0.0
                    } else {
                        (my_range * 0.75).max(0.0)
                    };
                    let pos = self.units[u_idx].pos;
                    let aim_pos = self.units[aim].pos;
                    let mut np;
                    if side == "进攻方" {
                        np = (aim_pos + desired).max(pos - sp);
                        np = pos.min(np);
                    } else {
                        np = (aim_pos - desired).min(pos + sp);
                        np = pos.max(np);
                    }
                    np = np.max(0.0).min(self.l);
                    if np != pos {
                        move_ev = Some(self.move_event(u_idx, np));
                    }
                }
            }
        }

        let target = self.choose_target(u_idx, preferred, my_range);
        let mut a = Action::new(
            format!(
                "{}·{}",
                self.units[u_idx].side_name, self.units[u_idx].label
            ),
            "",
        );
        a.pos = Some(round2(self.units[u_idx].pos));
        if cmd.is_some() {
            let mut command = cmd_action.clone();
            if let Some(p) = preferred {
                command.push_str(&format!("→{}", p));
            }
            a.command = Some(command);
        }
        if let Some(m) = move_ev.clone() {
            a.move_event = Some(m);
        }
        if kite_hold && move_ev.is_none() {
            a.hold = Some("射程保持（距离衰减≥0.9）".to_string());
        }
        let Some(t) = target else {
            a.action = if cmd_action == "HOLD" {
                "待机".to_string()
            } else if preferred.is_some() {
                "移动（指定目标不在射程）".to_string()
            } else {
                "移动".to_string()
            };
            actions.push(a);
            return;
        };
        if round == 1 && self.units[u_idx].side_name == "进攻方" {
            a.action = if move_ev.is_some() {
                "推进（首回合不攻击）".to_string()
            } else {
                "待机（首回合不攻击）".to_string()
            };
            actions.push(a);
            return;
        }
        a.action = "攻击".to_string();
        let tb = self.type_bonus(u_idx, t);
        self.attack(u_idx, t, tb, &mut a, round, actions);
        actions.push(a);
    }

    fn act_defense(&mut self, u_idx: usize, actions: &mut Vec<Action>) {
        let round = self.current_round;
        let mut all_range = false;
        for sk in self.side_skills(&self.units[u_idx].side_name) {
            if sk.id == 3 && (round - 1) % 3 == 0 {
                all_range = true;
            }
        }
        let my_range = self.units[u_idx].range;
        let mut target: Option<usize> = None;
        let mut best_bonus = -1.0;
        let mut best_hp = f64::MAX;
        for i in 0..self.units.len() {
            let e = &self.units[i];
            if e.count <= 0 || e.side_name == self.units[u_idx].side_name {
                continue;
            }
            let dist = (self.units[u_idx].pos - e.pos).abs();
            if !all_range && dist > my_range {
                continue;
            }
            let bonus = self.type_bonus(u_idx, i);
            if bonus > best_bonus || (bonus == best_bonus && e.total_hp() < best_hp) {
                best_bonus = bonus;
                best_hp = e.total_hp();
                target = Some(i);
            }
        }
        let mut a = Action::new(
            format!(
                "{}·{}（{} 座）",
                self.units[u_idx].side_name, self.units[u_idx].label, self.units[u_idx].count
            ),
            "",
        );
        let Some(t) = target else {
            a.action = "待机（射程外无目标）".to_string();
            actions.push(a);
            return;
        };
        a.action = if all_range {
            "攻击（要塞齐射：无视距离）".to_string()
        } else {
            "攻击".to_string()
        };
        self.attack(u_idx, t, best_bonus, &mut a, round, actions);
        actions.push(a);
    }

    fn move_event(&mut self, u_idx: usize, np: f64) -> MoveEvent {
        let from = self.units[u_idx].pos;
        self.units[u_idx].pos = np;
        MoveEvent {
            from: round2(from),
            to: round2(np),
            dist: round2((from - np).abs()),
        }
    }

    fn attack(
        &mut self,
        atk_idx: usize,
        target_idx: usize,
        type_bonus: f64,
        a: &mut Action,
        round: i32,
        actions: &mut Vec<Action>,
    ) {
        a.target = Some(format!(
            "{}·{}",
            self.units[target_idx].side_name, self.units[target_idx].label
        ));
        let dist = (self.units[atk_idx].pos - self.units[target_idx].pos).abs();
        let range = if self.units[atk_idx].defense_weapon {
            self.units[atk_idx].range
        } else {
            self.units[atk_idx].range * self.b_group_range_fix(atk_idx, round)
        };
        let decay = if range > 0.0 {
            (1.2 - (dist / range) * 0.4).min(1.2).max(0.8)
        } else {
            1.2
        };
        let base_dmg = self.units[atk_idx].count as f64 * self.units[atk_idx].atk;
        let atk_side = self.units[atk_idx].side_name.clone();
        let target_side = self.units[target_idx].side_name.clone();
        let mut skill_mult = self.skill_atk_mult(&atk_side, round);
        let mut skill_part = 0.0;
        if let Some(bg) = self.b_group_bonus(
            &atk_side,
            category_of(self.units[atk_idx].troop_type),
            round,
        ) {
            skill_mult *= bg[1];
        }
        if skill_mult > 1.0 {
            skill_part = base_dmg
                * decay
                * type_bonus
                * self.counter_mult(atk_idx, target_idx)
                * (skill_mult - 1.0);
        }
        let counter_m = self.counter_mult(atk_idx, target_idx);
        let dodge_rate = side_dodge_rate_impl(&mut self.rnd, &self.snap, &target_side, round);
        let dodged = self.rnd.next_double() * 100.0 < dodge_rate * 100.0;

        a.dist = Some(round2(dist));
        let mut calc = Calc {
            base: java_round(base_dmg),
            decay: round2(decay),
            type_bonus: round2(type_bonus),
            formation_counter: round2(counter_m),
            ..Calc::default()
        };
        if skill_mult > 1.0 {
            calc.skill_bonus = Some(java_round(skill_part));
        }
        if dodged {
            a.calc = Some(calc);
            a.dodged = Some(true);
            a.result = Some("目标闪避成功，本次攻击完全无效".to_string());
            return;
        }
        let crit_rate = side_crit_rate_impl(&mut self.rnd, &self.snap, &atk_side, round);
        let crit = self.rnd.next_double() * 100.0 < crit_rate * 100.0;
        let crit_mult = if crit {
            if self.c_skill_active(&atk_side, round) {
                2.5
            } else {
                1.5
            }
        } else {
            1.0
        };
        if crit {
            calc.crit = Some(crit_mult);
        }

        let effective_armor = self.units[target_idx].armor
            * self.skill_def_mult(&target_side, round)
            * self.b_group_def_bonus(
                &target_side,
                category_of(self.units[target_idx].troop_type),
                round,
            );
        let per_unit_atk = self.units[atk_idx].atk * decay * skill_mult * crit_mult;
        let attack_before_armor = per_unit_atk * type_bonus;
        let per_unit_real = (attack_before_armor - effective_armor).max(0.0);
        let mut total = per_unit_real * self.units[atk_idx].count as f64 * counter_m;
        let race_m = self.race_counter_mult(&atk_side, &target_side);
        if race_m != 1.0 {
            total *= race_m;
            calc.race_counter = Some(race_m);
        }
        calc.armor = Some(round2(effective_armor));
        calc.per_unit = Some(round2(per_unit_real));
        calc.total = Some(java_round(total));
        calc.armor_absorbed = Some(java_round(
            attack_before_armor.min(effective_armor) * self.units[atk_idx].count as f64,
        ));
        calc.real = Some(java_round(total));
        let real = total;

        if self.units[target_idx].troop_type == -1 && self.units[target_idx].name == "城墙" {
            self.units[target_idx].hp -= real;
            let hp = self.units[target_idx].hp;
            let label = self.units[target_idx].label.clone();
            a.result = Some(format!(
                "对{}造成伤害 {}{}",
                label,
                fmt_num(real),
                if hp <= 0.0 { "（已击穿）" } else { "" }
            ));
            self.units[target_idx].hp = hp.max(0.0);
            if self.units[target_idx].hp <= 0.0 {
                self.units[target_idx].count = 0;
            }
            a.calc = Some(calc);
            self.on_body_hit(atk_idx, target_idx, real, a);
            return;
        }
        a.calc = Some(calc);
        if real <= 0.0 {
            a.result = Some("装甲完全吸收，0 损失".to_string());
            return;
        }
        let mut losses = (real / self.units[target_idx].hp).floor() as i64;
        let reduce = self.skill_loss_reduce(&target_side, round);
        if reduce > 0.0 {
            losses = java_round(losses as f64 * (1.0 - reduce));
        }
        let before = self.units[target_idx].count;
        self.units[target_idx].count = (self.units[target_idx].count - losses).max(0);
        if let Some(c) = a.calc.as_mut() {
            c.losses = Some(losses);
            c.target_left = Some(self.units[target_idx].count);
        }
        let target_label = self.units[target_idx].label.clone();
        a.result = Some(if losses <= 0 {
            "伤害不足，未掉兵".to_string()
        } else if self.units[target_idx].count == 0 {
            format!("{} 全灭", target_label)
        } else {
            format!(
                "{} 损失 {}（剩余 {}）",
                target_label, losses, self.units[target_idx].count
            )
        });

        if self.units[target_idx].count > 0
            && !self.units[target_idx].defense_weapon
            && self.units[target_idx].name != "城墙"
            && self.units[target_idx].range > 0.0
        {
            let coef = self.counter_skill_coef(&target_side);
            if coef > 0.0 {
                if dist <= self.units[target_idx].range {
                    let mut ca = Action::new(
                        format!("{}·{}", target_side, self.units[target_idx].label),
                        format!("反击（还击技能 ×{}）", java_double_to_string(coef)),
                    );
                    let tb2 = self.type_bonus(target_idx, atk_idx);
                    self.attack(target_idx, atk_idx, tb2, &mut ca, round, actions);
                    a.counter = Some(Box::new(ca));
                } else {
                    a.counter_blocked = Some(CounterBlocked {
                        reason: "超出射程".to_string(),
                        dist: round2(dist),
                        range: round2(self.units[target_idx].range),
                        unit: self.units[target_idx].label.clone(),
                    });
                }
            }
        }

        if self.units[target_idx].count == 0 && before > 0 {
            let remaining_hp = before as f64 * self.units[target_idx].hp;
            let overflow = real - remaining_hp;
            if overflow > 0.0 {
                if let Some(near) = self.nearest_enemy(target_idx, atk_idx) {
                    if self.units[near].name != "城墙" {
                        let splash_dmg = overflow * 0.5;
                        let near_side = self.units[near].side_name.clone();
                        let near_armor = self.units[near].armor
                            * self.skill_def_mult(&near_side, round)
                            * self.b_group_def_bonus(
                                &near_side,
                                category_of(self.units[near].troop_type),
                                round,
                            );
                        let s_real = (splash_dmg - near_armor).max(0.0);
                        let near_label = self.units[near].label.clone();
                        let mut sa = Splash {
                            actor: format!("{}·{}", atk_side, self.units[atk_idx].label),
                            action: format!("溅射（溢出 {} ×50%）", java_round(overflow)),
                            target: format!("{}·{}", near_side, near_label),
                            result: String::new(),
                        };
                        if s_real > 0.0 {
                            let s_loss = self.units[near]
                                .count
                                .min((s_real / self.units[near].hp).floor() as i64);
                            let s_before = self.units[near].count;
                            self.units[near].count = (s_before - s_loss).max(0);
                            sa.result = format!(
                                "{} 损失 {}（剩余 {}）{}",
                                near_label,
                                s_loss,
                                self.units[near].count,
                                if self.units[near].count == 0 {
                                    " 全灭"
                                } else {
                                    ""
                                }
                            );
                        } else {
                            sa.result = format!("被 {} 装甲吸收，0 损失", near_label);
                        }
                        a.splash = Some(sa);
                    }
                }
            }
        }
    }

    fn nearest_enemy(&self, target_idx: usize, atk_idx: usize) -> Option<usize> {
        let mut best = None;
        let mut best_dist = f64::MAX;
        let mut best_hp = -1.0;
        for (i, e) in self.units.iter().enumerate() {
            if e.count <= 0
                || e.side_name == self.units[atk_idx].side_name
                || i == target_idx
                || e.name == "城墙"
            {
                continue;
            }
            let d = (self.units[target_idx].pos - e.pos).abs();
            if d < best_dist || (d == best_dist && e.total_hp() > best_hp) {
                best_dist = d;
                best_hp = e.total_hp();
                best = Some(i);
            }
        }
        best
    }

    fn choose_target(&self, u_idx: usize, preferred: Option<i32>, my_range: f64) -> Option<usize> {
        let mut target = None;
        let mut best_bonus = -1.0;
        let mut best_hp = f64::MAX;
        let mut best_dist = f64::MAX;
        let mut best_priority = i32::MAX;
        for (i, e) in self.units.iter().enumerate() {
            if e.count <= 0 || e.side_name == self.units[u_idx].side_name {
                continue;
            }
            if let Some(p) = preferred {
                if e.troop_type != p {
                    continue;
                }
            }
            if e.name == "城墙" && e.hp <= 0.0 {
                continue;
            }
            let dist = (self.units[u_idx].pos - e.pos).abs();
            if dist > my_range {
                continue;
            }
            let priority = if e.name == "城墙" {
                2
            } else if e.defense_weapon {
                1
            } else {
                0
            };
            let bonus = self.type_bonus(u_idx, i);
            let better;
            if priority != best_priority {
                better = priority < best_priority;
            } else if bonus != best_bonus {
                better = bonus > best_bonus;
            } else if (dist - best_dist).abs() > 1e-9 {
                better = dist < best_dist;
            } else {
                better = e.total_hp() < best_hp;
            }
            if better || target.is_none() {
                best_priority = priority;
                best_bonus = bonus;
                best_dist = dist;
                best_hp = e.total_hp();
                target = Some(i);
            }
        }
        target
    }

    fn choose_move_target(&self, u_idx: usize, preferred: Option<i32>) -> Option<usize> {
        let mut best = None;
        let mut best_priority = i32::MAX;
        let mut best_dist = f64::MAX;
        for (i, e) in self.units.iter().enumerate() {
            if e.count <= 0 || e.side_name == self.units[u_idx].side_name {
                continue;
            }
            if let Some(p) = preferred {
                if e.troop_type != p {
                    continue;
                }
            }
            if e.name == "城墙" && e.hp <= 0.0 {
                continue;
            }
            let priority = if e.name == "城墙" {
                2
            } else if e.defense_weapon {
                1
            } else {
                0
            };
            let dist = (self.units[u_idx].pos - e.pos).abs();
            if priority < best_priority || (priority == best_priority && dist < best_dist) {
                best_priority = priority;
                best_dist = dist;
                best = Some(i);
            }
        }
        best
    }

    fn shot_decay(&self, u_idx: usize, target_idx: usize, range: f64) -> f64 {
        if range <= 0.0 {
            return 1.2;
        }
        let dist = (self.units[u_idx].pos - self.units[target_idx].pos).abs();
        (1.2 - (dist / range) * 0.4).min(1.2).max(0.8)
    }

    fn type_bonus(&self, atk_idx: usize, target_idx: usize) -> f64 {
        let target = &self.units[target_idx];
        if target.name == "城墙" || target.defense_weapon {
            return self.units[atk_idx].vs_fort;
        }
        match category_of(target.troop_type) {
            "air" => self.units[atk_idx].vs_air,
            "sea" => self.units[atk_idx].vs_sea,
            _ => self.units[atk_idx].vs_ground,
        }
    }

    // -------------------------------------------------------------- end state

    fn end_state(&self) -> BTreeMap<String, BTreeMap<String, EndValue>> {
        let mut out = BTreeMap::new();
        for side_name in ["进攻方", "防守方"] {
            let mut sm = BTreeMap::new();
            for u in &self.units {
                if u.side_name != side_name {
                    continue;
                }
                if u.troop_type < 0 {
                    if u.name == "城墙" {
                        if u.start_hp >= INFINITE_HP {
                            sm.insert(u.label.clone(), EndValue::Text("∞".to_string()));
                        } else {
                            sm.insert(
                                format!("{}耐久", u.label),
                                EndValue::Num(java_round(u.hp.max(0.0))),
                            );
                        }
                    } else if u.count > 0 {
                        sm.insert(u.label.clone(), EndValue::Text(format!("{} 座", u.count)));
                    }
                } else {
                    sm.insert(u.label.clone(), EndValue::Num(u.count));
                }
            }
            out.insert(side_name.to_string(), sm);
        }
        out
    }

    // -------------------------------------------------------------- result

    pub fn result(&self) -> BattleReport {
        let mut r = BattleReport::default();
        r.battlefield = self.battlefield_info();
        r.panels = self.panels();
        r.rounds = self.round_log.clone();
        r.winner = self
            .finished_winner
            .clone()
            .unwrap_or_else(|| "DRAW".to_string());
        r.total_rounds = self.finished_round;
        r.loss_report = self.loss_report();
        for u in &self.units {
            if u.troop_type < 0 {
                continue;
            }
            let loss = u.start_count - u.count;
            if loss > 0 {
                if u.side_name == "进攻方" {
                    *r.attacker_loss_by_type.entry(u.troop_type).or_insert(0) += loss;
                } else {
                    *r.defender_loss_by_type.entry(u.troop_type).or_insert(0) += loss;
                }
            }
        }
        r
    }

    fn battlefield_info(&self) -> BattlefieldInfo {
        let max_range = self.max_range_buffed();
        let atk_speed = self.max_speed_buffed("进攻方");
        let def_speed = self.max_speed_buffed("防守方");
        let mut sb = String::new();
        sb.push_str(&format!(
            "战场初始化完毕：一维战场长度 {}（加成后最远射程 {} + 进攻方最快速度 {} + 防守方最快速度 {} + 1）。进攻方起点 {}，防守方与城防武器起点 0。首回合进攻方不攻击。",
            fmt_num(self.l),
            fmt_num(max_range),
            fmt_num(atk_speed),
            fmt_num(def_speed),
            fmt_num(self.l)
        ));
        let fa = config::formation(self.snap.attacker.formation_id);
        let fd = config::formation(self.snap.defender.formation_id);
        if let (Some(fa), Some(fd)) = (fa, fd) {
            if fa.big_counter.contains(&fd.id) {
                sb.push_str(&format!(
                    " 阵法克制：进攻方【{}】大克防守方【{}】→ 进攻方全程伤害 ×1.10。",
                    fa.name, fd.name
                ));
            } else if fa.small_counter.contains(&fd.id) {
                sb.push_str(&format!(
                    " 阵法克制：进攻方【{}】小克防守方【{}】→ 进攻方全程伤害 ×1.05。",
                    fa.name, fd.name
                ));
            }
        }
        self.append_formation_summary(&mut sb, &self.snap.attacker, "进攻方");
        self.append_formation_summary(&mut sb, &self.snap.defender, "防守方");
        sb.push_str(" 第28回合起进入白热化：每回合双方攻击 +10%、防御 -10%。");
        if self.snap.defender.wall_label.is_some() {
            sb.push_str(&format!(
                " 本场为域外黑洞：防守方「{}」的{}耐久无限、护甲 0，四肢清空后才能打到躯体；打满 {} 回合仍有部队存活即成功。",
                self.snap.defender.name.clone().unwrap_or_else(|| "null".to_string()),
                self.snap.defender.wall_label.clone().unwrap_or_default(),
                self.snap.max_rounds
            ));
        } else if self.snap.conquest {
            sb.push_str(" 本场为征服战：需清空守军与城防武器并打穿城墙。");
        }
        BattlefieldInfo {
            length: round2(self.l),
            max_range: round2(max_range),
            attacker_fastest: round2(atk_speed),
            defender_fastest: round2(def_speed),
            note: sb,
        }
    }

    fn append_formation_summary(&self, sb: &mut String, s: &Side, label: &str) {
        let f = config::formation(s.formation_id);
        if f.is_none() || s.formation_level < 1 {
            sb.push_str(&format!(" {}阵法：普通（无额外加成）。", label));
            return;
        }
        let f = f.unwrap();
        let fb = formation_bonus_map(Some(f), s.formation_level);
        let mut parts: Vec<String> = Vec::new();
        if bonus_value(&fb, "atk") != 1.0 {
            parts.push(format!("攻击+{}", pct_part(bonus_value(&fb, "atk"))));
        }
        if bonus_value(&fb, "def") != 1.0 {
            parts.push(format!("防御+{}", pct_part(bonus_value(&fb, "def"))));
        }
        if bonus_value(&fb, "hp") != 1.0 {
            parts.push(format!("生命+{}", pct_part(bonus_value(&fb, "hp"))));
        }
        if bonus_value(&fb, "speed") != 1.0 {
            parts.push(format!("速度+{}", pct_part(bonus_value(&fb, "speed"))));
        }
        if bonus_value(&fb, "initiative") != 0.0 {
            parts.push(format!(
                "出手+{}",
                pct_part(1.0 + bonus_value(&fb, "initiative"))
            ));
        }
        if bonus_value(&fb, "range") != 0.0 {
            parts.push(format!("射程+{}", fmt_num(bonus_value(&fb, "range"))));
        }
        sb.push_str(&format!(
            " {}阵法【{}】Lv{}：{}。",
            label,
            f.name,
            s.formation_level,
            if parts.is_empty() {
                "无额外加成".to_string()
            } else {
                parts.join("、")
            }
        ));
    }

    fn formation_counter_info(&self, side_name: &str) -> CounterInfo {
        let self_side = side_of(&self.snap, side_name);
        let other = if side_name == "进攻方" {
            &self.snap.defender
        } else {
            &self.snap.attacker
        };
        let fa = config::formation(self_side.formation_id);
        let fd = config::formation(other.formation_id);
        let target = fd
            .map(|f| f.name.to_string())
            .unwrap_or_else(|| "普通".to_string());
        let (Some(fa), Some(fd)) = (fa, fd) else {
            return CounterInfo {
                mult: 1.0,
                kind: "无".to_string(),
                target,
            };
        };
        let mut mult = 1.0;
        let mut kind = "无";
        if fa.big_counter.contains(&fd.id) {
            mult = 1.10;
            kind = "大克";
        } else if fa.small_counter.contains(&fd.id) {
            mult = 1.05;
            kind = "小克";
        }
        CounterInfo {
            mult,
            kind: kind.to_string(),
            target,
        }
    }

    fn stat_parts(
        base: f64,
        race_mult: f64,
        officer_mult: f64,
        tech_mult: f64,
        _formation_mult: f64,
        final_value: f64,
    ) -> StatParts {
        let race_part = base * (race_mult - 1.0);
        let officer_part = base * race_mult * (officer_mult - 1.0);
        let tech_part = base * race_mult * officer_mult * (tech_mult - 1.0);
        let formation_part = final_value - base - race_part - officer_part - tech_part;
        StatParts {
            base: round2(base),
            race: round2(race_part),
            officer: round2(officer_part),
            tech: round2(tech_part),
            formation: round2(formation_part),
            final_value: round2(final_value),
        }
    }

    fn range_parts(
        base: f64,
        race_mult: f64,
        tech_mult: f64,
        formation_add: f64,
        final_value: f64,
    ) -> StatParts {
        let race_part = base * (race_mult - 1.0);
        let tech_part = base * race_mult * (tech_mult - 1.0);
        StatParts {
            base: round2(base),
            race: round2(race_part),
            officer: 0.0,
            tech: round2(tech_part),
            formation: round2(formation_add),
            final_value: round2(final_value),
        }
    }

    fn stat_formula(label: &str, p: &StatParts) -> String {
        format!(
            "{} {}（基础） + {}（种族） + {}（军官） + {}（科技） + {}（阵法） = {}",
            label,
            fmt_num(p.base),
            fmt_num(p.race),
            fmt_num(p.officer),
            fmt_num(p.tech),
            fmt_num(p.formation),
            fmt_num(p.final_value)
        )
    }

    fn range_formula(p: &StatParts) -> String {
        format!(
            "射程 {}（基础） + {}（种族） + {}（火控科技） + {}（阵法） = {}",
            fmt_num(p.base),
            fmt_num(p.race),
            fmt_num(p.tech),
            fmt_num(p.formation),
            fmt_num(p.final_value)
        )
    }

    fn panels(&self) -> Vec<Panel> {
        let mut out = Vec::new();
        for (idx, s) in [&self.snap.attacker, &self.snap.defender]
            .iter()
            .enumerate()
        {
            let side_name = if idx == 0 { "进攻方" } else { "防守方" };
            let mut m = Panel::default();
            m.side = side_name.to_string();
            m.name = s.name.clone();
            if let Some(of) = &s.officer {
                m.officer = Some(format!(
                    "{}（军事{}/学识{}/后勤{}）",
                    of.name.clone().unwrap_or_else(|| "null".to_string()),
                    of.mil,
                    of.scholar,
                    of.logi
                ));
                m.officer_name = of.name.clone();
                m.officer_stats = Some(OfficerStats {
                    mil: of.mil,
                    scholar: of.scholar,
                    logi: of.logi,
                });
                m.officer_skills = of.skills.clone().unwrap_or_default();
            } else {
                m.officer = None;
                m.officer_name = None;
                m.officer_stats = None;
                m.officer_skills = Vec::new();
            }
            let f = config::formation(s.formation_id);
            m.formation = format!(
                "{} {}级",
                f.map(|f| f.name).unwrap_or("普通"),
                s.formation_level
            );
            m.formation_id = s.formation_id;
            m.formation_level = s.formation_level;
            m.formation_name = f
                .map(|f| f.name.to_string())
                .unwrap_or_else(|| "普通".to_string());
            m.formation_bonus = formation_bonus_map(f, s.formation_level);
            m.formation_counter = self.formation_counter_info(side_name);
            let side_race = s.race_id.and_then(config::race);
            m.race_id = s.race_id;
            m.race_name = side_race.map(|r| r.name.to_string());
            m.race_bonus = match side_race {
                Some(r) => RaceBonus {
                    name: Some(r.name.to_string()),
                    branch: Some(r.branch_name.to_string()),
                    branch_attr_mult: Some(r.branch_attr_mult),
                    range_mult: Some(r.range_mult),
                    crit_rate_add: Some(r.crit_rate_add),
                    dodge_rate_add: Some(r.dodge_rate_add),
                    counters: Some(r.counter_name.to_string()),
                    final_damage_bonus: Some(r.final_damage_bonus),
                },
                None => RaceBonus::default(),
            };
            m.techs = s.techs.clone().unwrap_or_default();
            let mut us = Vec::new();
            for su in &s.units {
                let Some(t) = config::troop(su.troop_type) else {
                    continue;
                };
                let Some(bu) = self
                    .units
                    .iter()
                    .find(|u| u.troop_type == su.troop_type && u.side_name == side_name)
                else {
                    continue;
                };
                let atk_parts = Self::stat_parts(
                    bu.base_atk,
                    bu.race_attr_mult,
                    bu.officer_atk_mult,
                    bu.tech_atk_mult,
                    bu.formation_atk_mult,
                    bu.atk,
                );
                let armor_parts = Self::stat_parts(
                    bu.base_armor,
                    bu.race_attr_mult,
                    bu.officer_armor_mult,
                    bu.tech_armor_mult,
                    bu.formation_armor_mult,
                    bu.armor,
                );
                let hp_parts = Self::stat_parts(
                    bu.base_hp,
                    bu.race_attr_mult,
                    1.0,
                    bu.tech_hp_mult,
                    bu.formation_hp_mult,
                    bu.hp,
                );
                let speed_parts = Self::stat_parts(
                    bu.base_speed,
                    bu.race_attr_mult,
                    bu.officer_speed_mult,
                    bu.tech_speed_mult,
                    bu.formation_speed_mult,
                    bu.speed,
                );
                let range_parts = Self::range_parts(
                    bu.base_range,
                    bu.race_range_mult,
                    bu.tech_range_mult,
                    bu.formation_range_add,
                    bu.range,
                );
                let race_bonus = if bu.race_attr_mult != 1.0 || bu.race_range_mult != 1.0 {
                    Some(RaceUnitBonus {
                        branch_attr_mult: round2(bu.race_attr_mult),
                        range_mult: round2(bu.race_range_mult),
                    })
                } else {
                    None
                };
                let mut um = PanelUnit {
                    troop_type: su.troop_type,
                    name: bu.label.clone(),
                    label: bu.label.clone(),
                    phantom: su.label.is_some(),
                    count: su.count,
                    atk: round2(bu.atk),
                    armor: round2(bu.armor),
                    speed: round2(bu.speed),
                    hp: round2(bu.hp),
                    range: round2(bu.range),
                    race_bonus,
                    atk_parts: atk_parts.clone(),
                    atk_formula: Self::stat_formula("攻击", &atk_parts),
                    armor_parts: armor_parts.clone(),
                    hp_parts: hp_parts.clone(),
                    speed_parts: speed_parts.clone(),
                    range_parts: range_parts.clone(),
                    breakdown: Breakdown {
                        atk: Self::stat_formula("攻击", &atk_parts),
                        base: BaseStats {
                            atk: t.atk,
                            armor: t.armor,
                            speed: t.speed,
                            hp: t.hp,
                            range: t.range,
                        },
                        atk_parts: atk_parts.clone(),
                        armor_formula: Self::stat_formula("装甲", &armor_parts),
                        hp_formula: Self::stat_formula("生命", &hp_parts),
                        speed_formula: Self::stat_formula("速度", &speed_parts),
                        range_formula: Self::range_formula(&range_parts),
                    },
                };
                um.phantom = su.label.is_some();
                us.push(um);
            }
            m.units = us;
            if let Some(def) = &s.defense {
                if !def.is_empty() {
                    m.defense = Some(
                        def.iter()
                            .map(|dw| DefenseSummary {
                                name: dw.name.clone(),
                                count: dw.count,
                                hp: dw.hp,
                                armor: dw.armor,
                                atk: dw.atk,
                                range: dw.range,
                            })
                            .collect(),
                    );
                }
            }
            if s.wall_hp > 0 {
                m.wall = Some(WallSummary {
                    hp: s.wall_hp,
                    armor: s.wall_armor,
                    label: s.wall_label.clone().unwrap_or_else(|| "城墙".to_string()),
                    infinite: s.wall_hp as f64 >= INFINITE_HP,
                });
            }
            out.push(m);
        }
        out
    }

    fn loss_report(&self) -> Vec<LossReportSide> {
        let mut out = Vec::new();
        for side_name in ["进攻方", "防守方"] {
            let mut lines = Vec::new();
            for (idx, u) in self.units.iter().enumerate() {
                if u.side_name != side_name {
                    continue;
                }
                if Some(idx) == self.wall {
                    lines.push(LossLine {
                        kind: "wall".to_string(),
                        name: Some(u.label.clone()),
                        label: Some(u.label.clone()),
                        start_hp: Some(java_round(u.start_hp)),
                        end_hp: Some(java_round(u.hp.max(0.0))),
                        infinite: Some(u.start_hp >= INFINITE_HP),
                        armor: Some(round2(u.armor)),
                        ..LossLine::default()
                    });
                    continue;
                }
                if u.defense_weapon {
                    lines.push(LossLine {
                        kind: "defense".to_string(),
                        name: Some(u.label.clone()),
                        start: Some(u.start_count),
                        end: Some(u.count.max(0)),
                        armor: Some(round2(u.armor)),
                        ..LossLine::default()
                    });
                    continue;
                }
                if u.start_count > 0 {
                    lines.push(LossLine {
                        kind: "troop".to_string(),
                        troop_type: Some(u.troop_type),
                        name: Some(u.label.clone()),
                        label: Some(u.label.clone()),
                        start: Some(u.start_count),
                        end: Some(u.count.max(0)),
                        ..LossLine::default()
                    });
                }
            }
            if !lines.is_empty() {
                out.push(LossReportSide {
                    side: side_name.to_string(),
                    lines,
                });
            }
        }
        out
    }

    // -------------------------------------------------------------- phantom hooks

    pub fn enable_phantom(&mut self, options: &PhantomOptions, seed: i64) {
        let mut rnd = JavaRandom::new(0);
        rnd.set_seed(if seed == 0 {
            unseeded_nanos()
        } else {
            seed.wrapping_mul(31).wrapping_add(7)
        });
        self.ext = Some(PhantomExt {
            rnd,
            allowed_skill_ids: options.allowed_skill_ids.clone(),
            skill_levels: if options.skill_levels.is_empty() {
                vec![1, 2, 3]
            } else {
                options.skill_levels.clone()
            },
            revive_after_rounds: options.revive_after_rounds.max(1),
            revive_base_chance: options.revive_base_chance.max(1).min(100),
            revive_chance_step: options.revive_chance_step.max(1),
            dead_since_round: 0,
            revive_attempts: 0,
            revived_this_round: false,
            reflect_start_round: options.reflect_start_round.max(1),
            reflect_chance_percent: options.reflect_chance_percent.max(1).min(100),
            reflect_ratio_percent: options.reflect_ratio_percent.max(1).min(100),
        });
    }

    pub fn roll_skill(&mut self) {
        let Some(ext) = self.ext.as_mut() else {
            return;
        };
        if ext.allowed_skill_ids.is_empty() {
            return;
        }
        let Some(defender_officer) = self.snap.defender.officer.as_mut() else {
            return;
        };
        let id =
            ext.allowed_skill_ids[ext.rnd.next_int(ext.allowed_skill_ids.len() as i32) as usize];
        let lv = ext.skill_levels[ext.rnd.next_int(ext.skill_levels.len() as i32) as usize];
        defender_officer.skills = Some(vec![Skill { id, level: lv }]);
    }

    pub fn try_revive(&mut self, next_round: i32) -> Option<String> {
        let limbs: Vec<usize> = self
            .units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.side_name == "防守方" && u.troop_type > 0)
            .map(|(i, _)| i)
            .collect();
        if limbs.is_empty() {
            return None;
        }
        let alive: Vec<usize> = limbs
            .iter()
            .copied()
            .filter(|&i| self.units[i].count > 0)
            .collect();
        let ext = self.ext.as_mut().unwrap();
        if !alive.is_empty() {
            ext.dead_since_round = 0;
            ext.revive_attempts = 0;
            return None;
        }
        if ext.dead_since_round == 0 {
            ext.dead_since_round = self.round_no;
            return None;
        }
        let rounds_dead = next_round - ext.dead_since_round;
        if rounds_dead <= ext.revive_after_rounds {
            return None;
        }
        let chance = std::cmp::min(
            100,
            ext.revive_base_chance + ext.revive_attempts * ext.revive_chance_step,
        );
        if ext.rnd.next_int(100) >= chance {
            ext.revive_attempts += 1;
            return Some(format!(
                "第{}回合 域外幻影尝试重塑肢体失败（本次概率 {}%），下回合概率提升。",
                next_round, chance
            ));
        }
        let dead: Vec<usize> = limbs
            .iter()
            .copied()
            .filter(|&i| self.units[i].count <= 0)
            .collect();
        if dead.is_empty() {
            return None;
        }
        let revived = dead[ext.rnd.next_int(dead.len() as i32) as usize];
        self.units[revived].count = self.units[revived].start_count;
        self.units[revived].pos = 0.0;
        ext.revive_attempts = 0;
        ext.dead_since_round = 0;
        ext.revived_this_round = true;
        Some(format!(
            "第{}回合 域外幻影重塑肢体成功（概率 {}%）：{} 满员复活 ×{}，本回合 100% 触发军官技能。",
            next_round, chance, self.units[revived].label, self.units[revived].count
        ))
    }

    pub fn apply_revive_surge(&mut self) -> Vec<(usize, f64, f64)> {
        let (id, lv) = self.current_skill().unwrap_or((0, 1));
        let pct = match id {
            1 | 2 => {
                if lv == 1 {
                    0.05
                } else if lv == 2 {
                    0.10
                } else {
                    0.30
                }
            }
            4 => {
                if lv == 1 {
                    0.05
                } else if lv == 2 {
                    0.10
                } else {
                    0.20
                }
            }
            _ => 0.10,
        };
        let atk_mult = if id == 2 { 1.0 } else { 1.0 + pct };
        let armor_mult = if id == 1 { 1.0 } else { 1.0 + pct };
        let mut saved = Vec::new();
        for i in 0..self.units.len() {
            let u = &self.units[i];
            if u.side_name != "防守方" || u.troop_type <= 0 || u.count <= 0 {
                continue;
            }
            saved.push((i, u.atk, u.armor));
            self.units[i].atk *= atk_mult;
            self.units[i].armor *= armor_mult;
        }
        saved
    }

    pub fn restore_surge(&mut self, saved: &[(usize, f64, f64)]) {
        for &(i, atk, armor) in saved {
            self.units[i].atk = atk;
            self.units[i].armor = armor;
        }
    }

    fn current_skill(&self) -> Option<(i32, i32)> {
        self.snap
            .defender
            .officer
            .as_ref()
            .and_then(|o| o.skills.as_ref())
            .and_then(|s| s.first())
            .map(|s| (s.id, s.level))
    }

    pub fn phantom_step(&mut self, cmds: &HashMap<String, Command>) -> Option<RoundLog> {
        let next_round = self.round_no + 1;
        let revive_note = self.try_revive(next_round);
        self.roll_skill();
        let saved = if self
            .ext
            .as_ref()
            .map(|e| e.revived_this_round)
            .unwrap_or(false)
        {
            Some(self.apply_revive_surge())
        } else {
            None
        };
        let out = self.step(cmds);
        if let Some(saved) = saved {
            self.restore_surge(&saved);
        }
        if let Some(ext) = self.ext.as_mut() {
            ext.revived_this_round = false;
        }
        if out.is_some() {
            if let Some(note) = revive_note {
                if let Some(last) = self.round_log.last_mut() {
                    last.declarations.push(note);
                }
            }
            return self.round_log.last().cloned();
        }
        out
    }

    fn on_body_hit(&mut self, atk_idx: usize, body_idx: usize, real: f64, action: &mut Action) {
        if self.ext.is_none() {
            return;
        }
        let round = self.round_no;
        let Self {
            units,
            rnd,
            snap,
            ext,
            ..
        } = self;
        let ext = ext.as_mut().unwrap();
        if round < ext.reflect_start_round {
            return;
        }
        if ext.rnd.next_int(100) >= ext.reflect_chance_percent {
            return;
        }
        let alive: Vec<usize> = units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.side_name == "进攻方" && u.troop_type > 0 && u.count > 0)
            .map(|(i, _)| i)
            .collect();
        if alive.is_empty() {
            return;
        }
        let victim = alive[ext.rnd.next_int(alive.len() as i32) as usize];
        let victim_label = units[victim].label.clone();
        let body_label = units[body_idx].label.clone();
        let mut rf = Reflect {
            actor: format!("防守方·{}", body_label),
            unit: victim_label.clone(),
            ratio: ext.reflect_ratio_percent,
            result: String::new(),
            ..Reflect::default()
        };
        let dodge = side_dodge_rate_impl(rnd, snap, "进攻方", round);
        if dodge > 0.0 && ext.rnd.next_double() * 100.0 < dodge * 100.0 {
            rf.dodged = Some(true);
            rf.result = format!("反震被 {} 闪避", victim_label);
            action.reflect = Some(rf);
            return;
        }
        let dmg = real * ext.reflect_ratio_percent as f64 / 100.0;
        let hp = units[victim].hp.max(1.0);
        let loss = units[victim].count.min((dmg / hp).floor() as i64);
        units[victim].count = (units[victim].count - loss).max(0);
        rf.damage = Some(java_round(dmg));
        rf.losses = Some(loss);
        rf.left = Some(units[victim].count);
        rf.result = format!(
            "反震 {} 损失 {}（剩余 {}）",
            victim_label, loss, units[victim].count
        );
        action.reflect = Some(rf);
        let _ = atk_idx;
    }
}

fn pct_part(multiplier: f64) -> String {
    format!("{}%", java_round((multiplier - 1.0) * 100.0))
}

fn tech(s: &Side, key: &str) -> i32 {
    s.techs
        .as_ref()
        .and_then(|m| m.get(key).copied())
        .unwrap_or(0)
}

fn unseeded_nanos() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0)
}

/// Deterministic default entry point: mirrors `BattleEngine.fight(snapshot, 1)`.
pub fn simulate(snapshot: &BattleSnapshot) -> BattleReport {
    simulate_with_seed(snapshot, 1)
}

/// `BattleEngine.fight(snapshot, seed)` with the engine RNG derivation.
pub fn simulate_with_seed(snapshot: &BattleSnapshot, seed: i64) -> BattleReport {
    let mut engine = BattleEngine::new();
    engine.fight(snapshot, seed)
}
