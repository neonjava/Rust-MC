//! What tame cats and wolves have in common: an owner, sitting, a collar, and the way
//! to their owner.
//!
//! Why: a pet that is left behind is lost, whatever its kind.
//! Done: following and teleporting, the tags they are saved by, and the players around
//! them.
//! TODO: parrots, which sit on shoulders.
//!
//! Sources: cats and wolves whose owner went away on the official 26.3 server
//! (docs/provenance/cats.md, docs/provenance/wolves.md).

use std::collections::BTreeMap;

use super::species::Doing;
use super::wolves::is_treat;
use super::{Animal, AnimalKind};
use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::server::game::movement::room::Room;
use crate::server::game::paths::Aim;
use crate::server::game::reach::EYE_HEIGHT;
use crate::server::join::GameMode;
use crate::server::world::view::chunk_of;
use crate::storage::nbt::Tag;
use crate::world::inventory::OFF_HAND_SLOT;

/// Its collar, unless somebody dyed it: red.
pub(super) const PLAIN_COLLAR: u8 = 14;

pub(super) const COLLAR: &str = "CollarColor";
pub(super) const OWNER: &str = "Owner";
pub(super) const SITTING: &str = "Sitting";

/// From how far it follows its owner, and from how far it teleports.
const FOLLOWS_FROM: f64 = 10.0;
const TELEPORTS_FROM: f64 = 12.0;
/// How far from its owner it lands at most and at least, and how often it tries
/// in a tick.
const LANDS_WITHIN: i32 = 3;
const LANDS_BEYOND: i32 = 2;
const LANDINGS: usize = 10;

/// What makes an animal a pet.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Pet {
    pub owner: Option<[u8; 16]>,
    pub collar: u8,
    /// Its owner told it to stay where it is.
    pub sits: bool,
    /// Whether it is on its way to its owner.
    pub follows: bool,
}

impl Default for Pet {
    fn default() -> Self {
        Self {
            owner: None,
            collar: PLAIN_COLLAR,
            sits: false,
            follows: false,
        }
    }
}

impl Pet {
    pub fn read(tags: &BTreeMap<String, Tag>) -> Self {
        let collar = number(tags, COLLAR).and_then(|color| u8::try_from(color).ok());
        Self {
            owner: tags.get(OWNER).and_then(uuid_of),
            collar: collar.filter(|color| *color < 16).unwrap_or(PLAIN_COLLAR),
            sits: number(tags, SITTING) == Some(1),
            follows: false,
        }
    }

    pub fn write(&self, tags: &mut BTreeMap<String, Tag>) {
        let mut set = |name: &str, tag| tags.insert(name.to_owned(), tag);
        set(COLLAR, Tag::Byte(self.collar as i8));
        set(SITTING, Tag::Byte(i8::from(self.sits)));
        if let Some(owner) = self.owner {
            set(OWNER, uuid_tag(owner));
        }
    }
}

/// A player as pets find them.
#[derive(Debug, Clone)]
pub(super) struct Person {
    pub id: ConnectionId,
    pub entity_id: i32,
    pub uuid: [u8; 16],
    pub feet: [f64; 3],
    pub is_feared: bool,
    pub has_fish: bool,
    /// Whether they hold a bone or meat.
    pub has_treat: bool,
    /// Whether they hold what rabbits eat.
    pub has_carrot: bool,
    pub sneaks: bool,
    pub sprints: bool,
    /// Where they look.
    pub look: [f32; 2],
    /// The foot of the bed they sleep in.
    pub bed: Option<(i32, i32, i32)>,
}

/// Where it goes and how.
type Goal = ([f64; 3], Doing);

/// What a pet does in a tick, if it is something that other animals do not.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Errand {
    goal: Option<Goal>,
    /// What it cannot take its eyes off.
    watches: Option<[f64; 3]>,
    aim: Aim,
}

impl Errand {
    pub const STAYS: Self = Self {
        goal: None,
        watches: None,
        aim: Aim::Exactly,
    };

    /// Goes to a person or looks at them, if it is near enough already.
    pub fn to(feet: [f64; 3], does: Option<Doing>) -> Self {
        let [x, y, z] = feet;
        Self {
            goal: does.map(|does| (feet, does)),
            watches: Some([x, y + EYE_HEIGHT, z]),
            ..Self::STAYS
        }
    }

    /// Goes somewhere and looks where it goes.
    pub fn along(goal: [f64; 3], does: Doing) -> Self {
        Self {
            goal: Some((goal, does)),
            ..Self::STAYS
        }
    }

    /// Goes to somebody whose `face` it watches, if it is not there already.
    pub fn at(feet: [f64; 3], face: [f64; 3], does: Option<Doing>) -> Self {
        Self {
            goal: does.map(|does| (feet, does)),
            watches: Some(face),
            ..Self::STAYS
        }
    }

    /// The same, but it stands where its way ends until the goal is somewhere else.
    pub fn until_the_way_ends(self) -> Self {
        Self {
            aim: Aim::WHOLE_WAY,
            ..self
        }
    }

    /// The same, but it does not look at them.
    pub fn unwatched(self) -> Self {
        Self {
            watches: None,
            ..self
        }
    }

    pub fn parts(self) -> (Option<Goal>, Option<[f64; 3]>, Aim) {
        (self.goal, self.watches, self.aim)
    }
}

pub(super) fn number(tags: &BTreeMap<String, Tag>, name: &str) -> Option<i32> {
    tags.get(name).and_then(Tag::as_i32)
}

pub(super) fn uuid_of(tag: &Tag) -> Option<[u8; 16]> {
    let Tag::IntArray(parts) = tag else {
        return None;
    };
    let parts: [i32; 4] = parts.as_slice().try_into().ok()?;
    parts.map(i32::to_be_bytes).as_flattened().try_into().ok()
}

pub(super) const EQUIPMENT: &str = "equipment";
pub(super) const DROP_CHANCES: &str = "drop_chances";

/// What an animal wears or holds in the slot called `slot`.
pub(super) fn slot_of<'a>(tags: &'a BTreeMap<String, Tag>, slot: &str) -> Option<&'a Tag> {
    tags.get(EQUIPMENT)?.get(slot)
}

/// Notes what an animal wears or holds in a slot, and the chance that it falls.
pub(super) fn put_slot(tags: &mut BTreeMap<String, Tag>, slot: &str, item: Option<(Tag, f32)>) {
    let (item, chance) = item.unzip();
    for (name, what) in [(EQUIPMENT, item), (DROP_CHANCES, chance.map(Tag::Float))] {
        // What else it holds stays.
        let mut all = match tags.remove(name) {
            Some(Tag::Compound(all)) => all,
            _ => Default::default(),
        };
        all.retain(|other, _| other != slot);
        all.extend(what.map(|what| (slot.to_owned(), what)));
        if !all.is_empty() {
            tags.insert(name.to_owned(), Tag::Compound(all));
        }
    }
}

pub(super) fn uuid_tag(uuid: [u8; 16]) -> Tag {
    let parts = uuid.as_chunks::<4>().0.iter();
    Tag::IntArray(parts.map(|part| i32::from_be_bytes(*part)).collect())
}

pub(super) fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let square = |axis: usize| (a[axis] - b[axis]).powi(2);
    (square(0) + square(1) + square(2)).sqrt()
}

impl Game {
    /// The players that cats, wolves, rabbits, foxes and armadillos care about; nobody
    /// if there are none of those.
    pub(super) fn people_of_pets(&self) -> Vec<Person> {
        let minds = |animal: &Animal| {
            let is_pet = animal.cat.is_some() || animal.wolf.is_some();
            let is_shy = animal.rabbit.is_some() || animal.fox.is_some();
            is_pet || is_shy || animal.armadillo.is_some()
        };
        if !self.animals.values().any(minds) {
            return Vec::new();
        }
        let players = self.players.iter();
        players
            .filter(|(_, player)| !player.health.dead && player.game_mode != GameMode::Spectator)
            .map(|(id, player)| {
                let held = player.inventory.held_item();
                let hands = [held, player.inventory.get_slot(OFF_HAND_SLOT)];
                let holds = |counts: fn(&str) -> bool| {
                    let mut items = hands.into_iter().flatten();
                    items.any(|stack| counts(stack.item()))
                };
                Person {
                    id: *id,
                    entity_id: player.entity_id,
                    uuid: player.profile.uuid,
                    feet: player.position,
                    look: [player.yaw, player.pitch],
                    bed: player
                        .asleep
                        .as_ref()
                        .and_then(|asleep| self.foot_of_sleeper(asleep)),
                    is_feared: player.game_mode != GameMode::Creative,
                    has_fish: holds(|item| AnimalKind::Cat.is_food(item)),
                    has_treat: holds(is_treat),
                    has_carrot: holds(|item| AnimalKind::Rabbit.is_food(item)),
                    sneaks: player.sneaking,
                    sprints: player.sprinting,
                }
            })
            .collect()
    }

    /// Follows its owner `until` it is so near, or lands beside them if they are too far away.
    pub(super) fn follow(
        &mut self,
        pet: &mut Pet,
        animal: &mut Animal,
        owner: [f64; 3],
        until: f64,
    ) -> Option<Errand> {
        let away = distance(animal.position, owner);
        if away >= TELEPORTS_FROM {
            self.land_beside(animal, owner);
            pet.follows = false;
            return Some(Errand::STAYS);
        }
        pet.follows = away > FOLLOWS_FROM || pet.follows && away > until;
        pet.follows.then(|| Errand::to(owner, Some(Doing::Walks)))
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
}

/// The nearest of `people` that `counts`, and how far away they are.
pub(super) fn nearest(
    people: &[Person],
    position: [f64; 3],
    counts: impl Fn(&Person) -> bool,
) -> Option<(&Person, f64)> {
    let people = people.iter().filter(|person| counts(person));
    people
        .map(|person| (person, distance(person.feet, position)))
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
}
