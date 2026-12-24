//! Following a way that was found, and looking for a new one in time.
//!
//! Why: players move on, so a way is good for a moment only; but to look for a
//! new one every tick for every mob would cost more than all the rest.
//! Done: a new way when the goal moved or the mob got stuck, a pause after each
//! search that is longer after a long one, and a limit for all mobs together in
//! one tick. Those who do not get a turn keep their old way. Each place is looked
//! at again before a mob goes there, since players dig and pour lava.
//!
//! Sources: the numbers are our own choice, measured in docs/BENCHMARKS.md.

use super::super::Game;
use super::super::movement::room::Blocks;
use super::{Cell, Found, Walker, beyond_reach, distance, find, still_stands};

/// Places that all mobs together may look at in one tick.
const PER_TICK: usize = 1_500;
/// Places one search may look at for each block of its range: who sees farther
/// also finds longer detours, as on the official server.
const PER_BLOCK: f64 = 8.0;
/// Ticks between two searches of a mob, and places that add one more.
const PAUSE: u64 = 10;
const PLACES_PER_TICK: u64 = 10;
/// How much longer it rests if it found no way to the end.
const PATIENCE: u64 = 2;
/// Ticks after which a mob that did not get to the next place is lost.
const LOST: u64 = 40;
/// The same in water and lava, where a block takes a slow mob twice as long.
const LOST_IN_FLUID: u64 = 160;
/// A goal that moved less than this is still the same.
const SAME_GOAL: f64 = 1.0;
/// How near the height of a place counts as there.
const REACHED_HEIGHT: f64 = 0.9;
/// How far below a goal in the air its ground is looked for.
const GOAL_ABOVE_GROUND: i32 = 6;

/// What is left of the searches of this tick.
#[derive(Debug, Default)]
pub(in crate::server::game) struct Planner {
    tick: u64,
    used: usize,
}

impl Planner {
    /// Whether another search may begin in `tick`.
    fn has_time(&mut self, tick: u64) -> bool {
        if self.tick != tick {
            *self = Self { tick, used: 0 };
        }
        self.used < PER_TICK
    }
}

/// The way a mob is on.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::server::game) struct Route {
    places: Vec<[f64; 3]>,
    next: usize,
    /// The place that was last looked at again.
    looked_at: Option<usize>,
    goal: [f64; 3],
    complete: bool,
    /// The tick from which on it may look for a new one.
    again: u64,
    /// The tick in which it got to its last place.
    last_reached: u64,
}

/// Where a mob goes now.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Course {
    /// Along its way, to this place.
    Along([f64; 3]),
    /// The way is behind it, and nothing is between it and the goal.
    Straight,
    /// It cannot get any nearer.
    Stuck,
}

impl Route {
    fn new(found: Found, goal: [f64; 3], tick: u64) -> Self {
        let pause = PAUSE + found.looked_at as u64 / PLACES_PER_TICK;
        let times = if found.complete { 1 } else { PATIENCE };
        Self {
            places: found.places,
            next: 0,
            looked_at: None,
            goal,
            complete: found.complete,
            again: tick + pause * times,
            last_reached: tick,
        }
    }

    /// The place it goes to now from `position`, unless it is at the end. One
    /// is reached when no more than `slack` is missing.
    fn ahead(
        &mut self,
        (position, in_fluid): ([f64; 3], bool),
        slack: f64,
        tick: u64,
    ) -> Option<[f64; 3]> {
        let lost = if in_fluid { LOST_IN_FLUID } else { LOST };
        while let Some(place) = self.places.get(self.next) {
            let [dx, dy, dz] = std::array::from_fn(|axis| place[axis] - position[axis]);
            if dx.hypot(dz) >= slack || dy.abs() >= REACHED_HEIGHT {
                if tick.saturating_sub(self.last_reached) <= lost {
                    return Some(*place);
                }
                // It fell, or was pushed, somewhere else.
                self.give_up();
                return None;
            }
            self.next += 1;
            self.last_reached = tick;
        }
        None
    }

    /// A way to `goal`, and the step along it, for tests that walk.
    #[cfg(test)]
    pub(super) fn of(found: Found, goal: [f64; 3]) -> Self {
        Self::new(found, goal, 0)
    }

    #[cfg(test)]
    pub(super) fn step_along(
        &mut self,
        who: &Traveller,
        in_fluid: bool,
        tick: u64,
    ) -> Option<[f64; 2]> {
        let place = self.ahead((who.position, in_fluid), who.slack(), tick)?;
        Some(step_to(who.position, place, who.speed))
    }

    /// Something is in the way that was not there before.
    pub fn give_up(&mut self) {
        self.next = self.places.len();
        self.complete = false;
    }
}

/// The ground below a goal in the air: who jumps comes down again.
fn grounded(goal: [f64; 3], blocks: &mut impl Blocks) -> [f64; 3] {
    let [x, y, z] = goal.map(|place| place.floor() as i32);
    let mut has_floor = |cell: Cell| {
        let mut any = false;
        blocks.each_box(cell, &mut |_| any = true);
        any
    };
    (0..GOAL_ABOVE_GROUND)
        .find(|down| has_floor([x, y - down - 1, z]))
        .map_or(goal, |down| {
            if down == 0 {
                goal
            } else {
                [goal[0], f64::from(y - down), goal[2]]
            }
        })
}

impl Game {
    /// Up to `most` places around `from` where a mob can stand but not walk to, in no
    /// order. They are at most `range` blocks away to each side, up and down.
    pub(in crate::server::game) fn out_of_reach(
        &mut self,
        from: [f64; 3],
        walker: Walker,
        range: i32,
        most: usize,
    ) -> Vec<[f64; 3]> {
        if !self.planner.has_time(self.tick) {
            return Vec::new();
        }
        let mut columns: Vec<_> = (-range..=range)
            .flat_map(|dx| (-range..=range).map(move |dz| [dx, dz]))
            .collect();
        for last in (1..columns.len()).rev() {
            let other = self.random.next_int_bounded(last as u32 + 1);
            columns.swap(last, other as usize);
        }
        let mut terrain = self.terrain();
        let (places, looked_at) = beyond_reach(from, walker, (range, most), &columns, &mut terrain);
        self.planner.used += looked_at.max(1);
        places
    }

    /// Where a mob that wants to get to `goal` goes in this tick.
    fn course(
        &mut self,
        route: &mut Option<Route>,
        who: &Traveller,
        can_turn: bool,
        goal: [f64; 3],
    ) -> Course {
        let &Traveller {
            position,
            walker,
            range,
            ..
        } = who;
        let tick = self.tick;
        let is_due = route.as_ref().is_none_or(|route| {
            let over = route.next >= route.places.len() && !route.complete;
            tick >= route.again && (over || distance(route.goal, goal) > SAME_GOAL)
        });
        if is_due && can_turn && self.planner.has_time(tick) {
            let mut terrain = self.terrain();
            let ground = grounded(goal, &mut terrain);
            let limit = (range * PER_BLOCK) as usize;
            let found = find(position, ground, walker, (range, limit), &mut terrain);
            self.planner.used += found.looked_at.max(1);
            *route = Some(Route::new(found, goal, tick));
        }
        let body = (position, self.is_fluid_at(position));
        match route {
            None => Course::Stuck,
            Some(route) => match route.ahead(body, who.slack(), tick) {
                Some(place) => {
                    if route.looked_at != Some(route.next) {
                        route.looked_at = Some(route.next);
                        if !still_stands(place, walker, &mut self.terrain()) {
                            route.give_up();
                            return Course::Stuck;
                        }
                    }
                    Course::Along(place)
                }
                None if route.complete => Course::Straight,
                None => Course::Stuck,
            },
        }
    }
}

/// Someone who wants to get somewhere.
#[derive(Debug, Clone, Copy)]
pub(in crate::server::game) struct Traveller {
    pub position: [f64; 3],
    pub on_ground: bool,
    pub walker: Walker,
    /// How far it looks for a way.
    pub range: f64,
    pub speed: f64,
    /// Whether it gets over walls where there is no way.
    pub climbs: bool,
}

impl Traveller {
    /// How near a place it is there. One that is fast does not slow down for the
    /// places on its way.
    fn slack(&self) -> f64 {
        self.walker.slack().max(self.speed)
    }
}

/// What a traveller does in this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::server::game) struct Step {
    /// How far it goes, in blocks.
    pub by: [f64; 2],
    /// Whether it follows a way that was checked for dangers.
    pub is_checked: bool,
    /// It cannot get any nearer.
    pub is_stuck: bool,
}

impl Game {
    /// Whether a mob in water or lava can choose a way: one that sinks only when
    /// it is at the ground.
    fn can_swim_on(&self, who: &Traveller) -> bool {
        let [x, y, z] = who.position;
        self.is_fluid_at(who.position) && (who.walker.floats || !self.is_fluid_at([x, y - 1.0, z]))
    }

    /// The next step of a mob towards `goal`.
    pub(in crate::server::game) fn step_towards(
        &mut self,
        route: &mut Option<Route>,
        who: &Traveller,
        goal: [f64; 3],
    ) -> Step {
        let can_turn = who.on_ground || self.can_swim_on(who);
        let to = |place| step_to(who.position, place, who.speed);
        match self.course(route, who, can_turn, goal) {
            Course::Along(place) => Step {
                by: to(place),
                is_checked: true,
                is_stuck: false,
            },
            Course::Stuck if !who.climbs => Step {
                by: [0.0; 2],
                is_checked: true,
                is_stuck: true,
            },
            Course::Straight | Course::Stuck => Step {
                by: to(goal),
                is_checked: false,
                is_stuck: false,
            },
        }
    }
}

/// The step from `position` towards `place` at `speed`, but not beyond it.
fn step_to(position: [f64; 3], place: [f64; 3], speed: f64) -> [f64; 2] {
    let [dx, dz] = [place[0] - position[0], place[2] - position[2]];
    let away = dx.hypot(dz);
    if away < f64::EPSILON {
        return [0.0; 2];
    }
    let part = speed.min(away) / away;
    [dx * part, dz * part]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(places: &[[f64; 3]]) -> Route {
        let found = Found {
            places: places.to_vec(),
            complete: true,
            looked_at: 200,
        };
        Route::new(found, [9.5, 0.0, 0.5], 100)
    }

    #[test]
    fn a_mob_goes_from_place_to_place() {
        let mut route = route(&[[1.5, 0.0, 0.5], [2.5, 1.0, 0.5]]);
        assert_eq!(
            route.ahead(([0.5, 0.0, 0.5], false), 0.3, 101),
            Some([1.5, 0.0, 0.5])
        );
        assert_eq!(
            route.ahead(([1.3, 0.0, 0.5], false), 0.3, 101),
            Some([2.5, 1.0, 0.5])
        );
        // Below the step it is not there yet.
        assert_eq!(
            route.ahead(([2.4, 0.0, 0.5], false), 0.3, 101),
            Some([2.5, 1.0, 0.5])
        );
        assert_eq!(route.ahead(([2.4, 1.0, 0.5], false), 0.3, 101), None);
        assert!(route.complete);
    }

    #[test]
    fn a_mob_that_fell_off_its_way_looks_for_another() {
        let mut route = route(&[[1.5, 3.0, 0.5]]);
        let below = [1.5, 0.0, 0.5];
        assert!(route.ahead((below, false), 0.3, 100 + LOST).is_some());
        // Swimming takes longer.
        assert!(
            route
                .clone()
                .ahead((below, true), 0.3, 101 + LOST)
                .is_some()
        );
        assert_eq!(route.ahead((below, false), 0.3, 101 + LOST), None);
        assert!(!route.complete, "it may look again");
    }

    #[test]
    fn a_long_search_is_followed_by_a_long_pause() {
        assert_eq!(route(&[]).again, 130);
    }

    #[test]
    fn all_mobs_share_the_time_of_a_tick() {
        let mut planner = Planner::default();
        assert!(planner.has_time(7));
        planner.used += PER_TICK;
        assert!(!planner.has_time(7));
        assert!(planner.has_time(8));
    }
}
