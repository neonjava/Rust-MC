//! When phantoms come: at night, to players who have not slept for three days.
//!
//! Why: beds are more than a way through the night if the nights without them have a
//! price.
//! Done: the pauses, the hour, the open sky, and how likely and how many they are by
//! difficulty and by the time without sleep.
//!
//! Sources: half a million ticks of nights on each difficulty and at several hours on
//! the official Java 26.3 server (docs/provenance/phantoms.md); minecraft.wiki
//! `Phantom` for the sea level.

use super::MonsterKind;
use super::afflict::danger;
use crate::server::game::Game;
use crate::server::game::game_rules::GameRule;
use crate::server::join::GameMode;
use crate::vanilla::random::RandomSource;

/// Ticks between two visits, and how much longer the pause may be, in seconds.
const TICKS_PER_SECOND: u32 = 20;
const PAUSE: u32 = 60;
const PAUSE_MORE: u32 = 60;
/// They come when the sky is no lighter than this.
const DARK: u8 = 10;
/// Ticks without sleep after which they may come: three days.
const SLEEPLESS: u32 = 72_000;
/// The danger of a place at which they come for sure.
const SURE: f64 = 3.0;
/// How high above a player they appear, and how much higher.
const ABOVE: i32 = 20;
const ABOVE_MORE: u32 = 15;
/// How far to the sides.
const SIDEWAYS: i32 = 10;

/// Whether they come this time to a player `sleepless` for so many ticks, in a place
/// of so much `danger`. The longer without sleep, the likelier.
fn are_due(danger: f64, sleepless: u32, random: &mut RandomSource) -> bool {
    danger > random.next_double() * SURE && random.next_int_bounded(sleepless.max(1)) >= SLEEPLESS
}

impl Game {
    /// Sends phantoms to those who do not sleep, once in a while.
    pub(super) fn spawn_phantoms(&mut self) {
        if !self.game_rules.is_on(GameRule::SpawnMobs)
            || !self.game_rules.is_on(GameRule::SpawnMonsters)
            || !self.game_rules.is_on(GameRule::SpawnPhantoms)
        {
            return;
        }
        self.phantoms_in = self.phantoms_in.saturating_sub(1);
        if self.phantoms_in > 0 {
            return;
        }
        let pause = PAUSE + self.random.next_int_bounded(PAUSE_MORE);
        self.phantoms_in = pause * TICKS_PER_SECOND;
        if self.sky_light() > DARK {
            return;
        }
        let danger = danger(self.difficulty, self.day_time);
        let players: Vec<([i32; 3], u32)> = self
            .players
            .values()
            .filter(|player| player.game_mode != GameMode::Spectator)
            .map(|player| {
                let feet = player.position.map(|part| part.floor() as i32);
                (feet, player.statistics.time_since_rest)
            })
            .collect();
        for ([x, y, z], sleepless) in players {
            if y < self.store.sea_level()
                || !self.is_under_sky((x, y, z))
                || !are_due(danger, sleepless, &mut self.random)
            {
                continue;
            }
            let mut aside =
                || self.random.next_int_bounded(2 * SIDEWAYS as u32 + 1) as i32 - SIDEWAYS;
            let (x, z) = (x + aside(), z + aside());
            let y = y + ABOVE + self.random.next_int_bounded(ABOVE_MORE) as i32;
            if !self.has_room(MonsterKind::Phantom, (x, y, z)) {
                continue;
            }
            let most = u32::from(self.difficulty.id()) + 1;
            let place = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
            for _ in 0..=self.random.next_int_bounded(most) {
                self.spawn_monster(MonsterKind::Phantom, place);
            }
        }
    }
}

#[cfg(test)]
mod tests;
