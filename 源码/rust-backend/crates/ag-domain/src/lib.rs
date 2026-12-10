//! `ag-domain` — deterministic Rust port of the Java battle engine
//! (`com.ag.domain.battle.BattleEngine` / `PhantomBattleEngine`).
//!
//! The public entry points are [`simulate`] (seed 1, matching the golden
//! fixtures) and [`simulate_with_seed`]; [`PhantomBattleEngine`] and
//! [`simulate_phantom`] cover the phantom mode.

pub mod config;
pub mod engine;
pub mod model;
pub mod phantom;
pub mod rng;
pub mod util;

pub use engine::{simulate, simulate_with_seed, BattleEngine, PhantomOptions};
pub use model::*;
pub use phantom::{simulate_phantom, PhantomBattleEngine};
