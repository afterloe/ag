//! Port of `com.ag.domain.battle.PhantomBattleEngine`.
//!
//! Phantom mode is the normal battle loop plus a defending "域外幻影" that can
//! re-roll the defender officer's skill each round, revive wiped-out defender
//! limbs after a delay, and reflect a share of wall damage back at the
//! attacker.

use std::collections::HashMap;

use crate::engine::{BattleEngine, PhantomOptions};
use crate::model::{BattleReport, BattleSnapshot, Command, RoundLog};

pub struct PhantomBattleEngine {
    options: PhantomOptions,
    engine: BattleEngine,
}

impl Default for PhantomBattleEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl PhantomBattleEngine {
    pub fn new() -> Self {
        Self {
            options: PhantomOptions::default(),
            engine: BattleEngine::new(),
        }
    }

    /// `configureSkills`: replace allowed skill ids and/or T-level pool.
    pub fn configure_skills(&mut self, ids: Option<Vec<i32>>, levels: Option<Vec<i32>>) {
        if let Some(ids) = ids {
            self.options.allowed_skill_ids = ids;
        }
        if let Some(levels) = levels {
            if !levels.is_empty() {
                self.options.skill_levels = levels;
            }
        }
    }

    /// `configureRevive(afterRounds, baseChance, chanceStep)` with Java clamps.
    pub fn configure_revive(&mut self, after_rounds: i32, base_chance: i32, chance_step: i32) {
        self.options.revive_after_rounds = after_rounds.max(1);
        self.options.revive_base_chance = base_chance.clamp(1, 100);
        self.options.revive_chance_step = chance_step.max(1);
    }

    /// `configureReflect(startRound, chance%, ratio%)` with Java clamps.
    pub fn configure_reflect(&mut self, start_round: i32, chance_percent: i32, ratio_percent: i32) {
        self.options.reflect_start_round = start_round.max(1);
        self.options.reflect_chance_percent = chance_percent.clamp(1, 100);
        self.options.reflect_ratio_percent = ratio_percent.clamp(1, 100);
    }

    /// `PhantomBattleEngine.init`: arm the phantom hooks, then run the normal
    /// battle init and roll the first skill.
    pub fn init(&mut self, snapshot: &BattleSnapshot, seed: i64) {
        self.engine.enable_phantom(&self.options, seed);
        self.engine.init(snapshot, seed);
        self.engine.roll_skill();
    }

    pub fn step(&mut self, cmds: &HashMap<String, Command>) -> Option<RoundLog> {
        self.engine.phantom_step(cmds)
    }

    pub fn fight(&mut self, snapshot: &BattleSnapshot, seed: i64) -> BattleReport {
        self.init(snapshot, seed);
        let empty: HashMap<String, Command> = HashMap::new();
        while !self.engine.is_finished()
            && self.engine.current_round_no() < self.engine.max_rounds()
        {
            self.engine.phantom_step(&empty);
        }
        self.engine.finish_draw();
        self.engine.result()
    }

    pub fn is_finished(&self) -> bool {
        self.engine.is_finished()
    }

    /// Close an unfinished real-time fight as a draw (mirrors `fight()`'s tail).
    pub fn finish_draw(&mut self) {
        self.engine.finish_draw();
    }

    pub fn current_round_no(&self) -> i32 {
        self.engine.current_round_no()
    }

    pub fn result(&self) -> BattleReport {
        self.engine.result()
    }

    /// Live snapshot (`BattleEngine.state()`): battlefield, units, wall, rounds, panels, heat.
    pub fn state(&self) -> serde_json::Value {
        self.engine.state()
    }

    /// Raw winner so far (`ATTACKER` / `DEFENDER` / `DRAW`).
    pub fn winner(&self) -> Option<&str> {
        self.engine.winner()
    }

    pub fn max_rounds(&self) -> i32 {
        self.engine.max_rounds()
    }
}

/// `simulatePhantom(snapshot, seed, options)`: convenience one-shot phantom fight.
pub fn simulate_phantom(
    snapshot: &BattleSnapshot,
    seed: i64,
    options: &PhantomOptions,
) -> BattleReport {
    let mut engine = PhantomBattleEngine::new();
    engine.options = options.clone();
    engine.fight(snapshot, seed)
}
