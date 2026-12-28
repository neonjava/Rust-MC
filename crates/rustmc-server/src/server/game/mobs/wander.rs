//! Where idle and frightened mobs go.
//!
//! Why: mobs that all set off after the same time look like clockwork.
//! Done: when an idle mob sets off and how far, in the rhythm of its kind; where one
//! that flees runs; mobs far from every player stay where they are.
//! TODO: monsters in bright light are left alone sooner on the official server.
//!
//! Sources: the pauses and walks of 80 mobs, and 24 animals that were hit, on
//! the official 26.3 server (docs/provenance/mob-behaviour.md).

use super::look::between;
use crate::server::game::Game;
use crate::server::join::GameMode;
use crate::vanilla::random::RandomSource;

/// Within this of a player, a mob is not alone.
const COMPANY: f64 = 32.0;
/// A mob that was alone for so many ticks does not set off any more.
const LEFT_BEHIND: u32 = 100;

/// When an idle mob sets off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::server::game) enum Rhythm {
    /// In one of so many ticks.
    Seldom(u32),
    /// It makes up its mind when it stops and after each rest.
    Restless {
        /// Of a hundred times, how often it sets off the first time it makes up its mind.
        first: u32,
        /// The same when it stops, and after a rest.
        again: [u32; 2],
        /// How long a rest is at least and at most, in ticks.
        rest: [u32; 2],
    },
    /// It makes up its mind once in a while, whether it stands or walks, and sets off if
    /// it stands then.
    Steady {
        /// Of a hundred times, how often it sets off the first time.
        first: u32,
        /// The same later on.
        again: u32,
        /// How long it takes from one time to the next, in ticks.
        rest: [u32; 2],
    },
}

impl Rhythm {
    /// That of most kinds.
    pub const USUAL: Self = Self::Seldom(120);
}

/// What an idle mob knows of its last walk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::server::game) struct Idle {
    /// Whether it ever made up its mind.
    has_begun: bool,
    /// Ticks until it makes up its mind again, unless it just stopped.
    rests: Option<u32>,
    /// For how many ticks no player was near.
    alone: u32,
}

impl Idle {
    /// One tick, with those `players` who are in the world. Returns for how long the mob is
    /// alone.
    pub fn waits(&mut self, at: [f64; 3], players: &[[f64; 3]]) -> u32 {
        let is_near = |player: &[f64; 3]| {
            let away: [f64; 3] = std::array::from_fn(|axis| player[axis] - at[axis]);
            away.iter().map(|part| part * part).sum::<f64>() < COMPANY * COMPANY
        };
        let is_alone = !players.iter().any(is_near);
        self.alone = if is_alone {
            self.alone.saturating_add(1)
        } else {
            0
        };
        self.alone
    }

    /// Somebody hurt it.
    pub fn is_disturbed(&mut self) {
        self.alone = 0;
    }

    /// Whether it sets off in this tick.
    fn sets_off(&mut self, rhythm: Rhythm, random: &mut RandomSource) -> bool {
        let chance = |first, later| if self.has_begun { later } else { first };
        let (chance, rest) = match rhythm {
            Rhythm::Seldom(ticks) => return random.next_int_bounded(ticks) == 0,
            Rhythm::Steady { first, again, rest } => {
                let chance = chance(first, again);
                let is_time = self.is_time(rest, random);
                return is_time && random.next_int_bounded(100) < chance;
            }
            Rhythm::Restless { first, again, rest } => {
                let later = again[usize::from(self.rests.is_some())];
                (chance(first, later), rest)
            }
        };
        if let Some(left) = self.rests.filter(|left| *left > 0) {
            self.rests = Some(left - 1);
            return false;
        }
        self.has_begun = true;
        if random.next_int_bounded(100) < chance {
            self.rests = None;
            return true;
        }
        self.rests = Some(between(rest, random));
        false
    }

    /// One tick; whether it is time to make up its mind.
    fn is_time(&mut self, rest: [u32; 2], random: &mut RandomSource) -> bool {
        self.has_begun = true;
        let left = self.rests.unwrap_or(0);
        self.rests = Some(match left {
            0 => between(rest, random),
            _ => left - 1,
        });
        left == 0
    }

    /// One tick on its way.
    pub fn walks(&mut self, rhythm: Rhythm, random: &mut RandomSource) {
        if let Rhythm::Steady { rest, .. } = rhythm {
            self.is_time(rest, random);
        }
    }

    /// Where a mob that stands at `position` goes, if it sets off now. Goats and armadillos,
    /// which have a rhythm of their own, go on when nobody is near.
    pub fn wander_off(
        &mut self,
        position: [f64; 3],
        rhythm: Rhythm,
        random: &mut RandomSource,
    ) -> Option<[f64; 2]> {
        if matches!(rhythm, Rhythm::Seldom(_)) && self.alone >= LEFT_BEHIND {
            return None;
        }
        self.sets_off(rhythm, random)
            .then(|| around(position, FAR, random))
    }
}

impl Game {
    /// Where the players are who keep mobs company: all but spectators.
    pub(in crate::server::game) fn company(&self) -> Vec<[f64; 3]> {
        let players = self.players.values();
        players
            .filter(|player| player.game_mode != GameMode::Spectator)
            .map(|player| player.position)
            .collect()
    }
}

/// How many blocks from its own the place is at most, along each axis.
const FAR: u32 = 10;
/// The same for one that flees and changes its direction often.
const FLIGHT: u32 = 5;

/// The middle of a block no farther than `far` along each axis.
pub(super) fn around([x, _, z]: [f64; 3], far: u32, random: &mut RandomSource) -> [f64; 2] {
    let mut near = |at: f64| {
        let by = f64::from(random.next_int_bounded(2 * far + 1)) - f64::from(far);
        at.floor() + by + 0.5
    };
    [near(x), near(z)]
}

/// Where a frightened mob at `position` runs next.
pub(in crate::server::game) fn flight_from(
    position: [f64; 3],
    random: &mut RandomSource,
) -> [f64; 2] {
    around(position, FLIGHT, random)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_alone_stays_after_five_seconds() {
        let mut random = RandomSource::from_world_seed(3);
        let mut set_off = |ticks: u32, players: &[[f64; 3]], rhythm| {
            let mut idle = Idle::default();
            for _ in 0..ticks {
                idle.waits([0.0; 3], players);
            }
            (0..2_000)
                .filter(|_| idle.wander_off([0.0; 3], rhythm, &mut random).is_some())
                .count()
        };
        let usual = Rhythm::USUAL;
        assert!(set_off(99, &[], usual) > 0);
        assert_eq!(set_off(100, &[], usual), 0);
        assert_eq!(set_off(100, &[[32.0, 0.0, 0.0]], usual), 0);
        assert!(set_off(100, &[[90.0, 0.0, 0.0], [31.9, 0.0, 0.0]], usual) > 0);
        let steady = Rhythm::Steady {
            first: 100,
            again: 100,
            rest: [3, 5],
        };
        assert!(set_off(100, &[], steady) > 0, "goats go on");
    }

    #[test]
    fn pauses_and_walks_are_as_uneven_as_measured() {
        let mut random = RandomSource::from_world_seed(7);
        let mut idle = Idle::default();
        let (mut pauses, mut ways) = (Vec::new(), Vec::new());
        let mut pause = 0;
        while ways.len() < 2_000 {
            match idle.wander_off([3.0, 0.0, -4.0], Rhythm::USUAL, &mut random) {
                Some([x, z]) => {
                    ways.push((x - 3.0).hypot(z + 4.0));
                    pauses.push(std::mem::take(&mut pause));
                }
                None => pause += 1,
            }
        }
        pauses.sort_unstable();
        ways.sort_unstable_by(f64::total_cmp);
        assert!((75..=92).contains(&pauses[1_000]), "{}", pauses[1_000]);
        assert!((250..=305).contains(&pauses[1_800]), "{}", pauses[1_800]);
        assert!((7.6..8.6).contains(&ways[1_000]), "{}", ways[1_000]);
        let [x, z] = flight_from([0.0; 3], &mut random);
        let far = f64::from(FLIGHT) + 0.5;
        assert!(x.abs() <= far && z.abs() <= far);
    }

    #[test]
    fn the_time_of_a_steady_mob_runs_on_while_it_is_busy() {
        let mut random = RandomSource::from_world_seed(9);
        let rhythm = Rhythm::Steady {
            first: 100,
            again: 100,
            rest: [30, 60],
        };
        let mut waits: Vec<u32> = (0..1_000)
            .map(|_| {
                let mut idle = Idle::default();
                for _ in 0..200 {
                    idle.walks(rhythm, &mut random);
                }
                let mut ticks = 0;
                while !idle.sets_off(rhythm, &mut random) {
                    ticks += 1;
                }
                ticks
            })
            .collect();
        waits.sort_unstable();
        // It stops in the middle of a pause, at any point of it.
        assert!(waits[50] < 5 && waits[999] <= 60, "{}", waits[50]);
        assert!((18..28).contains(&waits[500]), "{}", waits[500]);
    }

    #[test]
    fn a_restless_mob_often_walks_on_at_once() {
        let mut random = RandomSource::from_world_seed(9);
        let rhythm = Rhythm::Restless {
            first: 0,
            again: [50, 60],
            rest: [30, 60],
        };
        let mut idle = Idle::default();
        let pauses: Vec<u32> = (0..2_000)
            .map(|_| {
                let mut ticks = 0;
                while !idle.sets_off(rhythm, &mut random) {
                    ticks += 1;
                }
                ticks
            })
            .collect();
        assert!(pauses[0] > 30, "never the first time");
        let at_once = pauses.iter().filter(|ticks| **ticks == 0).count();
        assert!((900..1_100).contains(&at_once), "{at_once}");
        assert!(pauses.iter().all(|ticks| *ticks == 0 || *ticks > 30));
    }
}
