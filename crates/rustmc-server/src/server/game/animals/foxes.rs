//! Foxes: coats, the item in the mouth, rest, fear, berries, and trust.
//!
//! Why: a fox lives from what it finds, so it carries things around, sleeps through the
//! day under a roof, and runs from everybody but those who bred it, after a short look.
//! Done: coats and mouths of new ones, picking up and eating, sitting and sleeping, whom
//! they run from and who wakes them, sweet berries, trust and fights for a friend, files.
//! How they hunt is in `pounce`.
//! TODO: glow berries, chorus fruit that teleports them, looking for a roof by day, visits
//! to villages at night, and polar bears, which they fear.
//!
//! Sources: foxes watched on the official 26.3 server (docs/provenance/foxes.md);
//! `tags/worldgen/biome/spawns_snow_foxes.json`; minecraft.wiki `Fox` for the shares of the
//! items that new ones carry, which 400 of them agree with.

use std::collections::BTreeMap;

use super::pack::Blow;
use super::pets::{Errand, Person, nearest, put_slot, slot_of, uuid_of, uuid_tag};
use super::pounce::{Hunt, Stage, sets_off_in};
use super::species::Doing;
use super::{Animal, AnimalKind};
use crate::item::ItemStack;
use crate::net::framing::Packet;
use crate::protocol::ids::{DynamicRegistryIds, ProtocolIds};
use crate::server::game::Game;
use crate::server::game::appearance::set_equipment_packet;
use crate::server::game::drops::ITEM_HALF_SIZE;
use crate::server::game::entity_files::Kept;
use crate::server::game::game_rules::GameRule;
use crate::server::game::mobs::{CLOSE, Feared, Foe, away_from};
use crate::storage::items::{read_stack, stack_tag};
use crate::storage::nbt::Tag;
use crate::vanilla::random::RandomSource;

const COAT: &str = "Type";
const SNOW: &str = "snow";
const RED: &str = "red";
const TRUSTED: &str = "Trusted";
const SITS: &str = "Sitting";
const SLEEPS: &str = "Sleeping";
const CROUCHES: &str = "Crouching";
const PICKS_UP: &str = "CanPickUpLoot";
const MOUTH: &str = "mainhand";
/// The drop chance of what it picked up: it always falls.
const ALWAYS_DROPS: f32 = 2.0;
/// The slot of the mouth in `Set Equipment`.
const MOUTH_SLOT: u8 = 0;
/// It trusts the players who fed its parents, one each.
const FRIENDS: usize = 2;

/// The flags clients see.
const FLAG_SITS: u8 = 0x01;
const FLAG_CROUCHES: u8 = 0x04;
const FLAG_AIMS: u8 = 0x08;
const FLAG_LEAPS: u8 = 0x10;
const FLAG_SLEEPS: u8 = 0x20;

/// One in so many new ones carries something.
const CARRIES_SELDOM: u32 = 5;
/// What that is, with how many in 100 of them.
const CARRIED: [(&str, u32); 7] = [
    ("minecraft:emerald", 5),
    ("minecraft:egg", 15),
    ("minecraft:rabbit_foot", 10),
    ("minecraft:rabbit_hide", 10),
    ("minecraft:wheat", 20),
    ("minecraft:leather", 20),
    ("minecraft:feather", 20),
];

/// Ticks from one bite of its food to the next, from when on it chews, and in one of how
/// many ticks clients see and hear that.
const MEAL: u32 = 600;
const CHEWS_FROM: u32 = 560;
const CHEWS_SELDOM: u32 = 10;
const EVENT_CHEWS: u8 = 45;

/// In one of how many ticks it sits down, for how many looks around, and their ticks. It
/// gets up before that when it sets off or looks at a player.
const SITS_SELDOM: u32 = 100;
const LOOKS: u32 = 2;
const LOOKS_MORE: u32 = 3;
const LOOK: u32 = 80;
const LOOK_MORE: u32 = 20;
/// Ticks until it falls asleep where it can, at most.
const DROWSY: u32 = 140;
/// It sleeps while the light of the sky is at least this, on grass or where it is
/// so bright, below a roof.
pub(super) const DAY: u8 = 12;
const COZY: u8 = 12;
const GRASS_BLOCK: &str = "minecraft:grass_block";
/// It looks after its place and those around it in one of so many ticks.
const MINDS_EVERY: u64 = 4;

/// From how far to the sides, up and down others wake it, and it runs from wolves.
const WAKES: [f64; 2] = [12.0, 6.0];
const FEARS_WOLVES: [f64; 2] = [8.0, 4.0];
const FEARS_PLAYERS: f64 = 16.0;
/// Ticks for which it looks at who comes near before it thinks of running.
const HESITATES: u32 = 4;
/// It does not screech with a player this near, and is heard far away when it does.
const QUIET_NEAR_PLAYERS: f64 = 16.0;
pub(super) const SCREECH: f32 = 2.0;

/// How far it sees items, and in one of how many ticks it looks.
const SEES_ITEMS: f64 = 8.0;
const LOOKS_SELDOM: u32 = 10;
/// How far beyond its body it takes an item up.
const PICKS_WITHIN: f64 = 1.0;

/// How far it looks for berries, when for the first time and how often, how near it goes,
/// how long it stays there before it picks, and when it gives up.
const SEARCH: i32 = 10;
const FIRST_LOOK: u32 = 95;
const LOOKS_EVERY: u32 = 200;
const LOOKS_LATER: u32 = 200;
const PICKS_BERRIES_WITHIN: f64 = 2.0;
const WAITS: u32 = 40;
const GIVES_UP: u32 = 600;
/// In one of how many ticks it sniffs on the way there.
const SNIFFS_SELDOM: u32 = 5;
const BUSH: &str = "minecraft:sweet_berry_bush[age=";
const BERRIES: &str = "minecraft:sweet_berries";

type Pos = (i32, i32, i32);

/// How a fox rests.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum Rest {
    #[default]
    Up,
    /// It sits for so many more ticks.
    Sits(u32),
    Sleeps,
}

/// A bush with berries it goes for, how long it has been near, and until when it tries.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bush {
    at: Pos,
    waited: u32,
    left: u32,
}

/// What only foxes have.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Fox {
    pub is_snowy: bool,
    /// Whom it trusts, and who fed it last.
    trusted: Vec<[u8; 16]>,
    pub fed_by: Option<[u8; 16]>,
    pub mouth: Option<ItemStack>,
    /// It carries something that RustMC cannot read, which stays in its tags.
    carries_unknown: bool,
    /// What it carries changed, which viewers must hear.
    pub mouth_changed: bool,
    pub picks_up: bool,
    /// Ticks since it took its food or bit from it.
    held_for: u32,
    rest: Rest,
    drowsy_for: u32,
    pub(super) flees_to: Option<[f64; 2]>,
    /// Ticks since it noticed somebody it fears and does not run from yet.
    noticed_for: u32,
    /// Who struck a friend, and ticks until it can bite.
    pub foe: Option<Foe>,
    pub bites_in: u32,
    /// Ticks until it may set off at prey that is near.
    pub sets_off_in: u32,
    pub hunt: Option<Hunt>,
    item: Option<i32>,
    bush: Option<Bush>,
    looks_in: u32,
    /// Whether viewers ever saw a flag, so that they must hear that it is gone.
    pub was_flagged: bool,
}

/// What a new fox carries, if anything.
fn any_catch(random: &mut RandomSource) -> Option<&'static str> {
    if random.next_int_bounded(CARRIES_SELDOM) != 0 {
        return None;
    }
    let mut left = random.next_int_bounded(100);
    CARRIED.into_iter().find_map(|(item, share)| {
        let is_it = left < share;
        left = left.saturating_sub(share);
        is_it.then_some(item)
    })
}

/// Whether foxes that appear in `biome` are white.
fn is_snowy(biome: &str) -> bool {
    matches!(
        biome.trim_start_matches("minecraft:"),
        "snowy_plains"
            | "ice_spikes"
            | "frozen_ocean"
            | "snowy_taiga"
            | "frozen_river"
            | "snowy_beach"
            | "frozen_peaks"
            | "jagged_peaks"
            | "snowy_slopes"
            | "grove"
    )
}

/// Whether `other` is within `range` to the sides, up and down.
fn is_near(position: [f64; 3], other: [f64; 3], range: [f64; 2]) -> bool {
    let [dx, dy, dz] = [0, 1, 2].map(|axis| (other[axis] - position[axis]).abs());
    dx <= range[0] && dz <= range[0] && dy <= range[1]
}

/// Whether no player is near enough to a fox at `here` to keep it from screeching.
pub(super) fn is_alone(here: [f64; 3], people: &[Person]) -> bool {
    !people
        .iter()
        .any(|person| is_near(here, person.feet, [QUIET_NEAR_PLAYERS; 2]))
}

/// What a fox says when it is not hurt.
pub(super) fn call_of(fox: &Fox, screeches: bool) -> &'static str {
    match (fox.is_asleep(), screeches) {
        (true, _) => "sleep",
        (false, true) => "screech",
        _ => "ambient",
    }
}

impl Fox {
    pub fn read(
        kind: AnimalKind,
        tags: &BTreeMap<String, Tag>,
        max_stack: impl Fn(&str) -> Option<u16>,
    ) -> Option<Self> {
        if kind != AnimalKind::Fox {
            return None;
        }
        let is = |name: &str| tags.get(name).and_then(Tag::as_i32) == Some(1);
        let held = slot_of(tags, MOUTH);
        let mouth = held.and_then(|held| read_stack(held, max_stack).ok());
        let trusted = tags.get(TRUSTED).and_then(Tag::as_list).unwrap_or(&[]);
        Some(Self {
            is_snowy: tags.get(COAT).and_then(Tag::as_str) == Some(SNOW),
            trusted: trusted.iter().filter_map(uuid_of).take(FRIENDS).collect(),
            carries_unknown: held.is_some() && mouth.is_none(),
            mouth,
            picks_up: is(PICKS_UP),
            looks_in: FIRST_LOOK,
            rest: if is(SITS) { Rest::Sits(LOOK) } else { Rest::Up },
            ..Self::default()
        })
    }

    pub fn write(&self, tags: &mut BTreeMap<String, Tag>) {
        let mut set = |name: &str, tag| tags.insert(name.to_owned(), tag);
        let coat = if self.is_snowy { SNOW } else { RED };
        set(COAT, Tag::String(coat.to_owned()));
        let trusted = self.trusted.iter().copied().map(uuid_tag);
        set(TRUSTED, Tag::List(trusted.collect()));
        let flags = self.flags();
        for (name, is) in [
            (SITS, flags & FLAG_SITS != 0),
            (SLEEPS, flags & FLAG_SLEEPS != 0),
            (CROUCHES, flags & FLAG_CROUCHES != 0),
            (PICKS_UP, self.picks_up),
        ] {
            set(name, Tag::Byte(i8::from(is)));
        }
        if !self.carries_unknown {
            let held = self.mouth.as_ref();
            put_slot(
                tags,
                MOUTH,
                held.map(|held| (stack_tag(held), ALWAYS_DROPS)),
            );
        }
    }

    /// What clients see of what it does.
    pub fn flags(&self) -> u8 {
        let rest = match self.rest {
            Rest::Up => 0,
            Rest::Sits(_) => FLAG_SITS,
            Rest::Sleeps => FLAG_SLEEPS,
        };
        rest | match self.hunt.map(|hunt| hunt.stage) {
            Some(Stage::Crouches(_)) => FLAG_CROUCHES | FLAG_AIMS,
            Some(Stage::Leaps(_) | Stage::Lands(_)) => FLAG_CROUCHES | FLAG_LEAPS,
            _ => 0,
        }
    }

    pub fn is_asleep(&self) -> bool {
        self.rest == Rest::Sleeps
    }

    pub fn trusts(&self, uuid: [u8; 16]) -> bool {
        self.trusted.contains(&uuid)
    }

    /// Whom it trusts, as clients are told.
    pub fn friends(&self) -> &[[u8; 16]] {
        &self.trusted
    }

    /// `Set Equipment` with what it carries.
    pub fn mouthful(
        &self,
        entity_id: i32,
        ids: &ProtocolIds,
        dynamic: &DynamicRegistryIds,
    ) -> Option<Packet> {
        set_equipment_packet(entity_id, &[(MOUTH_SLOT, self.mouth.clone())], ids, dynamic)
    }

    /// Takes something into its mouth, which is empty.
    fn take(&mut self, item: ItemStack) {
        self.mouth = Some(item);
        self.held_for = 0;
        self.mouth_changed = true;
    }

    /// Whether there is room in its mouth.
    fn is_free(&self) -> bool {
        self.mouth.is_none() && !self.carries_unknown
    }

    /// Forgets what it was about, since something hurt it.
    pub fn startle(&mut self) {
        (self.hunt, self.item, self.bush) = (None, None, None);
        self.get_up();
    }

    fn get_up(&mut self) {
        (self.rest, self.drowsy_for) = (Rest::Up, 0);
    }
}

impl Game {
    /// Gives a new fox its coat, and sometimes something to carry.
    pub(super) fn dress_fox(&mut self, id: i32) {
        let Some(position) = self.animals.get(&id).map(|animal| animal.position) else {
            return;
        };
        let is_snowy = is_snowy(self.biome_name(position));
        let Some(fox) = self.animals.get_mut(&id).and_then(|one| one.fox.as_mut()) else {
            return;
        };
        fox.is_snowy = is_snowy;
        fox.picks_up = true;
        fox.mouth = any_catch(&mut self.random).and_then(|item| {
            let most = self.items.max_stack(item)?;
            ItemStack::try_new(item, 1, most).ok()
        });
    }

    /// One from `/summon` picks nothing up, as on the official server.
    pub(in crate::server::game) fn has_summoned(&mut self, id: i32) {
        if let Some(fox) = self.animals.get_mut(&id).and_then(|one| one.fox.as_mut()) {
            fox.picks_up = false;
        }
    }

    /// Gives a young fox the coat of a parent, and its trust to who fed them.
    pub(super) fn inherit_from_foxes(&mut self, young: i32, parents: [i32; 2]) {
        let of = |id| {
            let fox = self.animals.get(&id)?.fox.as_ref()?;
            Some((fox.is_snowy, fox.fed_by))
        };
        let [Some(a), Some(b)] = parents.map(of) else {
            return;
        };
        let is_snowy = if self.random.next_bool() { a.0 } else { b.0 };
        let Some(animal) = self.animals.get_mut(&young) else {
            return;
        };
        let Some(fox) = &mut animal.fox else {
            return;
        };
        (fox.is_snowy, fox.mouth) = (is_snowy, None);
        for friend in [a.1, b.1].into_iter().flatten() {
            if !fox.trusts(friend) {
                fox.trusted.push(friend);
            }
        }
        animal.meta_dirty = true;
    }

    /// Lets the foxes that trust the player who was struck go for the attacker.
    pub(super) fn stand_by_friends(&mut self, Blow { attacker, victim }: Blow) {
        let Some(Foe::Player(struck)) = self.foe_called(victim) else {
            return;
        };
        let Some(struck) = self.players.get(&struck).map(|player| player.profile.uuid) else {
            return;
        };
        let Some(foe) = self.foe_called(attacker) else {
            return;
        };
        let by = match foe {
            Foe::Player(id) => self.players.get(&id).map(|player| player.profile.uuid),
            _ => None,
        };
        let mut angry = Vec::new();
        for (id, animal) in &mut self.animals {
            let is_grown = !animal.is_baby() && animal.is_alive();
            let Some(fox) = animal.fox.as_mut().filter(|fox| fox.trusts(struck)) else {
                continue;
            };
            let is_friend = by.is_some_and(|by| fox.trusts(by));
            if is_grown && !is_friend && *id != attacker && fox.foe != Some(foe) {
                fox.foe = Some(foe);
                fox.get_up();
                angry.push((animal.position, (animal.kind, animal.voice_type, false)));
            }
        }
        for (at, voice) in angry {
            self.play_voice(at, voice, "aggro");
        }
    }

    /// What a fox does now that other animals do not; none if nothing.
    pub(super) fn fox_errand(
        &mut self,
        animal: &mut Animal,
        people: &[Person],
        wolves: &Feared,
    ) -> Option<Errand> {
        let mut fox = animal.fox.take()?;
        let before = (fox.flags(), std::mem::take(&mut animal.charges));
        fox.bites_in = fox.bites_in.saturating_sub(1);
        let runs = fox.hunt.is_some_and(|hunt| hunt.is_on());
        let sets_off_in = sets_off_in(fox.sets_off_in, runs);
        self.chew(&mut fox, animal);
        let errand = self.errand_of_fox(&mut fox, animal, people, wolves);
        fox.sets_off_in = sets_off_in;
        animal.meta_dirty |= (fox.flags(), animal.charges) != before;
        animal.charged |= animal.charges;
        fox.was_flagged |= fox.flags() != 0;
        animal.fox = Some(fox);
        errand
    }

    fn errand_of_fox(
        &mut self,
        fox: &mut Fox,
        animal: &mut Animal,
        people: &[Person],
        wolves: &Feared,
    ) -> Option<Errand> {
        if let Some(leap) = self.stay_in_the_air(fox, animal) {
            return Some(leap);
        }
        if let Some(errand) = self.defend_friend(fox, animal) {
            return Some(errand);
        }
        if let Some(flight) = self.flee_from_people(fox, animal, people, wolves) {
            // It goes on with its hunt afterwards.
            let hunt = fox.hunt.map(Hunt::put_off);
            fox.startle();
            fox.hunt = hunt;
            return Some(flight);
        }
        let minds = (self.tick.wrapping_add(animal.entity_id as u64)).is_multiple_of(MINDS_EVERY);
        if fox.is_asleep() {
            if minds && !self.can_sleep(animal, people) {
                fox.get_up();
            }
            return Some(Errand::STAYS);
        }
        if animal.in_love_ticks > 0 {
            fox.get_up();
            return None;
        }
        let errand = self
            .hunt_of_fox(fox, animal)
            .or_else(|| self.go_for_item(fox, animal))
            .or_else(|| self.pick_berries(fox, animal));
        if errand.is_some() {
            fox.get_up();
            return errand;
        }
        self.rest(fox, animal, people, minds);
        (fox.rest != Rest::Up).then_some(Errand::STAYS)
    }

    /// Goes for whoever struck a friend.
    fn defend_friend(&mut self, fox: &mut Fox, animal: &mut Animal) -> Option<Errand> {
        let foe = fox.foe?;
        let body = self.body_of(foe).filter(|body| {
            let range = [FEARS_PLAYERS; 2];
            is_near(animal.position, body.feet, range)
        });
        let Some(body) = body else {
            fox.foe = None;
            return None;
        };
        Some(self.bite_like_a_fox(fox, animal, (foe, body), true))
    }

    /// Runs from players who do not sneak and from wolves, until it is where it wanted to
    /// be.
    fn flee_from_people(
        &mut self,
        fox: &mut Fox,
        animal: &Animal,
        people: &[Person],
        wolves: &Feared,
    ) -> Option<Errand> {
        let here = animal.position;
        let is_there = |[x, z]: [f64; 2]| (x - here[0]).hypot(z - here[2]) < super::REACHED;
        if fox.flees_to.is_none_or(is_there) {
            let is_feared = |person: &Person| {
                let is_seen = person.is_feared && !person.sneaks;
                is_seen && !fox.trusts(person.uuid)
            };
            let player = nearest(people, here, is_feared);
            let player = player.filter(|(_, away)| *away <= FEARS_PLAYERS);
            let feared = player
                .map(|(person, _)| person.feet)
                .or_else(|| wolves.nearest(here, FEARS_WOLVES));
            fox.noticed_for = feared.map_or(0, |_| fox.noticed_for.saturating_add(1));
            let feared = feared.filter(|_| fox.noticed_for > HESITATES || fox.flees_to.is_some());
            fox.flees_to = feared.and_then(|feared| away_from(here, feared, &mut self.random));
        }
        let [x, z] = fox.flees_to?;
        let is_close =
            nearest(people, here, |person| person.is_feared).is_some_and(|(_, away)| away < CLOSE);
        let does = if is_close { Doing::Bolts } else { Doing::Shies };
        Some(Errand::along([x, here[1], z], does))
    }

    /// Whether nobody is near a fox at `here` who would wake it.
    fn is_undisturbed(&self, here: [f64; 3], people: &[Person]) -> bool {
        let players = people.iter().filter(|one| one.is_feared && !one.sneaks);
        let animals = self.animals.values();
        let animals = animals.filter(|one| one.kind != AnimalKind::Fox && one.is_alive());
        let monsters = self.monsters.values().filter(|mob| mob.is_alive());
        let mut others = players
            .map(|one| one.feet)
            .chain(animals.map(|one| one.position))
            .chain(monsters.map(|mob| mob.position));
        !others.any(|other| is_near(here, other, WAKES))
    }

    /// Whether it is day, a roof is above it, and it is left alone.
    fn can_sleep(&self, animal: &Animal, people: &[Person]) -> bool {
        if self.sky_light() < DAY || !animal.on_ground {
            return false;
        }
        let place: Pos = animal.position.map(|part| part.floor() as i32).into();
        let below = self.state_name_at((place.0, place.1 - 1, place.2));
        let is_grass = below.is_some_and(|state| state.starts_with(GRASS_BLOCK));
        !self.is_under_sky(place)
            && (is_grass || self.is_lit(place, COZY))
            && self.is_undisturbed(animal.position, people)
    }

    /// Lets it sit down, look around, get up and fall asleep.
    fn rest(&mut self, fox: &mut Fox, animal: &mut Animal, people: &[Person], minds: bool) {
        if fox.drowsy_for == 0 {
            fox.drowsy_for = 1 + self.random.next_int_bounded(DROWSY);
        }
        if fox.drowsy_for > 1 {
            fox.drowsy_for -= 1;
        } else if minds && self.can_sleep(animal, people) {
            fox.rest = Rest::Sleeps;
            return;
        }
        if animal.mind.look.is_at_player() {
            fox.rest = Rest::Up;
            return;
        }
        if fox.rest != Rest::Up {
            let rhythm = animal.kind.rhythm();
            let idle = &mut animal.mind.idle;
            animal.wander_target = idle.wander_off(animal.position, rhythm, &mut self.random);
        }
        fox.rest = match fox.rest {
            Rest::Sits(left) if left > 1 && animal.wander_target.is_none() => Rest::Sits(left - 1),
            Rest::Up
                if animal.on_ground
                    && animal.wander_target.is_none()
                    && self.random.next_int_bounded(SITS_SELDOM) == 0 =>
            {
                let looks = LOOKS + self.random.next_int_bounded(LOOKS_MORE);
                let ticks = (0..looks).map(|_| LOOK + self.random.next_int_bounded(LOOK_MORE));
                Rest::Sits(ticks.sum())
            }
            _ => Rest::Up,
        };
    }

    /// Lets it eat the food in its mouth, now and then a bite.
    fn chew(&mut self, fox: &mut Fox, animal: &Animal) {
        let food = |held: &ItemStack| self.items.food(held.item()).is_some();
        if fox.is_asleep() || !animal.on_ground || !fox.mouth.as_ref().is_some_and(food) {
            return;
        }
        fox.held_for += 1;
        if fox.held_for > MEAL {
            fox.held_for = 0;
            fox.mouth_changed = true;
            fox.mouth = fox.mouth.take().and_then(|held| {
                let (_, rest) = held.split(1).ok()?;
                rest
            });
            self.entity_work.note(animal.entity_id, animal.chunk());
        } else if fox.held_for > CHEWS_FROM && self.random.next_int_bounded(CHEWS_SELDOM) == 0 {
            self.broadcast_animal_event(animal.entity_id, EVENT_CHEWS);
            let voice = (animal.kind, animal.voice_type, animal.is_baby());
            self.play_voice(animal.position, voice, "eat");
        }
    }

    /// Goes to an item on the ground and takes one of it, if its mouth is empty.
    fn go_for_item(&mut self, fox: &mut Fox, animal: &Animal) -> Option<Errand> {
        if !fox.picks_up || !fox.is_free() {
            fox.item = None;
            return None;
        }
        let here = animal.position;
        let is_seen = |at: [f64; 3]| is_near(here, at, [SEES_ITEMS; 2]);
        if fox.item.is_none() && self.random.next_int_bounded(LOOKS_SELDOM) == 0 {
            let away = |at: [f64; 3]| (0..3).map(|axis| (at[axis] - here[axis]).powi(2)).sum();
            let seen = self.drops.values();
            let seen =
                seen.filter(|drop| drop.item.pickup_delay == 0 && is_seen(drop.item.position));
            let near = seen.min_by(|a, b| {
                let [a, b]: [f64; 2] = [a, b].map(|drop| away(drop.item.position));
                a.total_cmp(&b)
            });
            fox.item = near.map(|drop| drop.entity_id);
        }
        let id = fox.item?;
        let drop = self.drops.get(&id).map(|drop| drop.item.position);
        let Some(at) = drop.filter(|at| is_seen(*at)) else {
            fox.item = None;
            return None;
        };
        let (half_width, height) = animal.bounds();
        let reach = half_width + ITEM_HALF_SIZE + PICKS_WITHIN;
        let up = at[1] - here[1];
        if (at[0] - here[0]).abs() <= reach
            && (at[2] - here[2]).abs() <= reach
            && (-2.0 * ITEM_HALF_SIZE..=height).contains(&up)
        {
            fox.item = None;
            if let Some(one) = self.take_one(id, animal.entity_id) {
                fox.take(one);
                self.entity_work.note(animal.entity_id, animal.chunk());
            }
            return None;
        }
        Some(Errand::along(at, Doing::Walks))
    }

    /// Goes to a bush with berries now and then and picks them.
    fn pick_berries(&mut self, fox: &mut Fox, animal: &Animal) -> Option<Errand> {
        if animal.is_baby() || !self.game_rules.is_on(GameRule::MobGriefing) {
            return None;
        }
        if fox.bush.is_none() {
            fox.looks_in = fox.looks_in.saturating_sub(1);
            if fox.looks_in > 0 {
                return None;
            }
            fox.looks_in = LOOKS_EVERY + self.random.next_int_bounded(LOOKS_LATER);
            let at = self.bush_near(animal.position)?;
            fox.bush = Some(Bush {
                at,
                waited: 0,
                left: GIVES_UP,
            });
        }
        let bush = fox.bush.as_mut()?;
        bush.left = bush.left.saturating_sub(1);
        let (at, left) = (bush.at, bush.left);
        let Some(age) = self.ripe_bush(at).filter(|_| left > 0) else {
            fox.bush = None;
            return None;
        };
        let place = [at.0, at.1, at.2].map(f64::from);
        let place = [place[0] + 0.5, place[1], place[2] + 0.5];
        if super::pets::distance(animal.position, place) > PICKS_BERRIES_WITHIN {
            if self.random.next_int_bounded(SNIFFS_SELDOM) == 0 {
                let voice = (animal.kind, animal.voice_type, false);
                self.play_voice(animal.position, voice, "sniff");
            }
            return Some(Errand::along(place, Doing::Walks));
        }
        bush.waited += 1;
        if bush.waited < WAITS {
            return Some(Errand::STAYS);
        }
        fox.bush = None;
        self.strip_bush(fox, at, age);
        None
    }

    /// Takes the berries off a bush: one into an empty mouth, the others fall.
    fn strip_bush(&mut self, fox: &mut Fox, at: Pos, age: u8) {
        let Ok(bare) = self.source.tables.state(&format!("{BUSH}1]")) else {
            return;
        };
        if !self.set_block(at, bare.id) {
            return;
        }
        let mut count = 1 + self.random.next_int_bounded(2) as u16 + u16::from(age == 3);
        let middle = [at.0, at.1, at.2].map(|part| f64::from(part) + 0.5);
        if fox.is_free()
            && let Ok(one) = ItemStack::try_new(BERRIES, 1, 64)
        {
            fox.take(one);
            count -= 1;
        }
        self.drop_item_stack(BERRIES, count, middle);
        let sound = "minecraft:block.sweet_berry_bush.pick_berries";
        self.play_sound_at(sound, middle, 1.0, 1.0, None);
    }

    /// The nearest bush around `position` with berries.
    fn bush_near(&self, position: [f64; 3]) -> Option<Pos> {
        let [x, y, z] = position.map(|part| part.floor() as i32);
        (-1..=1)
            .flat_map(|dy| (-SEARCH..=SEARCH).map(move |dx| (dx, dy)))
            .flat_map(|(dx, dy)| (-SEARCH..=SEARCH).map(move |dz| (x + dx, y + dy, z + dz)))
            .filter(|at| self.ripe_bush(*at).is_some())
            .min_by_key(|(at, _, to)| (at - x).pow(2) + (to - z).pow(2))
    }

    /// How old the bush at a place is, if it has berries.
    fn ripe_bush(&self, at: Pos) -> Option<u8> {
        let age = self.state_name_at(at)?.strip_prefix(BUSH)?;
        match age {
            "2]" => Some(2),
            "3]" => Some(3),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
