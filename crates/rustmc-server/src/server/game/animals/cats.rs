//! Cats and ocelots: coats, taming and trust, sitting, following their owner,
//! creeping up to fish and running from players.
//!
//! Why: a cat that stays with its owner keeps creepers and phantoms away, and one
//! that lets everybody come near would be no stray.
//! Done: all of that, with the tags they are saved by.
//! What they hunt: `prowl`. Where they rest, and gifts: `nap`.
//! TODO: strays in swamp huts and villages, ocelots in jungles.
//!
//! Sources: cats and ocelots with a player who stood, walked, clicked and
//! teleported on the official 26.3 server (docs/provenance/cats.md).

use std::collections::BTreeMap;

use super::nap::Rest;
use super::species::Doing;
use super::{Animal, AnimalKind, dye_color_of};
use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::server::game::entity_files::Kept;
use crate::server::game::mobs::{CLOSE, Feared, away_from};
use crate::server::game::monsters::fullness_of_moon;
use crate::server::game::movement::room::Room;
use crate::server::game::reach::EYE_HEIGHT;
use crate::server::join::GameMode;
use crate::server::world::view::chunk_of;
use crate::storage::nbt::Tag;
use crate::vanilla::random::RandomSource;
use crate::world::inventory::OFF_HAND_SLOT;

/// The coats in the order of their registry.
const COATS: [&str; 11] = [
    "minecraft:all_black",
    "minecraft:black",
    "minecraft:british_shorthair",
    "minecraft:calico",
    "minecraft:jellie",
    "minecraft:persian",
    "minecraft:ragdoll",
    "minecraft:red",
    "minecraft:siamese",
    "minecraft:tabby",
    "minecraft:white",
];
/// The first coat needs a moon at least so full.
const FULL_MOON: f64 = 0.9;
/// The coat of a cat whose file names none, which clients take it for as well.
pub(super) const PLAIN_COAT: u8 = 1;
/// Its collar, unless somebody dyed it: red.
pub(super) const PLAIN_COLLAR: u8 = 14;

const COAT: &str = "variant";
const COLLAR: &str = "CollarColor";
const OWNER_TAG: &str = "Owner";
const SITTING: &str = "Sitting";
const TRUSTING: &str = "Trusting";
const STAYS_FOREVER: &str = "PersistenceRequired";

/// In one of so many cases a fish wins it over.
const TAMED_SELDOM: u32 = 3;
/// Entity Events: a cat was tamed or not, an ocelot trusts or not.
const EVENT_NOT_TAMED: u8 = 6;
const EVENT_TAMED: u8 = 7;
const EVENT_NO_TRUST: u8 = 40;
const EVENT_TRUST: u8 = 41;

/// From how far it follows its owner, how near it comes, and from how far it
/// teleports.
const FOLLOWS_FROM: f64 = 10.0;
const FOLLOWS_TO: f64 = 5.0;
const TELEPORTS_FROM: f64 = 12.0;
/// How far from its owner it lands at most and at least, and how often it tries
/// in a tick.
const LANDS_WITHIN: i32 = 3;
const LANDS_BEYOND: i32 = 2;
const LANDINGS: usize = 10;

/// From how far it smells a fish, and how near it creeps.
const SMELLS: f64 = 10.0;
const CREEPS_TO: f64 = 2.5;
/// Nearer than this a stray is frightened by somebody who takes a step or turns
/// more than this, for so many ticks.
const JUMPY_WITHIN: f64 = 6.0;
const STEP: f64 = 0.1;
const TURN: f32 = 5.0;
const FRIGHTENED: u32 = 100;
/// From how far strays are afraid of a player: to the sides, and up and down.
const SHY: [f64; 2] = [16.0, 3.0];

/// What only cats and ocelots have.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Cat {
    pub coat: u8,
    pub collar: u8,
    pub owner: Option<[u8; 16]>,
    /// Its owner told it to stay where it is.
    pub sits: bool,
    /// An ocelot that is not afraid of players any more.
    pub trusts: bool,
    /// Whether it creeps up to a fish now.
    pub creeps: bool,
    /// Whether it ever did, so that viewers must hear that it stands.
    pub crept: bool,
    /// Whether it ever rested, for the same reason.
    pub rested: bool,
    /// Whether it is on its way to its owner.
    follows: bool,
    /// Where it runs.
    flees_to: Option<[f64; 2]>,
    /// Where the person with the fish stood and looked, and for how many ticks it is
    /// too frightened to come.
    trusted: Option<([f64; 3], [f32; 2])>,
    frightened: u32,
    /// Its naps, and its nights beside its owner.
    pub rest: Rest,
    /// The animal it hunts, and ticks until it can bite.
    pub prey: Option<i32>,
    pub bites_in: u32,
}

/// A player as cats find them.
#[derive(Debug, Clone)]
pub(super) struct Person {
    uuid: [u8; 16],
    feet: [f64; 3],
    is_feared: bool,
    has_fish: bool,
    /// Where they look.
    look: [f32; 2],
    /// The foot of the bed they sleep in.
    bed: Option<(i32, i32, i32)>,
}

/// Where it goes and how.
type Goal = ([f64; 3], Doing);

/// What a cat does in a tick, if it is something only cats do.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Errand {
    goal: Option<Goal>,
    /// What it cannot take its eyes off.
    watches: Option<[f64; 3]>,
}

impl Errand {
    pub const STAYS: Self = Self {
        goal: None,
        watches: None,
    };

    /// Goes to a person or looks at them, if it is near enough already.
    pub fn to(feet: [f64; 3], does: Option<Doing>) -> Self {
        let [x, y, z] = feet;
        Self {
            goal: does.map(|does| (feet, does)),
            watches: Some([x, y + EYE_HEIGHT, z]),
        }
    }

    /// Goes somewhere and looks where it goes.
    pub fn along(goal: [f64; 3], does: Doing) -> Self {
        Self {
            goal: Some((goal, does)),
            watches: None,
        }
    }

    pub fn parts(self) -> (Option<Goal>, Option<[f64; 3]>) {
        (self.goal, self.watches)
    }
}

fn number(tags: &BTreeMap<String, Tag>, name: &str) -> Option<i32> {
    tags.get(name).and_then(Tag::as_i32)
}

fn uuid_of(tag: &Tag) -> Option<[u8; 16]> {
    let Tag::IntArray(parts) = tag else {
        return None;
    };
    let parts: [i32; 4] = parts.as_slice().try_into().ok()?;
    parts.map(i32::to_be_bytes).as_flattened().try_into().ok()
}

fn uuid_tag(uuid: [u8; 16]) -> Tag {
    let parts = uuid.as_chunks::<4>().0.iter();
    Tag::IntArray(parts.map(|part| i32::from_be_bytes(*part)).collect())
}

impl Cat {
    pub fn read(kind: AnimalKind, tags: &BTreeMap<String, Tag>) -> Option<Self> {
        if !kind.is_feline() {
            return None;
        }
        let coat = tags.get(COAT).and_then(Tag::as_str);
        let coat = coat.and_then(|name| COATS.iter().position(|coat| *coat == name));
        let collar = number(tags, COLLAR).and_then(|color| u8::try_from(color).ok());
        Some(Self {
            coat: coat.map_or(PLAIN_COAT, |coat| coat as u8),
            collar: collar.filter(|color| *color < 16).unwrap_or(PLAIN_COLLAR),
            owner: tags.get(OWNER_TAG).and_then(uuid_of),
            sits: number(tags, SITTING) == Some(1),
            trusts: number(tags, TRUSTING) == Some(1),
            ..Self::default()
        })
    }

    pub fn write(&self, kind: AnimalKind, tags: &mut BTreeMap<String, Tag>) {
        let mut set = |name: &str, tag| tags.insert(name.to_owned(), tag);
        if kind == AnimalKind::Ocelot {
            set(TRUSTING, Tag::Byte(i8::from(self.trusts)));
            return;
        }
        let coat = COATS[usize::from(self.coat)];
        set(COAT, Tag::String(coat.to_owned()));
        set(COLLAR, Tag::Byte(self.collar as i8));
        set(SITTING, Tag::Byte(i8::from(self.sits)));
        if let Some(owner) = self.owner {
            set(OWNER_TAG, uuid_tag(owner));
            set(STAYS_FOREVER, Tag::Byte(1));
        }
    }

    /// The coat of a new cat under a moon that is so full.
    fn any_coat(moon: f64, random: &mut RandomSource) -> u8 {
        let first = u32::from(moon < FULL_MOON);
        (first + random.next_int_bounded(COATS.len() as u32 - first)) as u8
    }

    /// Whether it comes to a person with a fish who is so far away.
    fn dares(&mut self, person: &Person, away: f64) -> bool {
        if self.frightened > 0 {
            return false;
        }
        if away >= JUMPY_WITHIN {
            self.trusted = Some((person.feet, person.look));
            return true;
        }
        let is_calm = self.trusted.is_some_and(|(feet, look)| {
            let turns = |axis: usize| (person.look[axis] - look[axis]).abs() % 360.0;
            let turned = |turn: f32| turn.min(360.0 - turn) > TURN;
            distance(feet, person.feet) <= STEP && !turned(turns(0)) && !turned(turns(1))
        });
        if !is_calm {
            (self.frightened, self.trusted) = (FRIGHTENED, None);
        }
        is_calm
    }

    /// Whether it runs from players.
    fn is_shy(&self) -> bool {
        self.owner.is_none() && !self.trusts
    }
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let square = |axis: usize| (a[axis] - b[axis]).powi(2);
    (square(0) + square(1) + square(2)).sqrt()
}

impl Game {
    /// Gives a new cat its coat.
    pub(super) fn dress_cat(&mut self, id: i32) {
        let moon = fullness_of_moon(self.day_time);
        if let Some(animal) = self.animals.get_mut(&id)
            && let Some(cat) = &mut animal.cat
        {
            cat.coat = Cat::any_coat(moon, &mut self.random);
        }
    }

    /// The players that cats care about; nobody if there are no cats.
    pub(super) fn cat_people(&self) -> Vec<Person> {
        if !self.animals.values().any(|animal| animal.cat.is_some()) {
            return Vec::new();
        }
        let players = self.players.values();
        players
            .filter(|player| !player.health.dead && player.game_mode != GameMode::Spectator)
            .map(|player| {
                let held = player.inventory.held_item();
                let mut hands = [held, player.inventory.get_slot(OFF_HAND_SLOT)].into_iter();
                Person {
                    uuid: player.profile.uuid,
                    feet: player.position,
                    look: [player.yaw, player.pitch],
                    bed: player
                        .asleep
                        .as_ref()
                        .and_then(|asleep| self.foot_of_sleeper(asleep)),
                    is_feared: player.game_mode != GameMode::Creative,
                    has_fish: hands.any(|item| {
                        item.is_some_and(|stack| AnimalKind::Cat.is_food(stack.item()))
                    }),
                }
            })
            .collect()
    }

    /// Lets the cats within `range` of `position` hiss. Returns whether there are any.
    pub(in crate::server::game) fn hiss(&mut self, position: [f64; 3], range: [f64; 2]) -> bool {
        let is_near = |at: [f64; 3]| {
            let [dx, dy, dz] = [0, 1, 2].map(|axis| (at[axis] - position[axis]).abs());
            dx <= range[0] && dz <= range[0] && dy <= range[1]
        };
        let cats = self.animals.values();
        let cats: Vec<_> = cats
            .filter(|cat| cat.kind == AnimalKind::Cat && cat.is_alive() && is_near(cat.position))
            .map(|cat| (cat.position, (cat.kind, cat.voice_type, cat.is_baby())))
            .collect();
        for (at, voice) in &cats {
            self.play_voice(*at, *voice, "hiss");
        }
        !cats.is_empty()
    }

    /// Where cats and ocelots are, which creepers and phantoms fear.
    pub(in crate::server::game) fn feared_cats(&self) -> Feared {
        let mut feared = Feared::default();
        let cats = self.animals.values();
        for cat in cats.filter(|animal| animal.cat.is_some() && animal.is_alive()) {
            feared.add(cat.position);
        }
        feared
    }

    /// What a cat does now that other animals do not; none if nothing.
    pub(super) fn cat_errand(&mut self, animal: &mut Animal, people: &[Person]) -> Option<Errand> {
        let mut cat = animal.cat.take()?;
        let before = (cat.creeps, cat.rest.look());
        let errand = self.errand_of(&mut cat, animal, people);
        animal.meta_dirty |= (cat.creeps, cat.rest.look()) != before;
        cat.rested |= cat.rest.is_there;
        cat.crept |= cat.creeps;
        animal.cat = Some(cat);
        errand
    }

    fn errand_of(
        &mut self,
        cat: &mut Cat,
        animal: &mut Animal,
        people: &[Person],
    ) -> Option<Errand> {
        cat.creeps = false;
        if cat.sits {
            cat.rest.end(0);
            return Some(Errand::STAYS);
        }
        cat.frightened = cat.frightened.saturating_sub(1);
        if cat.is_shy()
            && let Some((person, away)) = nearest(people, animal.position, |person| person.has_fish)
            && away <= SMELLS
            && cat.dares(person, away)
        {
            cat.creeps = true;
            cat.flees_to = None;
            let does = (away > CREEPS_TO).then_some(Doing::Creeps);
            return Some(Errand::to(person.feet, does));
        }
        if let Some(owner) = cat.owner {
            let Some(owner) = people.iter().find(|person| person.uuid == owner) else {
                return self.nap(cat, animal);
            };
            let errand = match owner.bed {
                Some(foot) => self.lie_beside(cat, animal, foot),
                None => self.follow(cat, animal, owner.feet),
            };
            if errand.is_none() {
                return self.nap(cat, animal);
            }
            if owner.bed.is_none() {
                cat.rest.interrupt();
            }
            return errand;
        }
        if cat.is_shy()
            && let Some(flight) = self.shy_away(cat, animal, people)
        {
            return Some(flight);
        }
        self.hunt_of(cat, animal)
    }

    /// Follows its owner, or lands beside them if they are too far away.
    fn follow(&mut self, cat: &mut Cat, animal: &mut Animal, owner: [f64; 3]) -> Option<Errand> {
        let away = distance(animal.position, owner);
        if away >= TELEPORTS_FROM {
            self.land_beside(animal, owner);
            cat.follows = false;
            return Some(Errand::STAYS);
        }
        cat.follows = away > FOLLOWS_FROM || cat.follows && away > FOLLOWS_TO;
        cat.follows.then(|| Errand::to(owner, Some(Doing::Walks)))
    }

    /// Teleports it to a free place on the ground near its owner.
    fn land_beside(&mut self, animal: &mut Animal, owner: [f64; 3]) {
        let [x, y, z] = owner.map(|part| part.floor() as i32);
        let (half_width, height) = animal.bounds();
        for _ in 0..LANDINGS {
            let mut by =
                |most: i32| self.random.next_int_bounded(2 * most as u32 + 1) as i32 - most;
            let [dx, dy, dz] = [by(LANDS_WITHIN), by(1), by(LANDS_WITHIN)];
            if dx.abs().max(dz.abs()) < LANDS_BEYOND {
                continue;
            }
            let [x, y, z] = [x + dx, y + dy, z + dz];
            let place = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
            if !self.store.is_loaded(chunk_of(place[0], place[2]))
                || !self.is_solid_support(x, y - 1, z)
                || self.is_leaves((x, y - 1, z))
                || self.fluid_at((x, y, z)).is_some()
                || self.has_block_in(&Room::of_body(place, half_width, height))
            {
                continue;
            }
            // The tick loop tells the files that it left its chunk.
            animal.position = place;
            animal.velocity = [0.0; 3];
            animal.route = None;
            animal.wander_target = None;
            animal.mind.jolted = true;
            animal.exposure.forget_fall();
            return;
        }
    }

    fn is_leaves(&self, (x, y, z): (i32, i32, i32)) -> bool {
        let state = self.store.block(x, y, z);
        state
            .and_then(|state| self.source.tables.state_name(state))
            .map(|name| name.split('[').next().unwrap_or(name))
            .is_some_and(|name| self.block_tags.contains("minecraft:leaves", name))
    }

    /// Runs from the nearest player, until it is where it wanted to be.
    fn shy_away(&mut self, cat: &mut Cat, animal: &Animal, people: &[Person]) -> Option<Errand> {
        let is_there = |[x, z]: [f64; 2]| {
            (x - animal.position[0]).hypot(z - animal.position[2]) < super::REACHED
        };
        let feared = nearest(people, animal.position, |person| person.is_feared);
        if cat.flees_to.is_none_or(is_there) {
            let near = feared.filter(|(person, _)| {
                let [dx, dy, dz] =
                    [0, 1, 2].map(|axis| (person.feet[axis] - animal.position[axis]).abs());
                dx <= SHY[0] && dz <= SHY[0] && dy <= SHY[1]
            });
            cat.flees_to = near
                .and_then(|(person, _)| away_from(animal.position, person.feet, &mut self.random));
        }
        let [x, z] = cat.flees_to?;
        let is_close = feared.is_some_and(|(_, away)| away < CLOSE);
        let does = if is_close { Doing::Bolts } else { Doing::Shies };
        Some(Errand::along([x, animal.position[1], z], does))
    }

    /// A click on a cat with `item` in the hand. Returns whether that was all.
    pub(super) fn use_on_cat(
        &mut self,
        id: ConnectionId,
        (slot, item): (u8, Option<&str>),
        entity_id: i32,
    ) -> bool {
        let Some(player) = self.players.get(&id) else {
            return false;
        };
        let (uuid, survival) = (player.profile.uuid, player.game_mode == GameMode::Survival);
        let Some(animal) = self.animals.get_mut(&entity_id) else {
            return false;
        };
        let (kind, chunk, position) = (animal.kind, animal.chunk(), animal.position);
        let is_hurt = animal.health < kind.max_health();
        let (young, voice) = (animal.is_baby(), animal.voice_type);
        let Some(cat) = &mut animal.cat else {
            return false;
        };
        let is_fish = item.is_some_and(|item| kind.is_food(item));
        let is_owner = cat.owner == Some(uuid);
        // What they see of it, if it eats.
        let mut event = None;
        let mut eats = false;
        if kind == AnimalKind::Ocelot {
            if cat.trusts || !is_fish || !cat.creeps {
                return false;
            }
            eats = true;
            cat.trusts = self.random.next_int_bounded(TAMED_SELDOM) == 0;
            event = Some(if cat.trusts {
                EVENT_TRUST
            } else {
                EVENT_NO_TRUST
            });
        } else if cat.owner.is_none() {
            if !is_fish {
                return false;
            }
            eats = true;
            if self.random.next_int_bounded(TAMED_SELDOM) == 0 {
                (cat.owner, cat.sits, cat.creeps) = (Some(uuid), true, false);
                event = Some(EVENT_TAMED);
            } else {
                event = Some(EVENT_NOT_TAMED);
            }
        } else if is_owner && let Some(color) = item.and_then(dye_color_of) {
            if cat.collar == color {
                return true;
            }
            cat.collar = color;
            if survival {
                self.consume_player_slot(id, slot);
            }
        } else if is_fish && is_hurt {
            eats = true;
            let food = item.and_then(|item| self.items.food(item));
            let more = food.map_or(0.0, |food| food.nutrition as f32);
            animal.health = (animal.health + more).min(kind.max_health());
        } else if is_fish || !is_owner {
            // It may fall in love.
            return false;
        } else if slot != OFF_HAND_SLOT {
            cat.sits = !cat.sits;
            cat.follows = false;
            animal.wander_target = None;
            animal.route = None;
        } else {
            return true;
        }
        if let Some(animal) = self.animals.get_mut(&entity_id) {
            animal.meta_dirty = true;
        }
        self.entity_work.note(entity_id, chunk);
        if eats {
            if survival {
                self.consume_player_slot(id, slot);
            }
            // Ocelots eat in silence.
            if kind == AnimalKind::Cat {
                self.play_voice(position, (kind, voice, young), "eat");
            }
        }
        if let Some(event) = event {
            self.broadcast_animal_event(entity_id, event);
        }
        true
    }

    /// The coat, collar and owner of a kitten: each from one of its parents.
    pub(super) fn inherit(&mut self, kitten: i32, parents: [i32; 2]) {
        let parents = parents.map(|id| self.animals.get(&id).and_then(|cat| cat.cat.clone()));
        let [Some(one), Some(other)] = parents else {
            return;
        };
        let mut either = |a: u8, b: u8| if self.random.next_bool() { a } else { b };
        let coat = either(one.coat, other.coat);
        let collar = either(one.collar, other.collar);
        if let Some(animal) = self.animals.get_mut(&kitten)
            && let Some(cat) = &mut animal.cat
        {
            cat.coat = coat;
            if one.owner.is_some() {
                (cat.owner, cat.collar) = (one.owner, collar);
            }
            animal.meta_dirty = true;
        }
    }
}

/// The nearest of `people` that `counts`, and how far away they are.
fn nearest(
    people: &[Person],
    position: [f64; 3],
    counts: impl Fn(&Person) -> bool,
) -> Option<(&Person, f64)> {
    let people = people.iter().filter(|person| counts(person));
    people
        .map(|person| (person, distance(person.feet, position)))
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
}

#[cfg(test)]
mod tests;
