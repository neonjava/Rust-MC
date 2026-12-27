//! What a mob does once it has come up to its prey.
//!
//! Why: one that pushes against its prey all the time slides along walls, never looks
//! away, and is behind a player who steps aside without any delay.
//! Done: the rounds in which zombies, endermen and vermin hunt, the pause of a wolf that
//! got where it wanted to, and the steps with which spiders come near again.
//! TODO: nothing known.
//!
//! Sources: hunts of 16 mobs of each kind, and players who stepped aside, on the official
//! 26.3 server (docs/provenance/mob-behaviour.md).

use super::look::between;
use crate::vanilla::random::RandomSource;

/// Ticks from the beginning of a round to that of the next one.
const ROUND: u32 = 20;
/// Ticks for which one that got there stays there, at least and at most, and in one of how
/// many of those after them it comes near again.
const STANDS: [u32; 2] = [19, 25];
const STIRS_SELDOM: u32 = 20;
/// In one of how many ticks after them one that stands at its prey looks for a better place,
/// and in one of how many cases it finds one.
const LOOKS_SELDOM: u32 = 75;
const FINDS_SELDOM: u32 = 3;
/// How far prey goes before somebody comes after it.
const STEPPED_ASIDE: f64 = 1.0;

/// How a kind of mob hunts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::server::game) enum Manner {
    /// In rounds. When its way ends before the next one, it is like a mob without prey.
    Rounds,
    /// It stands at its prey until that steps aside, and seldom comes near again.
    Stands,
    /// It comes near again now and then.
    Clings,
}

/// What it does in this tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::server::game) enum Turn {
    /// It looks for a new way, and may strike at once.
    SetsOff,
    /// It goes on.
    Goes,
    /// It stays where it is.
    Rests,
}

/// How far a mob is with its hunt.
#[derive(Debug, Clone, Default)]
pub(in crate::server::game) struct Pursuit {
    rests: bool,
    /// Ticks since this round began.
    since: u32,
    /// Ticks for which it stands for sure.
    stands: u32,
    /// Where its prey was when it got there.
    at: [f64; 3],
}

impl Pursuit {
    /// Its way to prey at `feet` is behind it.
    pub fn ends(&mut self, feet: [f64; 3], random: &mut RandomSource) {
        if !self.rests {
            (self.rests, self.at) = (true, feet);
            self.stands = between(STANDS, random);
        }
    }

    /// One tick of the hunt for prey at `feet`.
    pub fn turn(&mut self, how: Manner, feet: [f64; 3], random: &mut RandomSource) -> Turn {
        self.since = self.since.saturating_add(1);
        if !self.rests {
            return Turn::Goes;
        }
        self.stands = self.stands.saturating_sub(1);
        let far = (feet[0] - self.at[0]).hypot(feet[2] - self.at[2]);
        let stepped_aside = far > STEPPED_ASIDE;
        let sets_off = match how {
            Manner::Rounds => self.since >= ROUND,
            Manner::Stands => {
                let looks = self.stands == 0 && random.next_int_bounded(LOOKS_SELDOM) == 0;
                let finds = looks && random.next_int_bounded(FINDS_SELDOM) == 0;
                if looks && !finds && !stepped_aside {
                    self.stands = between(STANDS, random);
                }
                self.stands == 0 && (stepped_aside || finds)
            }
            Manner::Clings => {
                let is_due = random.next_int_bounded(STIRS_SELDOM) == 0;
                stepped_aside && random.next_bool() || self.stands == 0 && is_due
            }
        };
        if !sets_off {
            return Turn::Rests;
        }
        (self.rests, self.since) = (false, 0);
        Turn::SetsOff
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: [f64; 3] = [0.5, 64.0, 0.5];
    const ASIDE: [f64; 3] = [4.5, 64.0, 0.5];

    /// How long each of 1000 mobs that came to their prey `stood` ticks ago, and maybe near
    /// again since, stays there when it is at `feet` from then on.
    fn waits(how: Manner, stood: u32, feet: [f64; 3]) -> Vec<u32> {
        let mut random = RandomSource::from_world_seed(11);
        let mut waits: Vec<_> = (0..1_000)
            .map(|_| {
                let mut hunt = Pursuit::default();
                hunt.ends(HERE, &mut random);
                for _ in 0..stood {
                    if hunt.turn(how, HERE, &mut random) == Turn::SetsOff {
                        hunt.ends(HERE, &mut random);
                    }
                }
                let mut turns = 1..;
                turns.find(|_| hunt.turn(how, feet, &mut random) == Turn::SetsOff)
            })
            .map(|wait| wait.expect("a tick"))
            .collect();
        waits.sort_unstable();
        waits
    }

    #[test]
    fn rounds_begin_every_twenty_ticks_wherever_the_prey_is() {
        for feet in [HERE, ASIDE] {
            let waits = waits(Manner::Rounds, 0, feet);
            assert!(waits.iter().all(|wait| *wait == ROUND));
        }
    }

    #[test]
    fn a_new_round_begins_at_once_after_a_long_way() {
        let mut random = RandomSource::from_world_seed(11);
        let mut hunt = Pursuit::default();
        for _ in 0..ROUND {
            assert_eq!(hunt.turn(Manner::Rounds, HERE, &mut random), Turn::Goes);
        }
        hunt.ends(HERE, &mut random);
        assert_eq!(hunt.turn(Manner::Rounds, HERE, &mut random), Turn::SetsOff);
        hunt.ends(HERE, &mut random);
        assert_eq!(hunt.turn(Manner::Rounds, HERE, &mut random), Turn::Rests);
    }

    #[test]
    fn a_wolf_follows_at_once_unless_it_just_came() {
        let rested = waits(Manner::Stands, 60, ASIDE);
        let at_once = rested.iter().filter(|wait| **wait == 1).count();
        assert!((650..850).contains(&at_once), "{at_once}");
        let just_came = waits(Manner::Stands, 0, ASIDE);
        assert!(just_came[0] >= STANDS[0] && just_came[999] <= STANDS[1]);
    }

    #[test]
    fn a_wolf_seldom_comes_near_again() {
        let again = waits(Manner::Stands, 0, HERE);
        assert!(again[0] >= STANDS[0]);
        assert!((160..=230).contains(&again[500]), "{}", again[500]);
    }

    #[test]
    fn spiders_come_near_again_at_odd_times_and_follow_soon() {
        let again = waits(Manner::Clings, 0, HERE);
        assert!((32..=39).contains(&again[500]), "{}", again[500]);
        assert!(again[0] >= STANDS[0] && again[999] > 80);
        let after = waits(Manner::Clings, 0, ASIDE);
        assert!(after[500] <= 2 && after[950] <= 6);
    }
}
