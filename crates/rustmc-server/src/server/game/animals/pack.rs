//! Wolves in a fight: whom they bite and for whom, their hunts, begging, and shaking
//! off water.
//!
//! Why: hitting one wild wolf brings the whole pack, and a tame one stands up for its
//! owner. That is why players keep them, and why they leave wild ones alone.
//! Done: anger and how long it lasts, the pack, fights for the owner, hunting sheep,
//! rabbits, foxes and skeletons, the leap, and how they stay with a foe who steps aside.
//! TODO: young turtles, which wolves hunt as well.
//!
//! Sources: wild and tame wolves that were struck, whose owner fought and was struck, on
//! the official 26.3 server (docs/provenance/wolves.md).

use super::pets::{Errand, Person, distance, nearest};
use super::species::Doing;
use super::wolves::Wolf;
use super::{Animal, AnimalKind};
use crate::server::game::Game;
use crate::server::game::combat::Difficulty;
use crate::server::game::dying::Beast;
use crate::server::game::harm::Striker;
use crate::server::game::mobs::{Feared, Foe, FoeBody, Gaze, LEAP_UP, Manner, Turn, leap_towards};
use crate::server::game::monsters::MonsterKind;

/// How far a wolf calls the others of its pack: to the sides, and up and down.
const CALLS: [f64; 2] = [16.0, 10.0];
/// It stays angry for so many ticks at least, and fewer than so many more. This begins anew in
/// every tick in which it has a foe.
const ANGRY: u32 = 400;
const ANGRY_MORE: u32 = 381;
/// For how many ticks it keeps a foe that it does not see: one that struck it, any other, an
/// animal that it hunts, and a skeleton.
const KEEPS_STRIKER: u32 = 300;
const KEEPS: u32 = 60;
const KEEPS_PREY: u32 = 0;
const KEEPS_SKELETON: u32 = u32::MAX;

/// How far it goes after a foe.
const SEES: f64 = 16.0;
/// In one of how many ticks it looks for a foe, and at how many of them.
const LOOKS_SELDOM: u32 = 10;
const SIGHT_LINES: usize = 4;
/// The gap between two bodies over which it bites, how hard, how it pushes, and ticks
/// between two bites.
const REACH: f64 = 0.83;
const DAMAGE: f32 = 4.0;
const PUSH: f64 = 0.4;
const BITES_EVERY: u32 = 20;
/// Ticks until one that a leap took to its foe looks whether it can come nearer.
const STEPS_UP_AFTER: u32 = 6;

/// How near its owner it comes when it follows.
const FOLLOWS_TO: f64 = 2.0;
/// How near somebody with a treat has to be, and ticks until it notices them.
const BEGS_WITHIN: f64 = 8.0;
const NOTICES: u32 = 40;
/// Entity Event: it shakes off water.
const EVENT_SHAKES: u8 = 8;
/// At most so many blows are remembered in a tick.
const BLOWS: usize = 256;

/// Somebody struck somebody, by their entities.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::server::game) struct Blow {
    pub attacker: i32,
    pub victim: i32,
}

/// What is left of the damage of a bite to a player.
fn bite(damage: f32, difficulty: Difficulty) -> f32 {
    match difficulty {
        Difficulty::Peaceful => 0.0,
        Difficulty::Easy => (damage / 2.0 + 1.0).min(damage),
        Difficulty::Normal => damage,
        Difficulty::Hard => damage * 1.5,
    }
}

impl Game {
    /// Remembers a blow until the wolves hear of it.
    pub(in crate::server::game) fn note_blow(&mut self, attacker: i32, victim: i32) {
        if self.blows.len() < BLOWS {
            self.blows.push(Blow { attacker, victim });
        }
    }

    /// Lets wolves take sides in the blows since the last tick.
    pub(super) fn hear_blows(&mut self) {
        let blows = std::mem::take(&mut self.blows);
        let takes_sides = |animal: &Animal| animal.wolf.is_some() || animal.fox.is_some();
        if blows.is_empty() || !self.animals.values().any(takes_sides) {
            return;
        }
        for blow in blows {
            self.take_sides(blow);
            self.stand_by_friends(blow);
        }
    }

    fn take_sides(&mut self, Blow { attacker, victim }: Blow) {
        let uuid_of = |entity: i32| {
            let mut players = self.players.values();
            let player = players.find(|player| player.entity_id == entity);
            player.map(|player| player.profile.uuid)
        };
        let (striker, struck) = (uuid_of(attacker), uuid_of(victim));
        let (Some(attacker_foe), victim_foe) = (self.foe_called(attacker), self.foe_called(victim))
        else {
            return;
        };
        // The pack of a wolf that was struck: whose it is, and where.
        let pack = self.animals.get(&victim).and_then(|animal| {
            let wolf = animal.wolf.as_ref()?;
            Some((wolf.pet.owner, animal.position))
        });
        let mut angry = Vec::new();
        for (id, animal) in self.animals.iter().filter(|(_, animal)| animal.is_alive()) {
            let Some(wolf) = &animal.wolf else {
                continue;
            };
            let owner = wolf.pet.owner;
            let is_near = |place: [f64; 3]| {
                let [dx, dy, dz] =
                    [0, 1, 2].map(|axis| (place[axis] - animal.position[axis]).abs());
                dx <= CALLS[0] && dz <= CALLS[0] && dy <= CALLS[1]
            };
            let is_called = pack.is_some_and(|(of, place)| of == owner && is_near(place));
            let foe = if *id == victim || is_called && !wolf.pet.sits {
                // It never bites its owner.
                (owner.is_none() || owner != striker).then_some(attacker_foe)
            } else if owner.is_none() || wolf.pet.sits {
                None
            } else if owner == struck {
                Some(attacker_foe)
            } else if owner == striker {
                victim_foe
            } else {
                None
            };
            let is_enemy = |foe: &Foe| *id == victim || is_called || self.is_enemy(owner, *foe);
            if let Some(foe) = foe.filter(is_enemy).filter(|foe| *foe != Foe::Animal(*id)) {
                angry.push((*id, foe));
            }
        }
        let stands_up = self.animals.get_mut(&victim);
        if let Some(animal) = stands_up
            && let Some(wolf) = &mut animal.wolf
            && wolf.pet.sits
        {
            wolf.pet.sits = false;
            animal.meta_dirty = true;
        }
        for (id, foe) in angry {
            let animal = self.animals.get_mut(&id);
            if let Some(wolf) = animal.and_then(|animal| animal.wolf.as_mut()) {
                let keeps = if id == victim { KEEPS_STRIKER } else { KEEPS };
                wolf.turn_on(foe, keeps);
            }
        }
    }

    /// Whether a wolf of `owner` fights `foe` for them: no creepers, and no pets of theirs.
    fn is_enemy(&self, owner: Option<[u8; 16]>, foe: Foe) -> bool {
        match foe {
            Foe::Player(id) => {
                let player = self.players.get(&id);
                player.is_some_and(|player| Some(player.profile.uuid) != owner)
            }
            Foe::Monster(id) => {
                let mob = self.monsters.get(&id);
                mob.is_some_and(|mob| mob.kind != MonsterKind::Creeper)
            }
            Foe::Animal(id) => self.animals.get(&id).is_some_and(|animal| {
                let cat = animal.cat.as_ref().and_then(|cat| cat.pet.owner);
                let wolf = animal.wolf.as_ref().and_then(|wolf| wolf.pet.owner);
                cat.or(wolf).is_none_or(|theirs| Some(theirs) != owner)
            }),
        }
    }

    /// What a wolf does now that other animals do not; none if nothing.
    pub(super) fn wolf_errand(&mut self, animal: &mut Animal, people: &[Person]) -> Option<Errand> {
        let mut wolf = animal.wolf.take()?;
        let before = (
            wolf.begs,
            wolf.angry_until,
            std::mem::take(&mut animal.charges),
        );
        wolf.bites_in = wolf.bites_in.saturating_sub(1);
        self.shake_off(&mut wolf, animal);
        self.beg(&mut wolf, animal, people);
        let errand = self.pack_errand(&mut wolf, animal, people);
        animal.meta_dirty |= (wolf.begs, wolf.angry_until, animal.charges) != before;
        animal.charged |= animal.charges;
        wolf.was_angry |= wolf.angry_until.is_some();
        wolf.begged |= wolf.begs;
        animal.wolf = Some(wolf);
        errand
    }

    fn pack_errand(
        &mut self,
        wolf: &mut Wolf,
        animal: &mut Animal,
        people: &[Person],
    ) -> Option<Errand> {
        let is_over = wolf.angry_until.is_some_and(|until| self.tick >= until);
        let is_gone = |foe| self.body_of(foe).is_none();
        if is_over || wolf.foe.or(wolf.grudge).is_some_and(is_gone) {
            wolf.calm_down();
        }
        if wolf.pet.sits && wolf.foe.is_none() {
            animal.mind.pursuit.idles();
            return Some(Errand::STAYS);
        }
        if wolf.foe.is_none() && self.random.next_int_bounded(LOOKS_SELDOM) == 0 {
            self.choose_foe(wolf, animal);
        }
        if let Some((foe, body)) = self.kept_foe(wolf, animal) {
            let ticks = ANGRY + self.random.next_int_bounded(ANGRY_MORE);
            wolf.angry_until = Some(self.tick + u64::from(ticks));
            let errand = self.go_for(wolf, animal, (foe, body));
            if errand.is_some() {
                return errand;
            }
        } else {
            animal.mind.pursuit.idles();
        }
        let owner = wolf.pet.owner?;
        let owner = people.iter().find(|person| person.uuid == owner)?;
        self.follow(&mut wolf.pet, animal, owner.feet, FOLLOWS_TO)
    }

    /// Looks for the player it is angry with, or for prey.
    fn choose_foe(&mut self, wolf: &mut Wolf, animal: &Animal) {
        let angry_with = wolf.grudge.filter(|foe| {
            let body = self.body_of(*foe);
            body.is_some_and(|body| self.is_foe_in_sight(animal, &body))
        });
        if let Some(foe) = angry_with {
            wolf.turn_on(foe, KEEPS);
        } else if !animal.is_baby()
            && animal.in_love_ticks == 0
            && let Some(foe) = self.look_for_game(wolf, animal)
        {
            let keeps = match foe {
                Foe::Monster(_) => KEEPS_SKELETON,
                _ => KEEPS_PREY,
            };
            wolf.turn_on(foe, keeps);
        }
    }

    fn is_foe_in_sight(&mut self, animal: &Animal, body: &FoeBody) -> bool {
        let [x, y, z] = animal.position;
        distance(body.feet, animal.position) <= SEES
            && self.is_line_free([x, y + animal.eye_height(), z], body.face())
    }

    /// The foe of a wolf. It forgets one that is too far away, or was hidden for too long.
    fn kept_foe(&mut self, wolf: &mut Wolf, animal: &Animal) -> Option<(Foe, FoeBody)> {
        let foe = wolf.foe?;
        let body = self.body_of(foe)?;
        wolf.unseen = if self.is_foe_in_sight(animal, &body) {
            0
        } else {
            wolf.unseen.saturating_add(1)
        };
        if distance(body.feet, animal.position) > SEES || wolf.unseen > wolf.keeps {
            wolf.foe = None;
            return None;
        }
        Some((foe, body))
    }

    /// What a wolf does about its foe; none while it only waits until it sets off.
    fn go_for(
        &mut self,
        wolf: &mut Wolf,
        animal: &mut Animal,
        (foe, body): (Foe, FoeBody),
    ) -> Option<Errand> {
        if !animal.mind.pursuit.is_on() && !animal.mind.lands {
            // In the tick of a leap it does not set off.
            self.may_leap(animal, body.feet, LEAP_UP);
        }
        let turn = self.keeps_up(animal, body.feet);
        let is_on = animal.mind.pursuit.is_on();
        let errand = (is_on || animal.mind.lands).then(|| {
            let does = (is_on && turn != Turn::Rests).then_some(Doing::Walks);
            let does = (does, turn == Turn::Goes);
            self.fight(&mut wolf.bites_in, animal, (foe, body, DAMAGE), does)
        });
        if animal.mind.leaps {
            // The leap ends its way.
            animal.mind.pursuit.leaps();
            animal.route = None;
        }
        animal.charges = animal.mind.pursuit.is_on();
        errand
    }

    /// Whether a wolf goes on towards its foe at `feet`. It sets off to the beat of a second,
    /// and stands for a while once it was there.
    fn keeps_up(&mut self, animal: &mut Animal, feet: [f64; 3]) -> Turn {
        let cannot_go = animal.mind.lands
            || animal.mind.leaps
            || !animal.on_ground && !self.is_fluid_at(animal.position);
        if animal.halts > 0 {
            animal.halts -= 1;
            return Turn::Rests;
        }
        if let Some(route) = animal.route.as_ref().filter(|route| route.has_led_to(feet)) {
            if route.leads_nowhere() {
                animal.route = None;
                animal.halts = STEPS_UP_AFTER;
                return Turn::Rests;
            }
            animal
                .mind
                .pursuit
                .ends(Manner::Stands, feet, &mut self.random);
        }
        let hunt = &mut animal.mind.pursuit;
        let turn = hunt.turn(Manner::Stands, (feet, cannot_go), &mut self.random);
        if turn == Turn::SetsOff {
            // The old way ended here, also if its foe is where it was.
            animal.route = None;
        }
        turn
    }

    /// Bites a foe. Returns whether it was hurt.
    pub(super) fn bite(&mut self, foe: Foe, damage: f32, who: (Striker, Beast)) -> bool {
        let damage = match foe {
            Foe::Player(_) => bite(damage, self.difficulty),
            _ => damage,
        };
        self.strike_foe(foe, damage, who, PUSH)
    }

    /// Goes at a foe, leaps and bites for `damage`, if there are no more ticks until it
    /// can. It goes on as `does` says, and may leap if `leaps`.
    pub(super) fn fight(
        &mut self,
        bites_in: &mut u32,
        animal: &mut Animal,
        (foe, body, damage): (Foe, FoeBody, f32),
        (does, leaps): (Option<Doing>, bool),
    ) -> Errand {
        animal.charges = does.is_some();
        let (half_width, height) = animal.bounds();
        let gap = half_width + body.half_width + REACH;
        let [dx, dy, dz] = [0, 1, 2].map(|axis| body.feet[axis] - animal.position[axis]);
        let is_level = (-body.height..=height).contains(&dy);
        let reaches = dx.abs() <= gap && dz.abs() <= gap && is_level;
        let face = body.face();
        if reaches && *bites_in == 0 && !animal.mind.leaps {
            let [x, y, z] = animal.position;
            if self.is_line_free([x, y + animal.eye_height(), z], face) {
                *bites_in = BITES_EVERY;
                let who = (
                    Striker::mob(animal.entity_id, animal.position),
                    animal.beast(),
                );
                self.show_mob_swing(animal.entity_id);
                self.bite(foe, damage, who);
            }
        }
        if leaps {
            self.may_leap(animal, body.feet, LEAP_UP);
        }
        Errand::at(body.feet, face, does).until_the_way_ends()
    }

    /// Lets an animal on the ground leap at somebody at `feet`, now and then.
    pub(super) fn may_leap(&mut self, animal: &mut Animal, feet: [f64; 3], up: f64) {
        if !animal.on_ground {
            return;
        }
        let (at, velocity) = (animal.position, animal.velocity);
        if let Some(leap) = leap_towards(at, velocity, (feet, up), &mut self.random) {
            animal.velocity = leap;
            animal.mind.jolted = true;
            animal.mind.leaps = true;
        }
    }

    /// The nearest sheep, rabbit, fox or skeleton in sight. Tame wolves only hunt skeletons.
    fn look_for_game(&mut self, wolf: &Wolf, animal: &Animal) -> Option<Foe> {
        let away = |at: [f64; 3]| distance(at, animal.position);
        let sheep = self.animals.values().filter(|prey| {
            !wolf.is_tame()
                && matches!(
                    prey.kind,
                    AnimalKind::Sheep | AnimalKind::Rabbit | AnimalKind::Fox
                )
                && prey.is_alive()
        });
        let sheep = sheep.map(|prey| {
            (
                Foe::Animal(prey.entity_id),
                prey.position,
                prey.eye_height(),
            )
        });
        let bony = self.monsters.values();
        let bony = bony.filter(|mob| mob.kind.is_skeleton() && mob.is_alive());
        let bony = bony.map(|mob| (Foe::Monster(mob.entity_id), mob.position, mob.bounds().1));
        let mut near: Vec<_> = sheep
            .chain(bony)
            .filter(|(_, at, _)| away(*at) <= SEES)
            .collect();
        near.sort_unstable_by(|a, b| away(a.1).total_cmp(&away(b.1)));
        let [x, y, z] = animal.position;
        let eyes = [x, y + animal.eye_height(), z];
        near.into_iter()
            .take(SIGHT_LINES)
            .find(|(_, [x, y, z], high)| self.is_line_free(eyes, [*x, y + high, *z]))
            .map(|(foe, ..)| foe)
    }

    /// Lets it look at somebody with a bone or meat and tilt its head.
    fn beg(&mut self, wolf: &mut Wolf, animal: &mut Animal, people: &[Person]) {
        let holder = nearest(people, animal.position, |person| person.has_treat)
            .filter(|(_, away)| *away <= BEGS_WITHIN && wolf.foe.is_none());
        let Some((person, _)) = holder else {
            (wolf.begs, wolf.notices_in) = (false, 0);
            return;
        };
        if !wolf.begs {
            if wolf.notices_in == 0 {
                wolf.notices_in = 1 + self.random.next_int_bounded(NOTICES);
            }
            wolf.notices_in -= 1;
            wolf.begs = wolf.notices_in == 0;
        }
        if wolf.begs {
            animal.mind.look.start(Gaze::Player(person.id), 1);
        }
    }

    /// Lets a wolf that got out of the water shake itself.
    fn shake_off(&mut self, wolf: &mut Wolf, animal: &Animal) {
        let [x, y, z] = animal.position.map(|part| part.floor() as i32);
        if self.is_wet_at(animal.position) || self.rains_at((x, y, z)) {
            wolf.is_wet = true;
        } else if wolf.is_wet && animal.on_ground {
            wolf.is_wet = false;
            self.broadcast_animal_event(animal.entity_id, EVENT_SHAKES);
            let voice = (animal.kind, animal.voice_type, animal.is_baby());
            self.play_voice(animal.position, voice, "shake");
        }
    }

    /// Where wolves are, which skeletons fear.
    pub(in crate::server::game) fn feared_wolves(&self) -> Feared {
        let mut feared = Feared::default();
        let wolves = self.animals.values();
        for wolf in wolves.filter(|animal| animal.wolf.is_some() && animal.is_alive()) {
            feared.add(wolf.position);
        }
        feared
    }
}

/// What a wolf says when it is not hurt: it growls while it is angry, whines when a
/// tame one is weak, and pants now and then.
pub(super) fn call_of(wolf: &Wolf, health: f32, pants: bool) -> &'static str {
    /// Below this a tame wolf whines.
    const WEAK: f32 = 20.0;
    if wolf.angry_until.is_some() {
        "growl"
    } else if !pants {
        "ambient"
    } else if wolf.is_tame() && health < WEAK {
        "whine"
    } else {
        "pant"
    }
}

#[cfg(test)]
mod tests;
