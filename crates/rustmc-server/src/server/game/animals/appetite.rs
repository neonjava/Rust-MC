//! How animals mind the food that somebody holds.
//!
//! Why: an animal that turns at once and follows every step looks like a dog on a lead.
//! Done: when each kind notices food, how near it comes, and when it looks for a new way to
//! somebody who walks on.
//! TODO: the pause after a player who held food left. Cats, wolves, foxes and rabbits have
//! errands of their own.
//!
//! Sources: animals of each kind that were followed tick by tick while a player held their
//! food, stood, and walked past them on the official Java 26.3 server
//! (docs/provenance/mob-behaviour.md).

use super::pets::distance;
use super::species::AnimalKind;
use crate::server::game::paths::Aim;
use crate::vanilla::random::RandomSource;

/// How an animal minds the food that somebody holds.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Appetite {
    /// Ticks until it notices the food near it; `None` without any.
    notices_in: Option<u32>,
    /// Who holds its food and whether it goes there, and when it made up its mind.
    mind: Option<([f64; 3], bool, u64)>,
    /// Where they were in the last two ticks.
    trail: Option<[[f64; 3]; 2]>,
}

/// How an animal follows food that is in no hurry.
#[derive(Debug, Clone, Copy)]
pub(super) struct Ease {
    /// How far away the food is when it sets off, and when it stops.
    starts: f64,
    stops: f64,
    /// How its ways end, and when it looks for a new one.
    aim: Aim,
    /// Whether it sees only where the food was a tick ago.
    is_slow: bool,
}

impl AnimalKind {
    /// Goats and armadillos take a while to notice food and to see where it goes.
    fn ease(self) -> Option<Ease> {
        let (starts, stops, ends, leeway, is_slow) = match self {
            Self::Goat => (2.6, 2.5, 0, 2.5, true),
            Self::Armadillo => (2.0, 2.0, 2, 2.5, false),
            _ => return None,
        };
        Some(Ease {
            starts,
            stops,
            aim: Aim::Loosely {
                stops: ends,
                leeway,
            },
            is_slow,
        })
    }

    /// How it follows food.
    pub fn follows(self) -> Aim {
        self.ease().map_or(Aim::Closely, |ease| ease.aim)
    }

    /// Whether its head is quick to turn to food.
    pub fn turns_to_food(self) -> bool {
        self.ease().is_none()
    }
}

impl Appetite {
    /// One that is in no hurry looks out for food once in so many ticks and takes so many
    /// more to set off. Others think of it in every second tick.
    const LOOKS_EVERY: u32 = 20;
    const SETS_OFF: u32 = 4;
    const THINKS_EVERY: u64 = 2;
    /// How near to the food the others stop.
    const STOPS: f64 = 2.5;

    /// The holder of `food` whom the animal `who`, that is so of a `kind`, minds in this
    /// `tick`, and whether it goes nearer.
    pub fn minds(
        &mut self,
        (who, kind, at): (i32, AnimalKind, [f64; 3]),
        food: Option<[f64; 3]>,
        tick: u64,
        random: &mut RandomSource,
    ) -> Option<([f64; 3], bool)> {
        let away = |food: [f64; 3]| distance(food, at);
        // One that did something else meanwhile forgot it.
        let before = self.mind.filter(|(_, _, then)| then + 1 == tick);
        if let Some(ease) = kind.ease() {
            let wait = || Self::SETS_OFF + random.next_int_bounded(Self::LOOKS_EVERY);
            let left = food.map(|_| {
                self.notices_in
                    .map_or_else(wait, |left| left.saturating_sub(1))
            });
            self.notices_in = left;
            let went = before.is_some_and(|(_, goes, _)| goes);
            let limit = if went { ease.stops } else { ease.starts };
            let trail = food.map(|food| self.trail.map_or([food; 2], |[late, _]| [food, late]));
            self.trail = trail;
            let noticed = food.filter(|_| left == Some(0));
            self.mind = noticed.map(|food| (food, away(food) > limit, tick));
            // It sees where they were a moment ago, and goes one tick further.
            let seen = trail.map(|[now, late]| if ease.is_slow { late } else { now });
            return seen
                .zip(self.mind)
                .map(|(seen, (_, goes, _))| (seen, went || goes));
        }
        self.mind = if tick.wrapping_add_signed(who.into()) % Self::THINKS_EVERY == 0 {
            food.map(|food| (food, away(food) > Self::STOPS, tick))
        } else {
            before.map(|(food, goes, _)| (food, goes, tick))
        };
        self.mind.map(|(food, goes, _)| (food, goes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: [f64; 3] = [0.5, 0.0, 0.5];

    fn food(away: f64) -> Option<[f64; 3]> {
        Some([0.5 + away, 0.0, 0.5])
    }

    #[test]
    fn a_cow_makes_up_its_mind_in_every_second_tick() {
        let mut random = RandomSource::from_world_seed(1);
        let mut cow = Appetite::default();
        let mut goes = |away, tick| {
            cow.minds((4, AnimalKind::Cow, HERE), food(away), tick, &mut random)
                .map(|(_, goes)| goes)
        };
        assert_eq!(goes(3.0, 1), None, "not yet");
        assert_eq!(goes(3.0, 2), Some(true));
        // It goes on for a tick before it sees that it is there.
        assert_eq!(goes(2.4, 3), Some(true));
        assert_eq!(goes(2.4, 4), Some(false));
        // It did something else for a while, so the old mind does not count.
        assert_eq!(goes(3.0, 7), None);
    }

    /// So a rabbit that hops goes on until it comes down.
    #[test]
    fn food_is_farther_away_from_one_in_the_air() {
        let mut random = RandomSource::from_world_seed(1);
        let goes = |high| {
            let who = (4, AnimalKind::Rabbit, [HERE[0], high, HERE[2]]);
            Appetite::default().minds(who, food(2.4), 2, &mut random)
        };
        assert_eq!(
            [0.0, 1.0].map(goes),
            [false, true].map(|goes| food(2.4).map(|at| (at, goes)))
        );
    }

    #[test]
    fn a_goat_takes_its_time_and_sees_where_the_food_was() {
        let mut random = RandomSource::from_world_seed(7);
        let mut goat = Appetite::default();
        let mut minds = |away, tick| {
            let who = (4, AnimalKind::Goat, HERE);
            goat.minds(who, food(away), tick, &mut random)
        };
        let first = (0..100).find(|tick| minds(2.55, *tick).is_some());
        let first = first.expect("it notices");
        assert!((4..24).contains(&first), "{first}");
        // It stands until the food is 2.6 blocks away, then goes on to 2.5 and a tick more.
        assert_eq!(minds(2.55, first + 1), food(2.55).map(|at| (at, false)));
        assert_eq!(minds(2.7, first + 2), food(2.55).map(|at| (at, true)));
        assert_eq!(minds(2.55, first + 3), food(2.7).map(|at| (at, true)));
        assert_eq!(minds(2.45, first + 4), food(2.55).map(|at| (at, true)));
        assert_eq!(minds(2.45, first + 5), food(2.45).map(|at| (at, false)));
    }
}
