//! How often phantoms come.
//!
//! Sources: docs/provenance/phantoms.md.

use super::*;
use crate::server::game::combat::Difficulty;

/// In how many of a thousand cases they come in the first night of a world.
fn share(difficulty: Difficulty, sleepless: u32) -> u32 {
    let mut random = RandomSource::from_world_seed(3);
    let danger = danger(difficulty, 0);
    let tries = 0..20_000;
    let come = tries.filter(|_| are_due(danger, sleepless, &mut random));
    come.count() as u32 / 20
}

#[test]
fn they_come_by_difficulty_and_by_the_time_without_sleep() {
    let always = i32::MAX as u32;
    assert!((235..=265).contains(&share(Difficulty::Easy, always)));
    assert!((485..=515).contains(&share(Difficulty::Normal, always)));
    assert!((735..=765).contains(&share(Difficulty::Hard, always)));
    // After six days half as often.
    assert!((360..=390).contains(&share(Difficulty::Hard, 2 * SLEEPLESS)));
    assert_eq!(share(Difficulty::Hard, SLEEPLESS), 0);
    assert_eq!(share(Difficulty::Hard, 0), 0);
    assert_eq!(share(Difficulty::Peaceful, always), 0);
}
