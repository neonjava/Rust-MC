//! Armadillos: rolling up, scutes, and whom they fear.
//!
//! Why: their scutes make and mend the armor of wolves, and an armadillo that is rolled
//! up is hard to hurt.
//! Done: rolling up before undead monsters, players who sprint and whoever hit them,
//! peeking out and unrolling; scutes that fall by themselves or by a brush; spiders keep
//! away from those that are not rolled up (`monsters::wary`).
//! TODO: players who ride something, and leashes, once RustMC has them; the advancement
//! for the first scute that is brushed off.
//!
//! Sources: armadillos watched on the official 26.3 server
//! (docs/provenance/armadillos.md).

use std::collections::{BTreeMap, HashMap};

use super::care::Used;
use super::pets::{Errand, Person, number};
use super::{Animal, AnimalKind};
use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::server::game::blocks::PLAYER_HEIGHT;
use crate::server::game::mobs::{Feared, PLAYER_HALF_WIDTH};
use crate::server::game::movement::room::Room;
use crate::server::join::GameMode;
use crate::storage::nbt::Tag;
use crate::vanilla::random::RandomSource;

const STATE: &str = "state";
const SCUTE_TIME: &str = "scute_time";
const SCUTE: &str = "minecraft:armadillo_scute";
const BRUSH: &str = "minecraft:brush";
/// How much a brush wears when it takes a scute off.
const BRUSH_WEAR: u32 = 16;

/// How far from its own body it feels danger: to the sides, and up and down.
const FEELS: [f64; 2] = [7.0, 2.0];
/// How often it looks for danger, and how often it notices monsters that came.
const LOOKS_EVERY: i64 = 5;
const NOTICES_EVERY: i64 = 20;
/// Ticks it stays rolled up after the last danger, and for how long it fears whoever hit
/// it, if they are still near.
const WARY_TICKS: u32 = 50;
const GRUDGE_TICKS: u32 = 100;
/// Ticks it takes to roll up and to unroll.
const ROLL_TICKS: u32 = 11;
const UNROLL_TICKS: u32 = 30;
/// How much later all of that is after a blow, whose tick is still to come.
const BLOW_DELAY: u32 = 2;
/// Ticks from one peek to the next, at least and at most.
const PEEK_BREAK: [u32; 2] = [150, 450];
const EVENT_PEEKS: u8 = 64;
/// Ticks from one scute to the next, at least and at most.
const SCUTE_BREAK: [u32; 2] = [6_000, 12_000];

/// How far it is rolled up, in the order of the protocol.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum State {
    #[default]
    Idle,
    Rolls,
    Scared,
    Unrolls,
}

impl State {
    /// Its name in saved worlds.
    fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Rolls => "rolling",
            Self::Scared => "scared",
            Self::Unrolls => "unrolling",
        }
    }
}

/// What only armadillos have.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Armadillo {
    pub state: State,
    /// For how many more ticks it rolls up or unrolls.
    left: u32,
    /// For how many more ticks it stays rolled up.
    danger: u32,
    peeks_in: u32,
    /// Who hit it, and for how many more ticks it fears that one.
    grudge: Option<(i32, u32)>,
    /// Ticks until it sheds a scute. They go on below zero while it is young.
    sheds_in: i32,
    /// Whether viewers saw it roll up, so that they must hear that it stands again.
    pub was_rolled_up: bool,
}

fn any_of(random: &mut RandomSource, [least, most]: [u32; 2]) -> u32 {
    super::goats::ticks(random, [least, most])
}

impl Armadillo {
    pub fn read(kind: AnimalKind, tags: &BTreeMap<String, Tag>) -> Option<Self> {
        // One that was saved rolled up stands until it feels danger again.
        (kind == AnimalKind::Armadillo).then(|| Self {
            sheds_in: number(tags, SCUTE_TIME).unwrap_or(0),
            ..Self::default()
        })
    }

    pub fn write(&self, tags: &mut BTreeMap<String, Tag>) {
        let state = Tag::String(self.state.name().to_owned());
        tags.insert(STATE.to_owned(), state);
        tags.insert(SCUTE_TIME.to_owned(), Tag::Int(self.sheds_in));
    }

    pub fn is_rolled_up(&self) -> bool {
        self.state != State::Idle
    }

    fn turn(&mut self, state: State) {
        self.left = match state {
            State::Rolls => ROLL_TICKS,
            State::Unrolls => UNROLL_TICKS,
            State::Idle | State::Scared => 0,
        };
        self.state = state;
        self.was_rolled_up |= self.is_rolled_up();
    }

    /// Stands up at once, to run away.
    pub fn startle(&mut self) {
        self.turn(State::Idle);
        self.danger = 0;
    }
}

/// The bodies of monsters that armadillos fear, by squares.
#[derive(Debug, Default)]
pub(super) struct Threats(HashMap<[i32; 2], Vec<Room>>);

/// The width of a square, which is more than that of any monster.
const SQUARE: f64 = 16.0;

fn square(x: f64, z: f64) -> [i32; 2] {
    [x, z].map(|part| (part / SQUARE).floor() as i32)
}

impl Threats {
    /// Notes a body in every square that it is in.
    pub fn add(&mut self, body: Room) {
        for place in squares(&body) {
            self.0.entry(place).or_default().push(body);
        }
    }

    fn any_in(&self, room: &Room) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let mut near = squares(room).filter_map(|place| self.0.get(&place));
        near.any(|bodies| bodies.iter().any(|body| body.overlaps(room)))
    }
}

fn squares(room: &Room) -> impl Iterator<Item = [i32; 2]> + use<> {
    let from = square(room.from[0], room.from[2]);
    let to = square(room.to[0], room.to[2]);
    (from[0]..=to[0]).flat_map(move |x| (from[1]..=to[1]).map(move |z| [x, z]))
}

/// Where an armadillo feels danger.
fn felt_room(animal: &Animal) -> Room {
    let (half_width, height) = animal.bounds();
    let [sideways, up] = FEELS;
    let [x, y, z] = animal.position;
    Room::of_body([x, y - up, z], half_width + sideways, height + 2.0 * up)
}

impl Animal {
    /// Whether it is an armadillo that is rolled up, or about to be, or to unroll.
    pub(super) fn is_rolled_up(&self) -> bool {
        self.armadillo.as_ref().is_some_and(Armadillo::is_rolled_up)
    }

    /// What is left of a blow of `damage` if it is rolled up.
    pub(super) fn softened(&self, damage: f32) -> f32 {
        if self.is_rolled_up() {
            ((damage - 1.0) / 2.0).max(0.0)
        } else {
            damage
        }
    }
}

impl Game {
    /// Lets a new armadillo shed its first scute after a while.
    pub(super) fn dress_armadillo(&mut self, id: i32) {
        let armadillo = self.animals.get_mut(&id);
        if let Some(armadillo) = armadillo.and_then(|animal| animal.armadillo.as_mut()) {
            armadillo.sheds_in = any_of(&mut self.random, SCUTE_BREAK) as i32;
        }
    }

    /// Lets a scute fall when it is time.
    pub(super) fn shed(&mut self, animal: &mut Animal) {
        let is_grown = !animal.is_baby();
        let Some(armadillo) = &mut animal.armadillo else {
            return;
        };
        armadillo.sheds_in = armadillo.sheds_in.saturating_sub(1);
        if !is_grown || armadillo.sheds_in > 0 {
            return;
        }
        armadillo.sheds_in = any_of(&mut self.random, SCUTE_BREAK) as i32;
        let voice = (animal.kind, animal.voice_type, false);
        self.play_voice(animal.position, voice, "scute_drop");
        self.drop_item_stack(SCUTE, 1, animal.position);
    }

    /// What an armadillo does now that other animals do not; none if nothing.
    pub(super) fn armadillo_errand(
        &mut self,
        animal: &mut Animal,
        people: &[Person],
        threats: &Threats,
    ) -> Option<Errand> {
        let mut armadillo = animal.armadillo.take()?;
        let before = armadillo.state;
        armadillo.left = armadillo.left.saturating_sub(1);
        armadillo.danger = armadillo.danger.saturating_sub(1);
        armadillo.grudge = armadillo
            .grudge
            .and_then(|(who, left)| Some((who, left.checked_sub(1)?)));
        if self.feels_danger(&armadillo, animal, people, threats) {
            armadillo.danger = WARY_TICKS;
        }
        let voice = (animal.kind, animal.voice_type, animal.is_baby());
        let is_in_danger = armadillo.danger > 0;
        match armadillo.state {
            State::Idle if is_in_danger => {
                self.roll_up(&mut armadillo, animal.position, voice);
            }
            State::Idle => {}
            State::Rolls if armadillo.left == 0 => {
                armadillo.turn(State::Scared);
                self.play_shell_sound(animal.position, "land");
            }
            State::Rolls => {}
            State::Scared if !is_in_danger => {
                armadillo.turn(State::Unrolls);
                self.play_shell_sound(animal.position, "unroll_start");
            }
            State::Scared => {
                armadillo.peeks_in = armadillo.peeks_in.saturating_sub(1);
                if armadillo.peeks_in == 0 {
                    armadillo.peeks_in = any_of(&mut self.random, PEEK_BREAK);
                    self.broadcast_animal_event(animal.entity_id, EVENT_PEEKS);
                }
            }
            State::Unrolls if is_in_danger => armadillo.turn(State::Scared),
            State::Unrolls if armadillo.left == 0 => {
                armadillo.turn(State::Idle);
                self.play_shell_sound(animal.position, "unroll_finish");
            }
            State::Unrolls => {}
        }
        animal.meta_dirty |= armadillo.state != before;
        let errand = armadillo.is_rolled_up().then_some(Errand::STAYS);
        animal.armadillo = Some(armadillo);
        errand
    }

    /// Whether somebody whom an armadillo fears is near, if it looks in this tick.
    fn feels_danger(
        &self,
        armadillo: &Armadillo,
        animal: &Animal,
        people: &[Person],
        threats: &Threats,
    ) -> bool {
        // Not all of them look in the same tick.
        let turn = (self.tick as i64).wrapping_add(i64::from(animal.entity_id));
        let is_up = armadillo.is_rolled_up();
        if turn.rem_euclid(LOOKS_EVERY) != 0 {
            return false;
        }
        if !is_up && (!animal.on_ground || self.is_wet_at(animal.position)) {
            return false;
        }
        let room = felt_room(animal);
        let body = |person: &Person| Room::of_body(person.feet, PLAYER_HALF_WIDTH, PLAYER_HEIGHT);
        let mut sprinters = people.iter().filter(|person| person.sprints);
        if sprinters.any(|person| body(person).overlaps(&room)) {
            return true;
        }
        if !is_up && turn.rem_euclid(NOTICES_EVERY) != 0 {
            return false;
        }
        let enemy = armadillo.grudge.and_then(|(who, _)| {
            // Even a player who cannot be hurt.
            if let Some(person) = people.iter().find(|person| person.entity_id == who) {
                return Some(body(person));
            }
            let mob = self.body_of(self.foe_called(who)?)?;
            Some(Room::of_body(mob.feet, mob.half_width, mob.height))
        });
        enemy.is_some_and(|enemy| enemy.overlaps(&room)) || threats.any_in(&room)
    }

    fn roll_up(&mut self, armadillo: &mut Armadillo, at: [f64; 3], voice: super::Speaker) {
        armadillo.turn(State::Rolls);
        armadillo.peeks_in = any_of(&mut self.random, PEEK_BREAK);
        self.play_voice(at, voice, "roll");
    }

    /// Lets an armadillo that the entity `by` hit roll up at once, if that lives and
    /// there is ground under it. Returns whether the animal is one that did.
    pub(super) fn roll_up_from(&mut self, id: i32, by: i32) -> bool {
        let Some(animal) = self.animals.get(&id) else {
            return false;
        };
        let (at, on_ground) = (animal.position, animal.on_ground);
        let voice = (animal.kind, animal.voice_type, animal.is_baby());
        let Some(mut armadillo) = animal.armadillo.clone() else {
            return false;
        };
        let is_free = armadillo.is_rolled_up() || (on_ground && !self.is_wet_at(at));
        if !is_free || self.foe_called(by).is_none() {
            return false;
        }
        armadillo.grudge = Some((by, GRUDGE_TICKS));
        armadillo.danger = WARY_TICKS + BLOW_DELAY;
        if !armadillo.is_rolled_up() {
            self.roll_up(&mut armadillo, at, voice);
            armadillo.left += BLOW_DELAY;
        }
        if let Some(animal) = self.animals.get_mut(&id) {
            animal.armadillo = Some(armadillo);
        }
        true
    }

    /// Brushes a scute off a grown armadillo. Returns whether the click was for that.
    pub(super) fn brush_armadillo(
        &mut self,
        id: ConnectionId,
        (slot, item): (u8, Option<&str>),
        entity_id: i32,
    ) -> Option<Used> {
        let animal = self.animals.get(&entity_id);
        let animal = animal.filter(|one| one.armadillo.is_some() && !one.is_baby())?;
        if item != Some(BRUSH) {
            return None;
        }
        let at = animal.position;
        self.drop_item_stack(SCUTE, 1, at);
        self.play_shell_sound(at, "brush");
        let player = self.players.get(&id);
        if player.is_some_and(|player| player.game_mode != GameMode::Creative) {
            self.wear_item(id, slot, BRUSH_WEAR);
        }
        Some(Used::SeenByOthers)
    }

    fn play_shell_sound(&mut self, at: [f64; 3], what: &str) {
        let sound = format!("minecraft:entity.armadillo.{what}");
        self.play_animal_sound(at, &sound, 1.0, 1.0);
    }

    /// The undead, which armadillos fear; nobody if there are no armadillos.
    pub(super) fn threats(&self) -> Threats {
        let mut threats = Threats::default();
        if !self.animals.values().any(|one| one.armadillo.is_some()) {
            return threats;
        }
        let mobs = self.monsters.values();
        for mob in mobs.filter(|mob| mob.is_alive() && mob.kind.is_undead()) {
            let (half_width, height) = mob.bounds();
            threats.add(Room::of_body(mob.position, half_width, height));
        }
        threats
    }

    /// Where armadillos are that spiders fear, which are not rolled up.
    pub(in crate::server::game) fn feared_armadillos(&self) -> Feared {
        let mut feared = Feared::default();
        let animals = self.animals.values();
        for one in animals.filter(|one| one.armadillo.is_some() && one.is_alive()) {
            if !one.is_rolled_up() {
                feared.add(one.position);
            }
        }
        feared
    }
}

#[cfg(test)]
mod tests;
