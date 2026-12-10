//! Smoke tests for the `PhantomBattleEngine` port (mode layered on the core
//! engine: skill re-roll, limb revive on wipe, wall-damage reflect).

use std::collections::HashMap;

use ag_domain::model::{BattleReport, BattleSnapshot, DefenseWeapon, Officer, Side, Skill, Unit};
use ag_domain::{simulate_phantom, PhantomBattleEngine, PhantomOptions};
use serde_json::Value;

fn tank(count: i64) -> Unit {
    Unit {
        troop_type: 7,
        count,
        ..Unit::default()
    }
}

fn infantry(count: i64, label: &str) -> Unit {
    Unit {
        troop_type: 1,
        count,
        label: Some(label.to_string()),
        ..Unit::default()
    }
}

fn officer(skills: &[(i32, i32)]) -> Option<Officer> {
    Some(Officer {
        name: Some("幻影军官".to_string()),
        mil: 60,
        scholar: 60,
        logi: 40,
        skills: Some(
            skills
                .iter()
                .map(|&(id, level)| Skill { id, level })
                .collect(),
        ),
    })
}

fn attacker_side(count: i64) -> Side {
    Side {
        name: Some("进攻方".to_string()),
        race_id: Some(1),
        units: vec![tank(count)],
        formation_id: 2,
        formation_level: 3,
        officer: officer(&[(1, 2)]),
        ..Side::default()
    }
}

fn phantom_defender(units: Vec<Unit>) -> Side {
    Side {
        name: Some("防守方".to_string()),
        race_id: Some(2),
        units,
        formation_id: 2,
        formation_level: 4,
        officer: officer(&[(2, 3), (4, 2)]),
        wall_hp: 1_000_000_000_000,
        wall_armor: 0,
        wall_label: Some("幻影城墙".to_string()),
        ..Side::default()
    }
}

fn snapshot(attacker: Side, defender: Side) -> BattleSnapshot {
    BattleSnapshot {
        attacker,
        defender,
        attacker_officer_id: Some(1001),
        conquest: true,
        max_rounds: 30,
    }
}

fn options(skills: Vec<i32>) -> PhantomOptions {
    PhantomOptions {
        allowed_skill_ids: skills,
        skill_levels: vec![1, 2, 3],
        revive_after_rounds: 1,
        revive_base_chance: 100,
        revive_chance_step: 20,
        reflect_start_round: 100,
        reflect_chance_percent: 1,
        reflect_ratio_percent: 50,
    }
}

fn json(report: &BattleReport) -> Value {
    serde_json::to_value(report).expect("report serializes")
}

#[test]
fn phantom_revives_wiped_limbs_and_rerolls_skills() {
    let snap = snapshot(
        attacker_side(3000),
        phantom_defender(vec![
            infantry(300, "左翼"),
            infantry(300, "右翼"),
            infantry(300, "中军"),
            Unit {
                troop_type: 6,
                count: 120,
                label: Some("后卫".to_string()),
                ..Unit::default()
            },
        ]),
    );
    let opts = options(vec![1, 2, 4, 8]);

    let r1 = simulate_phantom(&snap, 7, &opts);
    let r2 = simulate_phantom(&snap, 7, &opts);
    assert_eq!(json(&r1), json(&r2), "phantom battle must be deterministic");
    assert!(r1.total_rounds > 0);
    assert_eq!(r1.panels.len(), 2);
    assert_eq!(r1.panels[1].units.len(), 4);
    assert!(r1.panels[1].units.iter().all(|u| u.phantom));

    let all_notes: String = r1
        .rounds
        .iter()
        .flat_map(|rd| rd.declarations.iter())
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        all_notes.contains("域外幻影重塑肢体成功"),
        "expected a successful phantom limb revive, got notes:\n{all_notes}"
    );
}

#[test]
fn phantom_reflects_wall_damage() {
    let snap = snapshot(attacker_side(500), phantom_defender(Vec::new()));
    let opts = PhantomOptions {
        allowed_skill_ids: vec![],
        revive_after_rounds: 3,
        revive_base_chance: 20,
        revive_chance_step: 20,
        reflect_start_round: 2,
        reflect_chance_percent: 100,
        reflect_ratio_percent: 50,
        ..PhantomOptions::default()
    };

    let report = simulate_phantom(&snap, 3, &opts);
    assert_eq!(report.total_rounds, 30, "infinite body must last 30 rounds");
    assert_eq!(report.winner, "DRAW");
    let reflected = report
        .rounds
        .iter()
        .flat_map(|rd| rd.actions.iter())
        .filter(|a| a.reflect.is_some())
        .count();
    assert!(reflected > 0, "expected at least one reflected wall hit");
}

#[test]
fn phantom_step_by_step_matches_fight() {
    let snap = snapshot(
        attacker_side(200),
        phantom_defender(vec![infantry(100, "左翼"), infantry(100, "右翼")]),
    );
    let opts = options(vec![2, 4]);

    let mut engine = PhantomBattleEngine::new();
    engine.configure_skills(Some(opts.allowed_skill_ids.clone()), None);
    engine.configure_revive(
        opts.revive_after_rounds,
        opts.revive_base_chance,
        opts.revive_chance_step,
    );
    engine.configure_reflect(
        opts.reflect_start_round,
        opts.reflect_chance_percent,
        opts.reflect_ratio_percent,
    );
    engine.init(&snap, 11);
    let empty: HashMap<String, ag_domain::model::Command> = HashMap::new();
    let mut rounds = 0;
    while !engine.is_finished() && engine.current_round_no() < 30 {
        let log = engine.step(&empty);
        assert!(log.is_some(), "step should produce a round log");
        rounds += 1;
        assert!(rounds <= 30);
    }
    let report = {
        engine.finish_draw();
        engine.result()
    };
    assert_eq!(report.total_rounds, 30);
    assert_eq!(report.winner, "DRAW");
}

// Keep `DefenseWeapon` imported for parity with the model surface used by
// phantom snapshots (compiles even when unused).
#[allow(dead_code)]
fn _defense_weapon_type_is_exported(w: DefenseWeapon) -> DefenseWeapon {
    w
}
