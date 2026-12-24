//! Tame cats that rest: on chests, lit furnaces and beds by themselves, and beside
//! their owner at night, with a gift in the morning.
//!
//! Why: a cat that does nothing but follow is a dog.
//! Done: finding a place, staying there for a while, lying down on the bed of an
//! owner who sleeps, and gifts.
//! TODO: whether an open chest keeps them away.
//!
//! Sources: cats beside chests, furnaces and beds for an hour, and 56 nights in a bed
//! on the official 26.3 server (docs/provenance/cats.md);
//! `loot_table/gameplay/cat_morning_gift.json` of its data.

use super::cats::Cat;
use super::pets::Errand;
use super::species::Doing;
use super::{Animal, AnimalKind};
use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::vanilla::random::RandomSource;

type Pos = (i32, i32, i32);

/// Ticks between two searches, and how far one goes to the sides and up and down.
const SEARCH_EVERY: u32 = 40;
const SEARCH: i32 = 8;
const SEARCH_UP: i32 = 1;
/// How long a nap takes, how much longer it may, and the pause after it.
const NAP: u32 = 1_200;
const NAP_MORE: u32 = 1_200;
const PAUSE: u32 = 330;
const PAUSE_MORE: u32 = 80;
/// Ticks after which it gives up a place that it does not get to.
const PATIENCE: u32 = 200;
/// How near the middle of a block it has to come, how far others may push it from
/// there, and how high it is above the bottom.
const ARRIVES: f64 = 0.35;
const STAYS_ON: f64 = 0.8;
const HIGH: f64 = 0.4;

/// How near the bed of its owner a cat has to be to come, and to bring something.
const COMES_FROM: f64 = 10.0;
/// Ticks beside its owner after which it lies down.
const LIES_AFTER: u32 = 16;
/// Ticks between two purrs beside its owner, how loud they are at least, and how much
/// louder they may be.
const PURRS_EVERY: u32 = 5;
pub(super) const PURR: f32 = 0.3;
pub(super) const PURR_MORE: f32 = 0.6;
/// In how many of ten mornings it brings something.
const GIFTS_IN_TEN: u32 = 7;
/// What it brings, and how often of all.
const GIFTS: [(&str, u32); 7] = [
    ("minecraft:rabbit_hide", 10),
    ("minecraft:rabbit_foot", 10),
    ("minecraft:chicken", 10),
    ("minecraft:feather", 10),
    ("minecraft:rotten_flesh", 10),
    ("minecraft:string", 10),
    ("minecraft:phantom_membrane", 2),
];

/// How a cat rests or wants to.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Rest {
    /// The block of a nap, and ticks until it ends or is given up.
    place: Option<Pos>,
    left: u32,
    /// Ticks until it looks for a place again.
    looks_in: u32,
    /// Whether it is on the block.
    pub is_there: bool,
    /// Ticks beside its sleeping owner.
    beside: u32,
}

impl Default for Rest {
    fn default() -> Self {
        Self {
            place: None,
            left: 0,
            looks_in: SEARCH_EVERY,
            is_there: false,
            beside: 0,
        }
    }
}

impl Rest {
    /// Gets up, and looks for no other place for a while.
    pub fn end(&mut self, pause: u32) {
        *self = Self {
            looks_in: pause,
            ..Self::default()
        };
    }

    /// Leaves a nap for something else.
    pub fn interrupt(&mut self) {
        if self.place.is_some() {
            self.end(PAUSE);
        }
    }

    /// Whether it lies beside its owner, and whether it is about to.
    pub fn lies(&self) -> bool {
        self.beside > LIES_AFTER
    }

    pub fn settles(&self) -> bool {
        self.beside > 0 && !self.lies()
    }

    /// What those who see it see of that.
    pub fn look(&self) -> (bool, bool, bool) {
        (self.is_there, self.lies(), self.settles())
    }
}

/// Whether a body at `position` is on the block at `place`, if it `was` there or not.
fn is_on(position: [f64; 3], (x, y, z): Pos, was: bool) -> bool {
    let most = if was { STAYS_ON } else { ARRIVES };
    let near = |at: f64, block: i32| (at - f64::from(block) - 0.5).abs() < most;
    let up = position[1] - f64::from(y);
    near(position[0], x) && near(position[2], z) && (HIGH..1.5).contains(&up)
}

fn any_gift(random: &mut RandomSource) -> &'static str {
    let all = GIFTS.iter().map(|(_, weight)| weight).sum();
    let mut left = random.next_int_bounded(all);
    for (item, weight) in GIFTS {
        if left < weight {
            return item;
        }
        left -= weight;
    }
    GIFTS[0].0
}

impl Game {
    /// Goes to the bed whose foot is at `foot` and lies down there.
    pub(super) fn lie_beside(
        &mut self,
        cat: &mut Cat,
        animal: &Animal,
        foot: Pos,
    ) -> Option<Errand> {
        let goal = above(foot);
        let away = (goal[0] - animal.position[0]).hypot(goal[2] - animal.position[2]);
        if away > COMES_FROM {
            return None;
        }
        cat.rest.place = None;
        cat.rest.is_there = is_on(animal.position, foot, cat.rest.is_there);
        if cat.rest.is_there {
            cat.rest.beside = cat.rest.beside.saturating_add(1);
            if cat.rest.beside.is_multiple_of(PURRS_EVERY) {
                let voice = (animal.kind, animal.voice_type, animal.is_baby());
                self.play_voice(animal.position, voice, "purr");
            }
            return Some(Errand::STAYS);
        }
        cat.rest.beside = 0;
        Some(Errand::along(goal, Doing::Walks))
    }

    /// Goes to a place for a nap, or stays there.
    pub(super) fn nap(&mut self, cat: &mut Cat, animal: &Animal) -> Option<Errand> {
        let rest = &mut cat.rest;
        rest.beside = 0;
        if animal.in_love_ticks > 0 {
            rest.interrupt();
            return None;
        }
        let Some(place) = rest.place else {
            rest.is_there = false;
            rest.looks_in = rest.looks_in.saturating_sub(1);
            if rest.looks_in > 0 || !animal.on_ground {
                return None;
            }
            rest.looks_in = SEARCH_EVERY;
            rest.place = self.place_for_nap(animal.position);
            rest.left = PATIENCE;
            return None;
        };
        rest.left = rest.left.saturating_sub(1);
        if rest.left == 0 || !self.is_good_for_nap(place) {
            let pause = PAUSE + self.random.next_int_bounded(PAUSE_MORE);
            rest.end(pause);
            return None;
        }
        if !is_on(animal.position, place, rest.is_there) {
            rest.is_there = false;
            return Some(Errand::along(above(place), Doing::Shies));
        }
        if !rest.is_there {
            rest.is_there = true;
            rest.left = NAP + self.random.next_int_bounded(NAP_MORE);
        }
        Some(Errand::STAYS)
    }

    /// The nearest chest, lit furnace or bed with nothing on it.
    fn place_for_nap(&self, position: [f64; 3]) -> Option<Pos> {
        let [x, y, z] = position.map(|part| part.floor() as i32);
        let away = |(at, _, to): &Pos| (at - x).pow(2) + (to - z).pow(2);
        (-SEARCH_UP..=SEARCH_UP)
            .flat_map(|dy| (-SEARCH..=SEARCH).map(move |dx| (dx, dy)))
            .flat_map(|(dx, dy)| (-SEARCH..=SEARCH).map(move |dz| (x + dx, y + dy, z + dz)))
            .filter(|place| self.is_good_for_nap(*place))
            .min_by_key(away)
    }

    fn is_good_for_nap(&self, (x, y, z): Pos) -> bool {
        let Some(state) = self.store.block(x, y, z) else {
            return false;
        };
        let Some(state) = self.source.tables.state_name(state) else {
            return false;
        };
        let (name, properties) = state.split_once('[').unwrap_or((state, ""));
        self.block_tags.contains("minecraft:cats_can_sit_on", name)
            && !properties.contains("lit=false")
            && self.is_nothing((x, y + 1, z))
    }

    fn is_nothing(&self, (x, y, z): Pos) -> bool {
        use crate::chunk_adapter::StateKind;
        let state = self.store.block(x, y, z);
        state.is_some_and(|state| self.source.tables.kind(state) == Some(StateKind::Air))
    }

    /// Lets the cats that lie beside a player who slept through the night bring
    /// something.
    pub(in crate::server::game) fn bring_gifts(&mut self, id: ConnectionId) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let owner = player.profile.uuid;
        let cats = self.animals.values().filter(|animal| {
            let is_theirs = |cat: &Cat| cat.pet.owner == Some(owner) && cat.rest.beside > 0;
            animal.kind == AnimalKind::Cat && animal.cat.as_ref().is_some_and(is_theirs)
        });
        for position in cats.map(|cat| cat.position).collect::<Vec<_>>() {
            if self.random.next_int_bounded(10) < GIFTS_IN_TEN {
                let gift = any_gift(&mut self.random);
                self.drop_item_stack(gift, 1, position);
            }
        }
    }
}

/// Where a mob stands on the block at `place`.
fn above((x, y, z): Pos) -> [f64; 3] {
    [f64::from(x) + 0.5, f64::from(y) + 1.0, f64::from(z) + 0.5]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_membrane_is_the_rarest_gift() {
        let mut random = RandomSource::from_world_seed(8);
        let mut counts = [0; GIFTS.len()];
        for _ in 0..6_200 {
            let gift = any_gift(&mut random);
            let which = GIFTS.iter().position(|(item, _)| *item == gift);
            counts[which.expect("a gift")] += 1;
        }
        assert!(counts[..6].iter().all(|count| (850..1_150).contains(count)));
        assert!((140..260).contains(&counts[6]), "{counts:?}");
    }

    #[test]
    fn a_cat_is_on_a_chest_and_not_beside_it() {
        assert!(is_on([4.5, 70.875, 8.4], (4, 70, 8), false));
        assert!(is_on([4.5, 70.56, 8.4], (4, 70, 8), false));
        assert!(!is_on([4.5, 70.0, 8.4], (4, 70, 8), true));
        // One that is pushed a little stays, but does not arrive there.
        assert!(is_on([5.2, 70.875, 8.4], (4, 70, 8), true));
        assert!(!is_on([5.2, 70.875, 8.4], (4, 70, 8), false));
    }
}
