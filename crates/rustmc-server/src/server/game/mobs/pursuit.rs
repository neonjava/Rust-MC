//! What a mob does once it has come up to its prey.
//!
//! Why: one that pushes against its prey all the time slides along walls, never looks
//! away, and is behind a player who steps aside without any delay.
//! Done: the beat to which monsters set off, the rounds in which zombies, creepers,
//! endermen and vermin hunt, the pause of a wolf that got where it wanted to, and the steps
//! with which spiders come near again.
//! TODO: nothing known.
//!
//! Sources: hunts of 16 mobs of each kind, players who stepped aside, and players who could
//! be hunted only from an odd tick on, on the official 26.3 server
//! (docs/provenance/mob-behaviour.md).

use super::look::between;
use crate::vanilla::random::RandomSource;

/// Ticks from the beginning of a round to that of the next one, also while there is nobody
/// to go for, and until a new mob may begin its first.
const ROUND: u32 = 20;
const FIRST_ROUND: u32 = 22;
/// In one of how many ticks one that clings looks for a way again though its prey stands still,
/// and for how many ticks it does not after that, at least and at most: when there was one, and
/// when it had gone that way before.
const LOOKS_SELDOM: u32 = 20;
const LOOKS_AGAIN: [u32; 2] = [4, 10];
const LOOKS_LATER: [u32; 2] = [19, 25];
/// In one of how many cases one that stands at its prey comes near once more, and after how
/// many ticks, at least and at most: when it had followed prey that stepped aside, and else.
const AGAIN_AFTER_FOLLOWING: (u32, [u32; 2]) = (2, [8, 30]);
const AGAIN: (u32, [u32; 2]) = (3, [8, 64]);
/// In one of how many cases one that stands does not follow at once when its prey steps
/// aside, and how many ticks after it got there it does so at the earliest, at least and at
/// most.
const DOZES_SELDOM: u32 = 4;
const DOZES: [u32; 2] = [17, 40];
/// How far prey goes before somebody comes after it.
const STEPPED_ASIDE: f64 = 1.0;

/// How a kind of mob hunts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::server::game) enum Manner {
    /// In rounds. When its way ends before the next one, it is like a mob without prey.
    Rounds,
    /// It stands at its prey until that steps aside, but may come near once more.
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
    /// Ticks until the next round may begin.
    ready_in: u32,
    /// Ticks since it set off.
    ran: u32,
    /// Whether it has not set off after this prey yet.
    is_new: bool,
    /// Whether it leapt, and goes on when it is down.
    leapt: bool,
    /// Ticks for which it stands for sure or does not look for a way, or until it comes near
    /// once more.
    stands: u32,
    /// Whether it set off because its prey stepped aside.
    follows: bool,
    /// Ticks for which it does not follow prey that steps aside.
    dozes: u32,
    /// Where its prey was when it got there, or looked for a way.
    at: [f64; 3],
}

impl Pursuit {
    /// That of a new mob, which sets off to the beat of its rounds.
    pub fn waiting() -> Self {
        Self {
            rests: true,
            is_new: true,
            ready_in: FIRST_ROUND,
            ..Self::default()
        }
    }

    /// That of a new animal, which sets off one or two ticks later, by its number.
    pub fn of_animal(entity_id: i32) -> Self {
        Self {
            ready_in: FIRST_ROUND + 1 + entity_id.rem_euclid(2) as u32,
            ..Self::waiting()
        }
    }

    /// One tick without prey, or in which something else keeps it.
    pub fn idles(&mut self) {
        (self.rests, self.is_new, self.leapt) = (true, true, false);
        self.is_time(true);
    }

    /// Whether it noticed its prey but has not set off after it.
    pub fn is_new(&self) -> bool {
        self.is_new
    }

    /// Whether it set off after its prey, and no leap ended that.
    pub fn is_on(&self) -> bool {
        !self.is_new && !self.leapt
    }

    /// For how many ticks it has been on its way, if it is.
    pub fn runs_for(&self) -> Option<u32> {
        (!self.rests).then_some(self.ran)
    }

    /// One tick of the beat; whether a round may begin. One that `rests` and lets the time
    /// go by waits for the next.
    fn is_time(&mut self, rests: bool) -> bool {
        self.ready_in = self.ready_in.saturating_sub(1);
        let is_time = rests && self.ready_in == 0;
        if is_time {
            self.ready_in = ROUND;
        }
        is_time
    }

    /// Its way to prey at `feet` is behind it.
    pub fn ends(&mut self, how: Manner, feet: [f64; 3], random: &mut RandomSource) {
        if !self.rests {
            self.rests = true;
            if how != Manner::Clings {
                self.at = feet;
            }
            if how == Manner::Stands {
                let (seldom, when) = if self.follows {
                    AGAIN_AFTER_FOLLOWING
                } else {
                    AGAIN
                };
                let mut draw = |seldom, when| {
                    (random.next_int_bounded(seldom) == 0).then(|| between(when, random))
                };
                self.stands = draw(seldom, when).unwrap_or(u32::MAX);
                self.dozes = draw(DOZES_SELDOM, DOZES).unwrap_or(0);
            }
        }
    }

    /// One that clings looked for a way, and had that one behind it.
    pub fn finds_no_way(&mut self, random: &mut RandomSource) {
        self.stands = between(LOOKS_LATER, random);
    }

    /// It leaps at its prey, which ends its way. When it is down again it sets off, unless it
    /// began its last way less than a round ago.
    pub fn leaps(&mut self) {
        (self.rests, self.leapt) = (true, true);
    }

    /// One tick of the hunt for prey at `feet`. One that `cannot_go`, for example in the air,
    /// does not set off.
    pub fn turn(
        &mut self,
        how: Manner,
        (feet, cannot_go): ([f64; 3], bool),
        random: &mut RandomSource,
    ) -> Turn {
        // The beat waits for one that leaps. For one that clings or stands the hunt goes on
        // when its way ends, so only its first way and those after leaps begin to the beat.
        let begins = how == Manner::Rounds || self.leapt || self.is_new;
        let is_time = self.is_time(self.rests && begins && !(self.leapt && cannot_go));
        self.stands = self.stands.saturating_sub(1);
        self.dozes = self.dozes.saturating_sub(1);
        let far = (feet[0] - self.at[0]).hypot(feet[2] - self.at[2]);
        let stepped_aside = far > STEPPED_ASIDE;
        let looks = how == Manner::Clings && !begins && !cannot_go && self.stands == 0;
        if !self.rests {
            self.ran = self.ran.saturating_add(1);
        }
        if looks {
            // It looks for a way again, also while it still goes.
            if stepped_aside || random.next_int_bounded(LOOKS_SELDOM) == 0 {
                (self.at, self.rests) = (feet, false);
                self.stands = between(LOOKS_AGAIN, random);
                return Turn::SetsOff;
            }
        }
        if !self.rests {
            return Turn::Goes;
        }
        let sets_off = match how {
            _ if self.leapt || self.is_new => is_time,
            Manner::Rounds => is_time,
            Manner::Clings => false,
            Manner::Stands => stepped_aside && self.dozes == 0 || self.stands == 0,
        };
        if !sets_off || cannot_go {
            return Turn::Rests;
        }
        self.follows = stepped_aside && !self.is_new;
        (self.rests, self.is_new, self.ran) = (false, false, 0);
        self.leapt = false;
        if begins {
            self.ready_in = ROUND;
        }
        if how == Manner::Clings {
            // It may look again at once.
            self.stands = 0;
        }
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
                hunt.leaps();
                while hunt.turn(how, (HERE, false), &mut random) != Turn::SetsOff {}
                hunt.ends(how, HERE, &mut random);
                for _ in 0..stood {
                    if hunt.turn(how, (HERE, false), &mut random) == Turn::SetsOff {
                        hunt.ends(how, HERE, &mut random);
                    }
                }
                let mut turns = 1..;
                turns.find(|_| hunt.turn(how, (feet, false), &mut random) == Turn::SetsOff)
            })
            .map(|wait| wait.expect("a tick"))
            .collect();
        waits.sort_unstable();
        waits
    }

    #[test]
    fn rounds_begin_every_twenty_ticks_wherever_the_prey_is() {
        let mut random = RandomSource::from_world_seed(11);
        for feet in [HERE, ASIDE] {
            let mut hunt = Pursuit::waiting();
            let begins: Vec<_> = (1..=65)
                .filter(|_| {
                    let turn = hunt.turn(Manner::Rounds, (feet, false), &mut random);
                    hunt.ends(Manner::Rounds, feet, &mut random);
                    turn == Turn::SetsOff
                })
                .collect();
            assert_eq!(begins, [22, 42, 62]);
        }
    }

    #[test]
    fn who_leapt_goes_on_as_soon_as_it_is_down() {
        let mut random = RandomSource::from_world_seed(11);
        // Leaps of 11 ticks: one that began its way long ago, and a new one near its prey.
        for (mut hunt, waits) in [(Pursuit::default(), 0), (Pursuit::waiting(), 10)] {
            hunt.leaps();
            let mut turn = |flies| hunt.turn(Manner::Clings, (HERE, flies), &mut random);
            assert!((0..11).all(|_| turn(true) == Turn::Rests));
            assert!((0..waits).all(|_| turn(false) == Turn::Rests));
            assert_eq!(turn(false), Turn::SetsOff);
            assert_eq!(turn(false), Turn::Goes);
        }
    }

    #[test]
    fn who_notices_somebody_or_is_in_the_air_waits_for_the_next_beat() {
        let mut random = RandomSource::from_world_seed(11);
        // It notices somebody in tick 30, and flies from a blow in tick 41 to 50.
        for how in [Manner::Rounds, Manner::Clings] {
            let mut hunt = Pursuit::waiting();
            let begins: Vec<_> = (1..=100)
                .filter(|tick| {
                    if *tick < 30 {
                        hunt.idles();
                        return false;
                    }
                    let flies = (41..=50).contains(tick);
                    hunt.turn(how, (HERE, flies), &mut random) == Turn::SetsOff
                })
                .collect();
            // One that clings also looks for its way again.
            assert_eq!(begins[0], 62, "{how:?}");
            assert!(how == Manner::Clings || begins.len() == 1);
            assert_eq!(hunt.runs_for(), Some(38));
        }
    }

    #[test]
    fn a_new_round_begins_at_once_after_a_long_way() {
        let mut random = RandomSource::from_world_seed(11);
        let mut hunt = Pursuit::default();
        let mut turn = |hunt: &mut Pursuit| hunt.turn(Manner::Rounds, (HERE, false), &mut random);
        let mut chance = RandomSource::from_world_seed(12);
        for _ in 0..ROUND {
            assert_eq!(turn(&mut hunt), Turn::Goes);
        }
        hunt.ends(Manner::Rounds, HERE, &mut chance);
        assert_eq!(turn(&mut hunt), Turn::SetsOff);
        hunt.ends(Manner::Rounds, HERE, &mut chance);
        assert_eq!(turn(&mut hunt), Turn::Rests);
    }

    #[test]
    fn three_of_four_wolves_follow_at_once_and_the_others_later() {
        let follows = waits(Manner::Stands, 0, ASIDE);
        let at_once = follows.iter().filter(|wait| **wait == 1).count();
        assert!((700..800).contains(&at_once), "{at_once}");
        assert!(follows[at_once] >= AGAIN.1[0] && follows[999] <= DOZES[1]);
    }

    #[test]
    fn a_wolf_comes_near_once_more_or_stays() {
        let mut random = RandomSource::from_world_seed(11);
        for (follows, (seldom, when)) in [(false, AGAIN), (true, AGAIN_AFTER_FOLLOWING)] {
            let mut came = 0;
            for _ in 0..1_000 {
                let mut hunt = Pursuit {
                    follows,
                    ..Pursuit::default()
                };
                hunt.ends(Manner::Stands, HERE, &mut random);
                let mut turns = 1..=400;
                let again = turns.find(|_| {
                    hunt.turn(Manner::Stands, (HERE, false), &mut random) == Turn::SetsOff
                });
                if let Some(tick) = again {
                    assert!((when[0]..=when[1]).contains(&tick), "{tick}");
                    came += 1;
                }
            }
            let expected = 1_000 / seldom;
            assert!((expected - 60..expected + 60).contains(&came), "{came}");
        }
    }

    /// A spider that came to prey at `HERE` a while ago, and whether there was a way when it
    /// looked again just now.
    fn clinging(found: bool, random: &mut RandomSource) -> Pursuit {
        let mut hunt = Pursuit {
            at: HERE,
            ..Pursuit::default()
        };
        while hunt.turn(Manner::Clings, (HERE, false), random) != Turn::SetsOff {}
        if !found {
            hunt.finds_no_way(random);
        }
        hunt.ends(Manner::Clings, HERE, random);
        hunt
    }

    #[test]
    fn a_spider_looks_again_later_when_its_way_was_behind_it() {
        let mut random = RandomSource::from_world_seed(11);
        for (found, [least, _]) in [(true, LOOKS_AGAIN), (false, LOOKS_LATER)] {
            let mut waits: Vec<_> = (0..1_000)
                .map(|_| {
                    let mut hunt = clinging(found, &mut random);
                    let mut turn = || hunt.turn(Manner::Clings, (HERE, false), &mut random);
                    (1..).find(|_| turn() == Turn::SetsOff).expect("a tick")
                })
                .collect();
            waits.sort_unstable();
            // Half of those that look in one of 20 ticks did so after 14.
            let middle = least + 3 + 14;
            assert_eq!(waits[0], least);
            assert!(
                (middle - 3..=middle + 3).contains(&waits[500]),
                "{}",
                waits[500]
            );
        }
    }

    #[test]
    fn a_spider_follows_at_once_unless_it_just_looked() {
        let mut random = RandomSource::from_world_seed(11);
        for (stood, most) in [(0, LOOKS_AGAIN[1]), (LOOKS_AGAIN[1], 1)] {
            for _ in 0..100 {
                let mut hunt = clinging(true, &mut random);
                hunt.stands = hunt.stands.saturating_sub(stood);
                let mut turn = || hunt.turn(Manner::Clings, (ASIDE, false), &mut random);
                let wait = (1..).find(|_| turn() == Turn::SetsOff).expect("a tick");
                assert!(wait <= most, "{wait}");
            }
        }
    }

    #[test]
    fn a_spider_that_follows_and_leaps_goes_on_when_it_is_down() {
        let mut random = RandomSource::from_world_seed(11);
        let mut hunt = clinging(true, &mut random);
        while hunt.turn(Manner::Clings, (ASIDE, false), &mut random) != Turn::SetsOff {}
        assert!(hunt.is_on());
        hunt.leaps();
        for _ in 0..11 {
            let turn = hunt.turn(Manner::Clings, (ASIDE, true), &mut random);
            assert!(turn == Turn::Rests && !hunt.is_on());
        }
        let turn = hunt.turn(Manner::Clings, (ASIDE, false), &mut random);
        assert!(turn == Turn::SetsOff && hunt.is_on());
        // One that leaps again soon after that waits for the beat.
        hunt.leaps();
        let mut turn = |flies| hunt.turn(Manner::Clings, (ASIDE, flies), &mut random);
        assert!((0..11).all(|_| turn(true) == Turn::Rests));
        assert_eq!((1..).find(|_| turn(false) == Turn::SetsOff), Some(9));
    }

    #[test]
    fn a_wolf_that_followed_somebody_goes_on_right_after_a_leap() {
        let mut random = RandomSource::from_world_seed(12);
        let mut hunt = Pursuit::default();
        // It came to its prey long ago, follows it aside and leaps on the way.
        hunt.ends(Manner::Stands, HERE, &mut random);
        hunt.dozes = 0;
        for _ in 0..ROUND {
            hunt.turn(Manner::Stands, (HERE, false), &mut random);
        }
        let mut turn = |hunt: &mut Pursuit| hunt.turn(Manner::Stands, (ASIDE, false), &mut random);
        while hunt.rests {
            turn(&mut hunt);
        }
        hunt.leaps();
        assert_eq!(turn(&mut hunt), Turn::SetsOff);
        // One that leaps again soon after that waits for the beat.
        hunt.leaps();
        let waits = (1..).find(|_| turn(&mut hunt) == Turn::SetsOff);
        assert_eq!(waits, Some(ROUND));
    }
}
