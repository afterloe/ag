//! 静态数值配置（与 Java GameConfigHolder 对齐）：config/*.json + 满级常量表。

use serde_json::Value;
use std::path::PathBuf;

pub const CONFIG_VERSION: &str = "0.2.2";

pub const WAREHOUSE_BASE_CAPACITY: i64 = 78_000;
pub const RES_RATE_FACTOR: [f64; 10] = [1.0, 1.0, 1.0, 1.4, 1.9, 2.6, 4.0, 6.0, 9.0, 12.0];
pub const TOWNHALL_CAPACITY: [i64; 11] = [0, 50_000, 60_000, 72_000, 86_400, 103_680, 124_416, 149_299, 179_159, 214_991, 257_989];
pub const TAX_POP_EFFECT: [i64; 6] = [10, 5, 0, -5, -10, -15];
pub const TECH_FOOD: [i64; 10] = [12, 24, 36, 48, 60, 72, 84, 100, 125, 160];
pub const TECH_STONE: [i64; 10] = [10, 20, 30, 40, 50, 60, 70, 85, 105, 135];
pub const TECH_OIL: [i64; 10] = [10, 20, 30, 40, 50, 60, 70, 85, 105, 135];
pub const TECH_RARE: [i64; 10] = [8, 16, 24, 32, 40, 48, 56, 68, 84, 108];
pub const WAREHOUSE_STORAGE_MULT: f64 = 1.35;
pub const BUILD_SLOTS: i64 = 5;
pub const FREE_SLOTS: i64 = 36;
pub const WALL_BUILD_COST: [(&str, i64); 4] = [("food", 900), ("stone", 9000), ("oil", 900), ("rare", 900)];

/// 升级时间系数（04-建筑体系）。
pub fn cost_factor(target: i64) -> f64 {
    match target {
        2 => 1.0,
        3 => 1.5,
        4 => 2.25,
        5 => 3.6,
        6 => 5.76,
        7 => 9.22,
        8 => 18.43,
        9 => 40.55,
        10 => 101.38,
        _ => 1.0,
    }
}

/// 升级资源系数（1~3 维持；4~6 每级 ×1.25；7~10 每级 ×2）。
pub fn build_cost_factor(target: i64) -> f64 {
    match target {
        2 => 1.0,
        3 => 1.5,
        4 => 1.5 * 1.25,
        5 => 1.5 * 1.25 * 1.25,
        6 => 1.5 * 1.25 * 1.25 * 1.25,
        7 => 1.5 * 1.25 * 1.25 * 1.25 * 2.0,
        8 => 1.5 * 1.25 * 1.25 * 1.25 * 2.0 * 2.0,
        9 => 1.5 * 1.25 * 1.25 * 1.25 * 2.0 * 2.0 * 2.0,
        10 | 11 => 1.5 * 1.25 * 1.25 * 1.25 * 2.0 * 2.0 * 2.0 * 2.0,
        _ => 1.0,
    }
}

pub fn high_cost_extra(target: i64) -> f64 {
    match target {
        6 => 1.2,
        7 => 1.4,
        8 => 1.6,
        9 => 1.8,
        10 | 11 => 2.0,
        _ => 1.0,
    }
}

pub fn resource_rate_factor(level: i64) -> f64 {
    let lv = level.clamp(1, 10) as usize;
    RES_RATE_FACTOR[lv - 1]
}

/// 野地加成（01 §10.3/§10.4）：只看归属、逐块相加、按资源分别计算。
pub fn wildland_bonus(terrain: i64, level: i64) -> [f64; 4] {
    let lv = level.clamp(1, 10) as f64;
    let small = 0.05 * lv;
    let large = 0.30 + (lv - 1.0) * 0.15;
    match terrain {
        1 => [small, 0.0, 0.0, 0.0],
        2 => [0.0, large, 0.0, 0.0],
        3 => [small, small, small, small],
        4 => [large, 0.0, 0.0, 0.0],
        5 => [0.0, 0.0, 0.0, large],
        6 => [0.0, 0.0, large, 0.0],
        7 => [0.0, large, 0.0, large],
        8 => [0.0, 0.0, large, large],
        _ => [0.0, 0.0, 0.0, 0.0],
    }
}

pub const TERRAIN_NAMES: [&str; 9] = ["未知地形", "平原", "山脉", "海洋", "草原", "森林", "沼泽", "海底森林", "海底油田"];

/// 建筑定义访问（config/buildings.json 的 Value 视图）。
pub struct Config {
    pub troops: Vec<Value>,
    pub buildings: Vec<Value>,
    pub techs: Vec<Value>,
    pub formations: Vec<Value>,
    pub races: Vec<Value>,
    pub items: Vec<Value>,
    pub defenses: Vec<Value>,
    pub jewels: Vec<Value>,
    pub race_unlock_townhall: i64,
    pub race_change_item_id: i64,
}

impl Config {
    pub fn load(dir: &PathBuf) -> anyhow::Result<Self> {
        let read = |name: &str| -> anyhow::Result<Vec<Value>> {
            let text = std::fs::read_to_string(dir.join(name))?;
            Ok(serde_json::from_str(&text)?)
        };
        let races_raw: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("races.json"))?)?;
        Ok(Config {
            troops: read("troops.json")?,
            buildings: read("buildings.json")?,
            techs: read("techs.json")?,
            formations: read("formations.json")?,
            races: races_raw["races"].as_array().cloned().unwrap_or_default(),
            items: read("items.json")?,
            defenses: read("defenses.json")?,
            jewels: read("jewels.json").unwrap_or_default(),
            race_unlock_townhall: races_raw["unlockTownhallLevel"].as_i64().unwrap_or(3),
            race_change_item_id: races_raw["changeItemId"].as_i64().unwrap_or(0),
        })
    }

    pub fn troop(&self, id: i64) -> &Value {
        self.troops.iter().find(|t| t["id"].as_i64() == Some(id)).expect("未知兵种")
    }

    pub fn building(&self, id: i64) -> &Value {
        self.buildings.iter().find(|b| b["id"].as_i64() == Some(id)).expect("未知建筑")
    }

    pub fn tech(&self, id: i64) -> &Value {
        self.techs.iter().find(|t| t["id"].as_i64() == Some(id)).expect("未知科技")
    }

    pub fn race(&self, id: i64) -> Option<&Value> {
        self.races.iter().find(|r| r["id"].as_i64() == Some(id))
    }
}

pub fn troop_name(cfg: &Config, id: i64) -> String {
    cfg.troop(id)["name"].as_str().unwrap_or("未知兵种").to_string()
}

pub fn troop_food_per_unit(cfg: &Config, id: i64) -> i64 {
    cfg.troop(id)["foodPerUnit"].as_i64().unwrap_or(0)
}
