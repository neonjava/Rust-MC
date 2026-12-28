//! Following a way that was found, and looking for a new one in time.
//!
//! Why: players move on, so a way is good for a moment only; but to look for a
//! new one every tick for every mob would cost more than all the rest.
//! Done: a new way when the goal moved or the mob got stuck, a pause after each
//! search that is longer after a long one, and a limit for all mobs together in
//! one tick. Those who do not get a turn keep their old way. Each place is looked
//! at again before a mob goes there, since players dig and pour lava. Who does not get to
//! one in time gives up. Spiders run on at the end of a way, and do not go the same way twice.
//!
//! Sources: the numbers are our own choice, measured in docs/BENCHMARKS.md; how spiders
//! end a way, and when mobs give up, from the official Java 26.3 server (docs/provenance/mob-paths.md).

use super::super::Game;
use super::super::mobs::attribute_of;
use super::super::movement::room::Blocks;
use super::{
    Cell, Found, Reach, Walker, beyond_reach, distance, find, steps_between, still_stands,
};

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
/// Ticks in which a mob with a speed attribute of 1 has to get one block nearer to the next
/// place. After that it is lost. Slower ones get more, for example 200 ticks with 0.3.
const PATIENCE_PER_BLOCK: f64 = 60.0;
/// A goal that moved less than this is still the same.
const SAME_GOAL: f64 = 1.0;
/// The same for a mob that stands where its way ended: somebody who went on meanwhile is
/// farther away than it wants to be.
const STILL_THERE: f64 = 0.5;
/// How near the height of a place counts as there.
const REACHED_HEIGHT: f64 = 1.0;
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
    /// The cell it begins in.
    from: Cell,
    places: Vec<[f64; 3]>,
    next: usize,
    /// Whether its mob wants to know the way anew.
    is_old: bool,
    /// The place that was last looked at again.
    looked_at: Option<usize>,
    goal: [f64; 3],
    complete: bool,
    /// Whether it began in the cell of its goal.
    was_there: bool,
    /// The tick from which on it may look for a new one.
    again: u64,
    /// Until when it has to be at the next place.
    lost_at: Option<u64>,
    /// How fast one that climbs runs on at its end, and whether it is there.
    pace: f64,
    has_run_on: bool,
}

/// Where a mob goes now.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Course {
    /// Along its way, to this place.
    Along([f64; 3]),
    /// The way is behind it, and nothing is between it and the goal.
    Straight,
    /// Its way is behind it, and that was near enough.
    There,
    /// It cannot get any nearer.
    Stuck,
}

impl Route {
    fn new(from: Cell, found: Found, goal: [f64; 3], tick: u64) -> Self {
        let pause = PAUSE + found.looked_at as u64 / PLACES_PER_TICK;
        let times = if found.complete { 1 } else { PATIENCE };
        Self {
            from,
            places: found.places,
            next: 0,
            is_old: false,
            looked_at: None,
            goal,
            complete: found.complete,
            was_there: false,
            again: tick + pause * times,
            lost_at: None,
            pace: 0.0,
            has_run_on: false,
        }
    }

    /// The step of a mob that climbs and is so `wide`, at `position` at the end of its way.
    /// It runs at the corner of its goal's block until it is nearer to the middle of that
    /// than it is wide. A narrow one never is, and circles there.
    pub fn runs_on(&mut self, position: [f64; 3], wide: f64) -> Option<[f64; 2]> {
        if !self.is_over() || self.has_run_on {
            return None;
        }
        let corner = self.goal.map(f64::floor);
        let mut away: [f64; 3] = std::array::from_fn(|axis| corner[axis] + 0.5 - position[axis]);
        if position[1] >= corner[1] {
            // On top of its goal it is there as well.
            away[1] = away[1].clamp(-0.5, 0.5);
        }
        if distance(away, [0.0; 3]) < wide {
            self.has_run_on = true;
            return None;
        }
        let [dx, dz] = [0, 2].map(|axis| corner[axis] - position[axis]);
        let length = dx.hypot(dz);
        // It does not slow down, so it runs past the corner.
        (length > f64::EPSILON).then(|| [dx, dz].map(|part| part / length * self.pace))
    }

    /// The place it goes to now from `position`, unless it is at the end. One is reached
    /// when less than `slack` is missing along each axis to what is `lead` before it, or
    /// when it is behind. `pace` is how far it goes in a tick.
    fn ahead(
        &mut self,
        (position, pace): ([f64; 3], f64),
        (slack, lead): (f64, f64),
        tick: u64,
    ) -> Option<[f64; 3]> {
        while let Some(place) = self.places.get(self.next) {
            let [dx, dy, dz] = std::array::from_fn(|axis| place[axis] - position[axis]);
            let missing = (dx - lead).abs().max((dz - lead).abs());
            let is_there = missing < slack && dy.abs() < REACHED_HEIGHT;
            if !is_there && !self.is_behind(*place, position) {
                let place = *place;
                let lost_at = *self.lost_at.get_or_insert_with(|| {
                    let patience = PATIENCE_PER_BLOCK / attribute_of(pace).max(f64::EPSILON);
                    tick.saturating_add((distance(place, position) * patience) as u64)
                });
                if tick <= lost_at {
                    return Some(place);
                }
                // It fell, was pushed somewhere else, or somebody is in its way.
                self.give_up();
                return None;
            }
            self.next += 1;
            self.lost_at = None;
        }
        None
    }

    /// Whether who is at `position` got past `place`, for example in a leap: from there
    /// it is nearer to the place that comes after it than from `place`, or than to `place`.
    fn is_behind(&self, place: [f64; 3], position: [f64; 3]) -> bool {
        self.places.get(self.next + 1).is_some_and(|after| {
            let is_level = (place[1] - position[1]).abs() < REACHED_HEIGHT;
            let left = distance(position, *after);
            is_level && (left < distance(place, *after) || left < distance(position, place))
        })
    }

    /// A way to `goal`, and the step along it, for tests that walk.
    #[cfg(test)]
    pub(super) fn of(found: Found, goal: [f64; 3]) -> Self {
        Self::new([0; 3], found, goal, 0)
    }

    #[cfg(test)]
    pub(super) fn step_along(&mut self, who: &Traveller, tick: u64) -> Option<[f64; 2]> {
        let place = self.ahead(
            (who.position, who.speed),
            (who.walker.slack(), who.walker.lead()),
            tick,
        )?;
        Some(step_to(who.position, place, who.speed))
    }

    /// Whether it led to `goal` and is behind the mob.
    pub fn has_led_to(&self, goal: [f64; 3]) -> bool {
        self.is_over() && distance(self.goal, goal) <= STILL_THERE
    }

    /// Whether the mob was there already when it looked for a way.
    pub fn leads_nowhere(&self) -> bool {
        self.was_there
    }

    fn is_over(&self) -> bool {
        self.next >= self.places.len()
    }

    /// It ends where the mob is now: in a leap at its goal.
    pub fn ends_here(&mut self) {
        self.next = self.places.len();
        self.complete = true;
    }

    /// Its mob sets off once more and looks for the way again.
    pub fn is_wanted_anew(&mut self) {
        self.is_old = true;
    }

    /// Something is in the way that was not there before.
    pub fn give_up(&mut self) {
        self.next = self.places.len();
        self.complete = false;
    }
}

/// The ground below a goal in the air: who jumps comes down again.
pub(super) fn grounded(goal: [f64; 3], blocks: &mut impl Blocks) -> [f64; 3] {
    let [x, y, z] = goal.map(|place| place.floor() as i32);
    let mut has_floor = |cell: Cell| {
        let mut any = false;
        blocks.each_box(cell, &mut |_| any = true);
        any
    };
    // On a slab or the like it is as high as it should be.
    if has_floor([x, y, z]) {
        return goal;
    }
    (0..GOAL_ABOVE_GROUND)
        .find(|down| has_floor([x, y - down - 1, z]))
        .map_or(goal, |down| [goal[0], f64::from(y - down), goal[2]])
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
            let over = route.is_over();
            let stands = over && who.aim == Aim::WHOLE_WAY;
            let same = if stands { STILL_THERE } else { SAME_GOAL };
            let follows = who.aim == Aim::Closely && route.complete;
            let blocks = |place: [f64; 3]| place.map(f64::floor);
            let is_new = match who.aim {
                Aim::Closely if follows => blocks(route.goal) != blocks(goal),
                Aim::Loosely { stops, .. } if over => {
                    let [here, there] = [position, goal].map(|place| walker.first_cell(place));
                    steps_between(here, there) > stops
                }
                Aim::Loosely { leeway, .. } => {
                    let middle = blocks(route.goal).map(|part| part + 0.5);
                    (goal[0] - middle[0]).hypot(goal[2] - middle[2]) > leeway
                }
                _ => distance(route.goal, goal) > same,
            };
            // Who got where it wanted to may look for a way to the next place at once.
            let rested = tick >= route.again
                || follows
                || route.complete && (over || matches!(who.aim, Aim::Loosely { .. }));
            route.is_old || rested && (over && !route.complete || is_new)
        });
        let mut sets_off = false;
        if is_due && can_turn && self.planner.has_time(tick) {
            sets_off = who.aim == Aim::WHOLE_WAY;
            let mut terrain = self.terrain();
            let ground = grounded(goal, &mut terrain);
            let limit = (range * PER_BLOCK) as usize;
            let stops = match who.aim {
                Aim::Stroll { stops } | Aim::Loosely { stops, .. } => stops,
                Aim::Exactly | Aim::Closely => 0,
            };
            let reach = Reach {
                range,
                limit,
                stops,
            };
            let mut found = find(position, ground, walker, reach, &mut terrain);
            self.planner.used += found.looked_at.max(1);
            let from = walker.first_cell(position);
            let was_there = found.complete && found.places.is_empty();
            if was_there && who.aim == Aim::WHOLE_WAY {
                // Already in that cell it still goes to its middle.
                let [x, z] = [from[0], from[2]].map(|at| f64::from(at) + 0.5 + walker.lead());
                found.places.push([x, ground[1], z]);
            }
            let mut new = Route::new(from, found, goal, tick);
            new.was_there = was_there;
            let same = |old: &Route| old.from == new.from && old.places == new.places;
            match route {
                // It is on that way already, and does not get more patient with it.
                Some(old) if who.climbs && !old.is_over() && same(old) => {
                    (old.goal, old.is_old, old.again) = (new.goal, false, new.again);
                }
                _ => {
                    let was_there = |old: &Route| old.is_over() && old.complete && same(old);
                    if who.climbs && route.as_ref().is_some_and(was_there) {
                        // The way it went before is behind it: it only runs on.
                        new.ends_here();
                    }
                    *route = Some(new);
                }
            }
        }
        let body = (position, who.speed);
        match route {
            None => Course::Stuck,
            Some(route) => match route.ahead(body, (who.walker.slack(), who.walker.lead()), tick) {
                Some(place) => {
                    if route.looked_at != Some(route.next) {
                        route.looked_at = Some(route.next);
                        if !still_stands(place, walker, &mut self.terrain()) {
                            route.give_up();
                            return Course::Stuck;
                        }
                    }
                    if let Aim::Loosely { stops, .. } = who.aim {
                        let [here, there] = [position, goal].map(|place| walker.first_cell(place));
                        if stops > 0 && steps_between(here, there) <= stops {
                            // In a block that is near enough it takes one more step.
                            route.ends_here();
                        }
                    }
                    Course::Along(place)
                }
                // One in a block beside that is near enough still takes a step when it sets off.
                None if sets_off && route.complete && !route.was_there => route
                    .places
                    .last()
                    .map_or(Course::There, |&last| Course::Along(last)),
                None if route.complete => match who.aim {
                    Aim::Exactly | Aim::Closely => Course::Straight,
                    Aim::Stroll { .. } | Aim::Loosely { .. } => Course::There,
                },
                None => Course::Stuck,
            },
        }
    }
}

/// How exactly somebody wants to get to its goal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::server::game) enum Aim {
    /// To a place it picked by chance, or up to a foe: it is there where its way ends, so
    /// many steps before the place at most, and stands.
    Stroll { stops: u32 },
    /// Up to somebody, or to the very place.
    Exactly,
    /// The same after somebody whom it follows: it looks for a way anew as soon as they are
    /// in another block.
    Closely,
    /// Up to so many steps before somebody whom it follows at its ease: while it is on its
    /// way they may go `leeway` blocks before it looks for a way anew.
    Loosely { stops: u32, leeway: f64 },
}

impl Aim {
    /// That of most mobs that go for a walk.
    pub const STROLL: Self = Self::Stroll { stops: 1 };
    /// That of who goes all the way.
    pub const WHOLE_WAY: Self = Self::Stroll { stops: 0 };
}

/// Someone who wants to get somewhere.
#[derive(Debug, Clone, Copy)]
pub(in crate::server::game) struct Traveller {
    pub position: [f64; 3],
    pub on_ground: bool,
    pub walker: Walker,
    pub aim: Aim,
    /// How far it looks for a way.
    pub range: f64,
    pub speed: f64,
    /// Whether it gets over walls where there is no way, and ends its ways as spiders do.
    pub climbs: bool,
}

/// What a traveller does in this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::server::game) struct Step {
    /// How far it goes, in blocks.
    pub by: [f64; 2],
    /// Whether it follows a way that was checked for dangers.
    pub is_checked: bool,
    /// It cannot get any nearer, or is near enough.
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
        let course = self.course(route, who, can_turn, goal);
        if who.climbs
            && let Some(route) = route
            && {
                route.pace = who.speed;
                route.is_over()
            }
        {
            let step = route.runs_on(who.position, who.walker.half_width * 2.0);
            return Step {
                by: step.unwrap_or_default(),
                is_checked: false,
                is_stuck: true,
            };
        }
        match course {
            Course::Along(place) => Step {
                by: to(place),
                is_checked: true,
                is_stuck: false,
            },
            Course::Straight => Step {
                by: to(goal),
                is_checked: false,
                is_stuck: false,
            },
            Course::Stuck if who.climbs => Step {
                by: to(goal),
                is_checked: false,
                is_stuck: false,
            },
            Course::There | Course::Stuck => Step {
                by: [0.0; 2],
                is_checked: true,
                is_stuck: true,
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
    use crate::server::game::mobs::speed;

    fn route(places: &[[f64; 3]]) -> Route {
        let found = Found {
            places: places.to_vec(),
            complete: true,
            looked_at: 200,
        };
        Route::new([0; 3], found, [9.5, 0.0, 0.5], 100)
    }

    #[test]
    fn a_mob_goes_from_place_to_place() {
        let mut route = route(&[[1.5, 0.0, 0.5], [2.5, 1.0, 0.5]]);
        assert_eq!(
            route.ahead(([0.5, 0.0, 0.5], 0.2), (0.3, 0.0), 101),
            Some([1.5, 0.0, 0.5])
        );
        assert_eq!(
            route.ahead(([1.3, 0.0, 0.5], 0.2), (0.3, 0.0), 101),
            Some([2.5, 1.0, 0.5])
        );
        // Below the step it is not there yet.
        assert_eq!(
            route.ahead(([2.4, 0.0, 0.5], 0.2), (0.3, 0.0), 101),
            Some([2.5, 1.0, 0.5])
        );
        assert_eq!(route.ahead(([2.4, 1.0, 0.5], 0.2), (0.3, 0.0), 101), None);
        assert!(route.complete);
    }

    #[test]
    fn who_went_on_a_little_is_not_reached() {
        let mut route = route(&[[8.5, 0.0, 0.5], [9.5, 0.0, 0.5]]);
        assert!(!route.has_led_to([9.5, 0.0, 0.5]), "it is on its way");
        route.next = 2;
        assert!(route.has_led_to([9.9, 0.0, 0.5]));
        assert!(!route.has_led_to([10.5, 0.0, 0.5]));
    }

    #[test]
    fn a_mob_that_leapt_does_not_go_back() {
        let places = [[1.5, 0.0, 0.5], [2.5, 0.0, 0.5], [3.5, 0.0, 0.5]];
        let ahead = |position| route(&places).ahead((position, 0.2), (0.3, 0.0), 101);
        assert_eq!(ahead([1.0, 0.0, 0.9]), Some(places[0]));
        assert_eq!(ahead([1.9, 0.0, 0.9]), Some(places[1]));
        assert_eq!(ahead([2.9, 0.0, 0.1]), Some(places[2]));
        // Above or below them it did not get past them, and nothing comes after the last.
        assert_eq!(ahead([2.9, 2.0, 0.1]), Some(places[0]));
        assert_eq!(ahead([3.9, 0.0, 0.5]), Some(places[2]));
    }

    #[test]
    fn who_does_not_get_to_a_place_in_time_gives_up() {
        // A cave spider, and a zombie: 60 ticks for a block, divided by the speed attribute.
        for (attribute, lost) in [(0.3, 150), (0.23, 195)] {
            let mut route = route(&[[1.5, 0.0, 0.5]]);
            let near = ([0.75, 0.0, 0.5], speed(attribute, 1.0));
            assert!(route.ahead(near, (0.3, 0.0), 100).is_some());
            assert!(route.ahead(near, (0.3, 0.0), 100 + lost).is_some());
            assert_eq!(route.ahead(near, (0.3, 0.0), 102 + lost), None);
            assert!(!route.complete, "it may look again");
        }
    }

    #[test]
    fn a_wide_mob_is_at_a_place_when_its_first_cell_is() {
        // As official spiders: the place is the middle of two cells, half a block further.
        let is_there = |z| {
            let mut route = route(&[[1.0, 0.0, 1.0]]);
            route.ahead(([0.9, 0.0, z], 0.2), (0.7, 0.5), 101).is_none()
        };
        assert!(is_there(1.19) && !is_there(1.21));
    }

    #[test]
    fn a_spider_runs_on_to_the_corner_until_it_is_near_enough() {
        let mut route = route(&[]);
        route.pace = 0.2;
        // Its goal is in the block from 9 to 10.
        let step = route.runs_on([12.0, 0.0, 4.0], 1.4).unwrap();
        let [x, z] = [-3.0, -4.0].map(|part| part / 5.0 * 0.2);
        assert!((step[0] - x).abs() < 1e-9 && (step[1] - z).abs() < 1e-9);
        assert!(route.runs_on([10.9, 0.0, 0.5], 1.4).is_some());
        assert_eq!(route.runs_on([10.7, 0.0, 0.5], 1.4), None);
        // It got there: it stays when it is pushed away.
        assert_eq!(route.runs_on([12.0, 0.0, 4.0], 1.4), None);
    }

    #[test]
    fn a_leap_ends_the_way() {
        let mut route = route(&[[1.5, 0.0, 0.5], [2.5, 0.0, 0.5]]);
        assert_eq!(route.runs_on([1.0, 0.0, 0.5], 1.4), None, "it has a way");
        route.pace = 0.2;
        route.ends_here();
        assert!(route.complete && route.runs_on([1.0, 0.0, 0.5], 1.4).is_some());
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
