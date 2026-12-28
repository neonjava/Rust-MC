//! Rabbits: hops, whom they run from, coats by biome, and the carrots they steal.
//!
//! Why: a rabbit that walked like a pig could be caught by hand, and a garden without a
//! fence should lose its carrots.
//! Done: hops at three paces, flight from players, wolves and monsters, carrots, coats
//! of new and young ones, their files.
//! TODO: the killer rabbit, which only commands make: it keeps its look and bites nobody.
//!
//! Sources: rabbits followed tick by tick on the official 26.3 server
//! (docs/provenance/rabbits.md); `tags/worldgen/biome/spawns_white_rabbits.json` and
//! `spawns_gold_rabbits.json`.

use std::collections::BTreeMap;

use super::pets::{Errand, Person, distance, nearest, number};
use super::species::Doing;
use super::{Animal, AnimalKind, yaw_along};
use crate::server::game::Game;
use crate::server::game::game_rules::GameRule;
use crate::server::game::mobs::{Feared, PACE, away_from};
use crate::server::game::stride::{GLIDE, GRIP};
use crate::storage::nbt::Tag;
use crate::vanilla::random::RandomSource;

const COAT: &str = "RabbitType";
const SATED: &str = "MoreCarrotTicks";
/// The coats there are: brown, white, black, black and white, gold, salt and pepper,
/// and the killer.
const COATS: i32 = 6;
const KILLER: i32 = 99;
/// In one of so many cases a young one has a coat of the biome, not of a parent.
const OWN_COAT_SELDOM: u32 = 20;

/// How fast it leaves the ground, on a stroll and in all other cases.
const LOW_HOP: f64 = 0.2832;
const HOP: f64 = 0.3832;
/// What a hop adds to the push of its feet, in blocks a tick.
const SPRING: f64 = 0.0555;
/// What it adds to its speed in the air for each part of its speed attribute.
const IN_AIR: f64 = 0.02;
/// Slower than this it is on a stroll, and faster than that it runs for its life.
const STROLL: f64 = 0.1;
const FLIGHT: f64 = 0.5;
/// Ticks it sits after the one it landed in, in flight and otherwise.
const SHORT_REST: u32 = 3;
const REST: u32 = 10;
/// Ticks a new one sits, from the first in which it stands.
const FIRST_REST: u32 = 11;
/// Entity Event: it hops.
const EVENT_HOPS: u8 = 1;

/// From how far it runs from players, wolves and monsters.
const FEARS_PLAYERS: f64 = 8.0;
const FEARS_WOLVES: [f64; 2] = [10.0, 3.0];
const FEARS_MONSTERS: [f64; 2] = [4.0, 3.0];
/// Within this somebody with a carrot is no danger.
const TRUSTS: f64 = 10.0;

/// How far it looks for carrots, how often, and how near to the middle of the carrots its
/// feet have to be to eat.
const SEARCH: i32 = 8;
const LOOKS_EVERY: u32 = 200;
const LOOKS_MORE: u32 = 200;
const EATS_WITHIN: f64 = 1.0;
/// Ticks until it wants another one, and until it gives up on one it does not get.
const FULL: u32 = 40;
const GIVES_UP: u32 = 1_200;
/// Ripe carrots, and what is left when a rabbit ate.
const RIPE: &str = "minecraft:carrots[age=7]";
const BITTEN: &str = "minecraft:carrots[age=6]";

type Pos = (i32, i32, i32);

/// What only rabbits have.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Rabbit {
    pub coat: i32,
    /// Ticks until it may hop again, since it landed.
    rests: Option<u32>,
    /// Whether it has not stood anywhere yet.
    is_new: bool,
    pub(super) flees_to: Option<[f64; 2]>,
    /// Ticks until it wants a carrot, the one it goes for, and until when.
    sated: u32,
    carrot: Option<(Pos, u32)>,
    /// Ticks until it looks for one, once that is known.
    looks_in: Option<u32>,
}

/// Whom rabbits run from, besides players; foxes only fear the wolves.
#[derive(Debug, Default)]
pub(super) struct Dangers {
    pub wolves: Feared,
    monsters: Feared,
}

/// The coat of a rabbit that appears in `biome`.
fn coat_of(biome: &str, random: &mut RandomSource) -> i32 {
    let chance = random.next_int_bounded(100);
    match biome.trim_start_matches("minecraft:") {
        "snowy_plains" | "ice_spikes" | "frozen_ocean" | "snowy_taiga" | "frozen_river"
        | "snowy_beach" | "frozen_peaks" | "jagged_peaks" | "snowy_slopes" | "grove" => {
            if chance < 80 { 1 } else { 3 }
        }
        "desert" => 4,
        _ if chance < 50 => 0,
        _ if chance < 90 => 5,
        _ => 2,
    }
}

/// The middle of the block at a place, `up` from its bottom.
fn above_middle((x, y, z): Pos, up: f64) -> [f64; 3] {
    [f64::from(x) + 0.5, f64::from(y) + up, f64::from(z) + 0.5]
}

/// Where a rabbit at `position` goes for the carrots at a place: to the middle of the
/// nearest block beside them. Nowhere if it is in such a block: there it stays, though
/// that is often too far away to eat, as on the official server.
fn beside(at: Pos, position: [f64; 3]) -> Option<[f64; 3]> {
    let [x, _, z] = position.map(|part| part.floor() as i32);
    if (at.0 - x).abs() + (at.2 - z).abs() <= 1 {
        return None;
    }
    let sides = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    let sides = sides.map(|(dx, dz)| above_middle((at.0 + dx, at.1, at.2 + dz), 0.0));
    let away = |side: &[f64; 3]| distance(*side, position);
    sides.into_iter().min_by(|a, b| away(a).total_cmp(&away(b)))
}

/// Whether somebody near a rabbit at `position` holds what it eats.
fn is_tempted(people: &[Person], position: [f64; 3]) -> bool {
    let with_carrot = nearest(people, position, |person| person.has_carrot);
    with_carrot.is_some_and(|(_, away)| away <= TRUSTS)
}

impl Rabbit {
    pub fn read(kind: AnimalKind, tags: &BTreeMap<String, Tag>) -> Option<Self> {
        let coat = number(tags, COAT).filter(|coat| (0..COATS).contains(coat) || *coat == KILLER);
        let sated = number(tags, SATED).and_then(|ticks| u32::try_from(ticks).ok());
        (kind == AnimalKind::Rabbit).then(|| Self {
            coat: coat.unwrap_or(0),
            sated: sated.unwrap_or(0).min(FULL),
            // It comes to rest first, whatever it sees.
            rests: Some(FIRST_REST),
            is_new: true,
            ..Self::default()
        })
    }

    pub fn write(&self, tags: &mut BTreeMap<String, Tag>) {
        tags.insert(COAT.to_owned(), Tag::Int(self.coat));
        tags.insert(SATED.to_owned(), Tag::Int(self.sated as i32));
    }

    /// Whether it stands between two hops, also if it wants to go somewhere: then its body
    /// turns, but its head does not follow.
    pub fn sits(&self) -> bool {
        self.rests.is_some_and(|left| left > 0)
    }

    /// Whether it is on its way away from somebody.
    pub fn runs(&self) -> bool {
        self.flees_to.is_some()
    }

    /// The way it pushes itself when it wants to go along `way`, and how fast it leaves
    /// the ground if it hops now.
    fn hop(&mut self, on_ground: bool, way: [f64; 2]) -> ([f64; 2], Option<f64>) {
        let pace = way[0].hypot(way[1]);
        let is_still = pace < f64::EPSILON;
        let along = |push: f64| way.map(|part| part / pace * push);
        if !on_ground {
            if !self.is_new {
                self.rests = None;
            }
            let push = IN_AIR * (pace / PACE).sqrt() / GLIDE;
            return (if is_still { [0.0; 2] } else { along(push) }, None);
        }
        self.is_new = false;
        // It makes up its mind when it lands.
        let rest = if pace > FLIGHT { SHORT_REST } else { REST };
        let left = self.rests.get_or_insert(rest);
        if is_still || *left > 0 {
            *left = left.saturating_sub(1);
            return ([0.0; 2], None);
        }
        self.rests = None;
        let up = if pace < STROLL { LOW_HOP } else { HOP };
        (along(pace + SPRING / GRIP), Some(up))
    }
}

impl Game {
    /// Gives a new rabbit a coat that suits the biome it is in.
    pub(super) fn dress_rabbit(&mut self, id: i32) {
        let Some(position) = self.animals.get(&id).map(|animal| animal.position) else {
            return;
        };
        let biome = self.biome_name(position).to_owned();
        let rabbit = self.animals.get_mut(&id);
        if let Some(rabbit) = rabbit.and_then(|animal| animal.rabbit.as_mut()) {
            rabbit.coat = coat_of(&biome, &mut self.random);
        }
    }

    /// Gives a young rabbit the coat of a parent, in most cases.
    pub(super) fn inherit_from_rabbits(&mut self, young: i32, parents: [i32; 2]) {
        if self.random.next_int_bounded(OWN_COAT_SELDOM) == 0 {
            return;
        }
        let parent = parents[usize::from(self.random.next_bool())];
        self.take_coat_of(parent, young);
    }

    /// Gives the rabbit `id` the coat of the rabbit `other`: those that come together
    /// look the same.
    pub(in crate::server::game) fn take_coat_of(&mut self, other: i32, id: i32) {
        let coat = self
            .animals
            .get(&other)
            .and_then(|one| Some(one.rabbit.as_ref()?.coat));
        let Some((animal, coat)) = self.animals.get_mut(&id).zip(coat) else {
            return;
        };
        if let Some(rabbit) = &mut animal.rabbit {
            rabbit.coat = coat;
            animal.meta_dirty = true;
        }
    }

    /// Where those are that rabbits and foxes run from, if there are any of these.
    pub(super) fn dangers(&self) -> Dangers {
        let mut dangers = Dangers::default();
        let any = |minds: fn(&Animal) -> bool| self.animals.values().any(minds);
        let has_rabbits = any(|animal| animal.rabbit.is_some());
        if has_rabbits || any(|animal| animal.fox.is_some()) {
            dangers.wolves = self.feared_wolves();
        }
        if !has_rabbits {
            return dangers;
        }
        for mob in self.monsters.values().filter(|mob| mob.is_alive()) {
            dangers.monsters.add(mob.position);
        }
        dangers
    }

    /// What a rabbit does now that other animals do not; none if nothing.
    pub(super) fn rabbit_errand(
        &mut self,
        animal: &mut Animal,
        people: &[Person],
        dangers: &Dangers,
    ) -> Option<Errand> {
        let mut rabbit = animal.rabbit.take()?;
        rabbit.sated = rabbit.sated.saturating_sub(1);
        let errand = self
            .run_away(&mut rabbit, animal, people, dangers)
            .or_else(|| self.steal_carrot(&mut rabbit, animal, people));
        animal.rabbit = Some(rabbit);
        errand
    }

    /// Runs from whoever is too near, until it is where it wanted to be.
    fn run_away(
        &mut self,
        rabbit: &mut Rabbit,
        animal: &Animal,
        people: &[Person],
        dangers: &Dangers,
    ) -> Option<Errand> {
        if rabbit.is_new {
            // It first has to stand.
            return None;
        }
        let here = animal.position;
        let is_there = |[x, z]: [f64; 2]| (x - here[0]).hypot(z - here[2]) < super::REACHED;
        if rabbit.flees_to.is_none_or(is_there) {
            let is_tempted = is_tempted(people, here);
            let player = nearest(people, here, |person| {
                person.is_feared && !person.has_carrot
            })
            .filter(|(_, away)| *away <= FEARS_PLAYERS && !is_tempted)
            .map(|(person, _)| person.feet);
            let feared = player
                .or_else(|| dangers.wolves.nearest(here, FEARS_WOLVES))
                .or_else(|| dangers.monsters.nearest(here, FEARS_MONSTERS));
            rabbit.flees_to = feared.and_then(|feared| away_from(here, feared, &mut self.random));
        }
        let [x, z] = rabbit.flees_to?;
        Some(Errand::along([x, here[1], z], Doing::Flees))
    }

    /// Goes to a ripe carrot now and then and eats from it.
    fn steal_carrot(
        &mut self,
        rabbit: &mut Rabbit,
        animal: &Animal,
        people: &[Person],
    ) -> Option<Errand> {
        let is_busy = animal.in_love_ticks > 0 || is_tempted(people, animal.position);
        if is_busy || !self.game_rules.is_on(GameRule::MobGriefing) {
            return None;
        }
        if rabbit.carrot.is_none() {
            let next = LOOKS_EVERY + self.random.next_int_bounded(LOOKS_MORE);
            let left = rabbit
                .looks_in
                .map_or(next, |ticks| ticks.saturating_sub(1));
            rabbit.looks_in = Some(left);
            if left > 0 || rabbit.sated > 0 {
                return None;
            }
            rabbit.looks_in = Some(next);
            rabbit.carrot = self
                .ripe_carrot_near(animal.position)
                .map(|at| (at, GIVES_UP));
        }
        let (at, left) = rabbit.carrot?;
        let bitten = self.bitten_carrot(at);
        rabbit.carrot = (left > 0 && bitten.is_some()).then(|| (at, left - 1));
        let (state, bitten) = bitten?;
        if distance(animal.position, above_middle(at, 0.5)) > EATS_WITHIN {
            let place = beside(at, animal.position);
            return Some(place.map_or(Errand::STAYS, |to| Errand::along(to, Doing::Walks)));
        }
        rabbit.carrot = None;
        rabbit.sated = FULL;
        if self.set_block(at, bitten) {
            self.show_breaking((at, state), None);
        }
        None
    }

    /// The nearest carrots around `position` that are ripe.
    fn ripe_carrot_near(&self, position: [f64; 3]) -> Option<Pos> {
        let [x, y, z] = position.map(|part| part.floor() as i32);
        (-1..=1)
            .flat_map(|dy| (-SEARCH..=SEARCH).map(move |dx| (dx, dy)))
            .flat_map(|(dx, dy)| (-SEARCH..=SEARCH).map(move |dz| (x + dx, y + dy, z + dz)))
            .filter(|at| self.bitten_carrot(*at).is_some())
            .min_by_key(|(at, _, to)| (at - x).pow(2) + (to - z).pow(2))
    }

    /// The state of ripe carrots at a place, and what is left when a rabbit ate.
    fn bitten_carrot(&self, (x, y, z): Pos) -> Option<(u32, u32)> {
        let state = self.store.block(x, y, z)?;
        let tables = &self.source.tables;
        if tables.state_name(state)? != RIPE {
            return None;
        }
        Some((state, tables.state(BITTEN).ok()?.id))
    }

    /// Moves a rabbit that wants to go along `way` by one tick.
    pub(super) fn hop_along(&mut self, animal: &mut Animal, way: [f64; 2]) {
        let is_wet = self.is_fluid_at(animal.position);
        let is_knocked = animal.protection.is_knocked();
        let Some(rabbit) = animal.rabbit.as_mut().filter(|_| !is_wet && !is_knocked) else {
            self.step_animal_physics(animal, way);
            return;
        };
        if rabbit.is_new && animal.on_ground && way == [0.0; 2] {
            // A new one that goes nowhere points at the middle of the world.
            let [x, _, z] = animal.position;
            animal.yaw = yaw_along([-x, -z]).unwrap_or(animal.yaw);
        }
        let (push, up) = rabbit.hop(animal.on_ground, way);
        if let Some(up) = up {
            animal.velocity[1] = up * self.jumps_from(animal.position, animal.bounds().0);
            animal.mind.jolted = true;
            self.broadcast_animal_event(animal.entity_id, EVENT_HOPS);
            let high = ((self.random.next_float() - self.random.next_float()) * 0.2 + 1.0) * 0.8;
            self.play_animal_sound(animal.position, "minecraft:entity.rabbit.jump", 1.0, high);
        }
        self.step_animal_physics(animal, push);
    }
}

#[cfg(test)]
mod tests;
