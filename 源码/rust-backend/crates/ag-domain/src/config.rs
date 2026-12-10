//! Static game config needed by the battle engine, transcribed from the Java
//! bundle: `config/troops.json`, `config/formations.json`, `config/races.json`
//! (GameConfigHolder). Values are data, not logic, so they are embedded here to
//! keep the crate self-contained and deterministic.

#[derive(Debug, Clone, Copy)]
pub struct TroopDef {
    pub id: i32,
    pub name: &'static str,
    pub category: &'static str, // land/air/sea
    pub hp: i32,
    pub armor: i32,
    pub speed: i32,
    pub range: i32,
    pub atk: i32,
    pub vs_air: f64,
    pub vs_ground: f64,
    pub vs_sea: f64,
    pub vs_fort: f64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FormationLevel {
    pub atk: Option<f64>,
    pub def: Option<f64>,
    pub speed: Option<f64>,
    pub hp: Option<f64>,
    pub range: Option<f64>,
    pub initiative: Option<f64>,
    pub dodge: Option<f64>,
    pub crit: Option<f64>,
}

#[derive(Debug, Clone, Copy)]
pub struct FormationDef {
    pub id: i32,
    pub name: &'static str,
    pub big_counter: &'static [i32],
    pub small_counter: &'static [i32],
    pub levels: &'static [FormationLevel],
    pub speed_mod: Option<f64>,
}

#[derive(Debug, Clone, Copy)]
pub struct RaceDef {
    pub id: i32,
    pub name: &'static str,
    pub counters: i32,
    pub counter_name: &'static str,
    pub branch: &'static str,
    pub branch_name: &'static str,
    pub final_damage_bonus: f64,
    pub branch_attr_mult: f64,
    pub crit_rate_add: f64,
    pub dodge_rate_add: f64,
    pub range_mult: f64,
}

pub static TROOPS: &[TroopDef] = &[
    TroopDef {
        id: 1,
        name: "步兵",
        category: "land",
        hp: 100,
        armor: 5,
        speed: 3,
        range: 1,
        atk: 10,
        vs_air: 0.3,
        vs_ground: 1.0,
        vs_sea: 0.5,
        vs_fort: 0.2,
    },
    TroopDef {
        id: 3,
        name: "卡车",
        category: "land",
        hp: 240,
        armor: 12,
        speed: 8,
        range: 2,
        atk: 18,
        vs_air: 0.1,
        vs_ground: 0.8,
        vs_sea: 0.3,
        vs_fort: 0.1,
    },
    TroopDef {
        id: 4,
        name: "装甲车",
        category: "land",
        hp: 280,
        armor: 40,
        speed: 10,
        range: 5,
        atk: 30,
        vs_air: 7.0,
        vs_ground: 1.1,
        vs_sea: 0.8,
        vs_fort: 0.4,
    },
    TroopDef {
        id: 5,
        name: "轻型坦克",
        category: "land",
        hp: 450,
        armor: 38,
        speed: 7,
        range: 2,
        atk: 55,
        vs_air: 0.2,
        vs_ground: 1.3,
        vs_sea: 0.5,
        vs_fort: 0.6,
    },
    TroopDef {
        id: 6,
        name: "突击炮",
        category: "land",
        hp: 160,
        armor: 8,
        speed: 6,
        range: 10,
        atk: 60,
        vs_air: 0.5,
        vs_ground: 1.4,
        vs_sea: 0.75,
        vs_fort: 1.5,
    },
    TroopDef {
        id: 7,
        name: "主战坦克",
        category: "land",
        hp: 1100,
        armor: 80,
        speed: 5,
        range: 4,
        atk: 110,
        vs_air: 2.0,
        vs_ground: 1.55,
        vs_sea: 0.85,
        vs_fort: 1.15,
    },
    TroopDef {
        id: 8,
        name: "重型陆基导弹",
        category: "land",
        hp: 100,
        armor: 8,
        speed: 2,
        range: 17,
        atk: 255,
        vs_air: 0.1,
        vs_ground: 1.65,
        vs_sea: 1.31,
        vs_fort: 2.34,
    },
    TroopDef {
        id: 9,
        name: "侦察机",
        category: "air",
        hp: 70,
        armor: 3,
        speed: 20,
        range: 5,
        atk: 10,
        vs_air: 0.5,
        vs_ground: 0.4,
        vs_sea: 0.2,
        vs_fort: 0.1,
    },
    TroopDef {
        id: 10,
        name: "歼击机",
        category: "air",
        hp: 400,
        armor: 32,
        speed: 14,
        range: 9,
        atk: 55,
        vs_air: 2.7,
        vs_ground: 0.78,
        vs_sea: 0.85,
        vs_fort: 0.3,
    },
    TroopDef {
        id: 11,
        name: "轰炸机",
        category: "air",
        hp: 920,
        armor: 60,
        speed: 8,
        range: 5,
        atk: 122,
        vs_air: 0.2,
        vs_ground: 1.44,
        vs_sea: 1.22,
        vs_fort: 1.76,
    },
    TroopDef {
        id: 13,
        name: "驱逐舰",
        category: "sea",
        hp: 1620,
        armor: 92,
        speed: 6,
        range: 8,
        atk: 130,
        vs_air: 1.65,
        vs_ground: 1.35,
        vs_sea: 0.86,
        vs_fort: 1.11,
    },
    TroopDef {
        id: 14,
        name: "护卫舰",
        category: "sea",
        hp: 3800,
        armor: 190,
        speed: 8,
        range: 7,
        atk: 55,
        vs_air: 3.92,
        vs_ground: 0.21,
        vs_sea: 1.0,
        vs_fort: 1.22,
    },
    TroopDef {
        id: 15,
        name: "潜艇",
        category: "sea",
        hp: 830,
        armor: 50,
        speed: 12,
        range: 7,
        atk: 165,
        vs_air: 0.11,
        vs_ground: 1.33,
        vs_sea: 3.94,
        vs_fort: 1.97,
    },
    TroopDef {
        id: 16,
        name: "战列舰",
        category: "sea",
        hp: 2760,
        armor: 150,
        speed: 6,
        range: 9,
        atk: 240,
        vs_air: 0.43,
        vs_ground: 1.71,
        vs_sea: 1.65,
        vs_fort: 2.11,
    },
    TroopDef {
        id: 17,
        name: "航空母舰",
        category: "sea",
        hp: 2210,
        armor: 74,
        speed: 5,
        range: 16,
        atk: 266,
        vs_air: 1.75,
        vs_ground: 1.53,
        vs_sea: 0.85,
        vs_fort: 1.45,
    },
    TroopDef {
        id: 18,
        name: "无人机",
        category: "air",
        hp: 150,
        armor: 5,
        speed: 11,
        range: 4,
        atk: 50,
        vs_air: 1.2,
        vs_ground: 1.3,
        vs_sea: 0.3,
        vs_fort: 1.02,
    },
    TroopDef {
        id: 19,
        name: "机器狗",
        category: "land",
        hp: 90,
        armor: 3,
        speed: 4,
        range: 4,
        atk: 34,
        vs_air: 1.5,
        vs_ground: 1.1,
        vs_sea: 0.1,
        vs_fort: 1.1,
    },
    TroopDef {
        id: 20,
        name: "空天机甲",
        category: "air",
        hp: 3290,
        armor: 40,
        speed: 5,
        range: 9,
        atk: 237,
        vs_air: 0.63,
        vs_ground: 1.8,
        vs_sea: 1.8,
        vs_fort: 1.63,
    },
];

pub static FORMATIONS: &[FormationDef] = &[
    FormationDef {
        id: 0,
        name: "普通",
        big_counter: &[],
        small_counter: &[2, 4, 6, 8],
        levels: &[],
        speed_mod: None,
    },
    FormationDef {
        id: 1,
        name: "天覆阵",
        big_counter: &[2, 5],
        small_counter: &[0, 7],
        levels: &[
            FormationLevel {
                atk: Some(0.20),
                ..FormationLevel::NONE
            },
            FormationLevel {
                atk: Some(0.24),
                ..FormationLevel::NONE
            },
            FormationLevel {
                atk: Some(0.28),
                ..FormationLevel::NONE
            },
            FormationLevel {
                atk: Some(0.32),
                ..FormationLevel::NONE
            },
            FormationLevel {
                atk: Some(0.36),
                ..FormationLevel::NONE
            },
        ],
        speed_mod: Some(-0.15),
    },
    FormationDef {
        id: 2,
        name: "地载阵",
        big_counter: &[3, 6],
        small_counter: &[4, 8],
        levels: &[
            FormationLevel {
                def: Some(0.20),
                ..FormationLevel::NONE
            },
            FormationLevel {
                def: Some(0.24),
                ..FormationLevel::NONE
            },
            FormationLevel {
                def: Some(0.28),
                ..FormationLevel::NONE
            },
            FormationLevel {
                def: Some(0.32),
                ..FormationLevel::NONE
            },
            FormationLevel {
                def: Some(0.36),
                ..FormationLevel::NONE
            },
        ],
        speed_mod: None,
    },
    FormationDef {
        id: 3,
        name: "风扬阵",
        big_counter: &[1, 7],
        small_counter: &[0, 8],
        levels: &[
            FormationLevel {
                atk: Some(0.10),
                speed: Some(0.10),
                ..FormationLevel::NONE
            },
            FormationLevel {
                atk: Some(0.12),
                speed: Some(0.12),
                ..FormationLevel::NONE
            },
            FormationLevel {
                atk: Some(0.14),
                speed: Some(0.14),
                ..FormationLevel::NONE
            },
            FormationLevel {
                atk: Some(0.16),
                speed: Some(0.16),
                ..FormationLevel::NONE
            },
            FormationLevel {
                atk: Some(0.18),
                speed: Some(0.18),
                ..FormationLevel::NONE
            },
        ],
        speed_mod: None,
    },
    FormationDef {
        id: 4,
        name: "云垂阵",
        big_counter: &[7, 8],
        small_counter: &[1, 3],
        levels: &[
            FormationLevel {
                def: Some(0.10),
                speed: Some(0.10),
                ..FormationLevel::NONE
            },
            FormationLevel {
                def: Some(0.12),
                speed: Some(0.12),
                ..FormationLevel::NONE
            },
            FormationLevel {
                def: Some(0.14),
                speed: Some(0.14),
                ..FormationLevel::NONE
            },
            FormationLevel {
                def: Some(0.16),
                speed: Some(0.16),
                ..FormationLevel::NONE
            },
            FormationLevel {
                def: Some(0.18),
                speed: Some(0.18),
                ..FormationLevel::NONE
            },
        ],
        speed_mod: None,
    },
    FormationDef {
        id: 5,
        name: "龙飞阵",
        big_counter: &[4],
        small_counter: &[0, 3, 2],
        levels: &[
            FormationLevel {
                hp: Some(0.10),
                range: Some(1.0),
                ..FormationLevel::NONE
            },
            FormationLevel {
                hp: Some(0.12),
                range: Some(1.0),
                ..FormationLevel::NONE
            },
            FormationLevel {
                hp: Some(0.14),
                range: Some(1.0),
                ..FormationLevel::NONE
            },
            FormationLevel {
                hp: Some(0.16),
                range: Some(1.0),
                ..FormationLevel::NONE
            },
            FormationLevel {
                hp: Some(0.18),
                range: Some(1.0),
                ..FormationLevel::NONE
            },
        ],
        speed_mod: None,
    },
    FormationDef {
        id: 6,
        name: "虎翼阵",
        big_counter: &[3, 4],
        small_counter: &[1, 5],
        levels: &[
            FormationLevel {
                atk: Some(0.10),
                initiative: Some(0.10),
                ..FormationLevel::NONE
            },
            FormationLevel {
                atk: Some(0.12),
                initiative: Some(0.12),
                ..FormationLevel::NONE
            },
            FormationLevel {
                atk: Some(0.14),
                initiative: Some(0.14),
                ..FormationLevel::NONE
            },
            FormationLevel {
                atk: Some(0.16),
                initiative: Some(0.16),
                ..FormationLevel::NONE
            },
            FormationLevel {
                atk: Some(0.18),
                initiative: Some(0.18),
                ..FormationLevel::NONE
            },
        ],
        speed_mod: None,
    },
    FormationDef {
        id: 7,
        name: "鸟翔阵",
        big_counter: &[2, 6],
        small_counter: &[0, 5],
        levels: &[
            FormationLevel {
                speed: Some(0.20),
                ..FormationLevel::NONE
            },
            FormationLevel {
                speed: Some(0.24),
                ..FormationLevel::NONE
            },
            FormationLevel {
                speed: Some(0.28),
                ..FormationLevel::NONE
            },
            FormationLevel {
                speed: Some(0.32),
                ..FormationLevel::NONE
            },
            FormationLevel {
                speed: Some(0.36),
                ..FormationLevel::NONE
            },
        ],
        speed_mod: None,
    },
    FormationDef {
        id: 8,
        name: "蛇蟠阵",
        big_counter: &[1],
        small_counter: &[5, 6, 7],
        levels: &[
            FormationLevel {
                dodge: Some(0.08),
                crit: Some(0.08),
                ..FormationLevel::NONE
            },
            FormationLevel {
                dodge: Some(0.10),
                crit: Some(0.10),
                ..FormationLevel::NONE
            },
            FormationLevel {
                dodge: Some(0.12),
                crit: Some(0.12),
                ..FormationLevel::NONE
            },
            FormationLevel {
                dodge: Some(0.14),
                crit: Some(0.14),
                ..FormationLevel::NONE
            },
            FormationLevel {
                dodge: Some(0.16),
                crit: Some(0.16),
                ..FormationLevel::NONE
            },
        ],
        speed_mod: None,
    },
];

impl FormationLevel {
    pub const NONE: FormationLevel = FormationLevel {
        atk: None,
        def: None,
        speed: None,
        hp: None,
        range: None,
        initiative: None,
        dodge: None,
        crit: None,
    };
}

pub static RACES: &[RaceDef] = &[
    RaceDef {
        id: 1,
        name: "朝蟒",
        counters: 3,
        counter_name: "夜兔",
        branch: "land",
        branch_name: "陆军",
        final_damage_bonus: 0.08,
        branch_attr_mult: 1.05,
        crit_rate_add: 0.05,
        dodge_rate_add: 0.0,
        range_mult: 1.0,
    },
    RaceDef {
        id: 2,
        name: "夕鸮",
        counters: 1,
        counter_name: "朝蟒",
        branch: "air",
        branch_name: "空军",
        final_damage_bonus: 0.08,
        branch_attr_mult: 1.05,
        crit_rate_add: 0.0,
        dodge_rate_add: 0.05,
        range_mult: 1.0,
    },
    RaceDef {
        id: 3,
        name: "夜兔",
        counters: 2,
        counter_name: "夕鸮",
        branch: "sea",
        branch_name: "海军",
        final_damage_bonus: 0.08,
        branch_attr_mult: 1.05,
        crit_rate_add: 0.0,
        dodge_rate_add: 0.0,
        range_mult: 1.05,
    },
];

pub fn troop(id: i32) -> Option<&'static TroopDef> {
    TROOPS.iter().find(|t| t.id == id)
}

pub fn formation(id: i32) -> Option<&'static FormationDef> {
    FORMATIONS.iter().find(|f| f.id == id)
}

pub fn race(id: i32) -> Option<&'static RaceDef> {
    RACES.iter().find(|r| r.id == id)
}
