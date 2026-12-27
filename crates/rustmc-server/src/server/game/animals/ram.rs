//! How goats ram: up to a place in line with somebody, the head down, and at them.
//!
//! Why: a ram throws whoever stands on a ledge off it, and breaks horns on rock.
//! Done: the choice of whom and from where, the run, the push, and walls.
//! TODO: ravagers and wardens, which goats leave alone, once RustMC has them.
//!
//! Sources: about 200 rams on the official 26.3 server, 30 of them tick by tick
//! (docs/provenance/goats.md); `tags/block/snaps_goat_horn.json`.

use super::goats::{Act, Goat, ticks};
use super::pets::{Errand, distance};
use super::species::{Doing, VoiceType};
use super::{Animal, AnimalKind};
use crate::server::game::Game;
use crate::server::game::falling::split_state;
use crate::server::game::harm::Striker;
use crate::server::game::mobs::{Foe, FoeBody};
use crate::server::game::movement::room::Room;
use crate::vanilla::random::RandomSource;

/// How far away somebody may be.
const SEES: f64 = 16.0;
/// Whom it looks at, the nearest first.
const TRIES: usize = 4;
/// It starts so many blocks from their block.
const RUN_UP: i32 = 7;
/// So near its place it stands there.
const THERE: f64 = 0.35;
/// Ticks until it gives up to get there.
const GIVES_UP: u32 = 160;
/// Ticks for which it lowers its head.
const LOWERS: u32 = 21;
/// It runs so far beyond the middle of their block, for so many ticks at most.
const BEYOND: f64 = 1.0;
const LONGEST_RUN: u32 = 60;
/// Ticks between two rams, for goats that scream and for others.
const BREAK: [u32; 2] = [600, 6_000];
const SCREAMERS_BREAK: [u32; 2] = [100, 300];

/// The damage to health, and the push, of grown and of young ones.
const DAMAGE: f32 = 2.0;
const YOUNG_DAMAGE: f32 = 1.0;
const PUSH: f64 = 2.475;
const YOUNG_PUSH: f64 = 0.99;

const EVENT_LOWERS_HEAD: u8 = 58;
const EVENT_RAISES_HEAD: u8 = 59;
const BREAKS_HORNS: &str = "minecraft:snaps_goat_horn";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    /// It goes to where it starts, for so many ticks at most.
    GoesThere(u32),
    /// It lowers its head for so many more ticks.
    Lowers(u32),
    /// It has run for so many ticks.
    Runs(u32),
    /// It hit somebody and cannot stop at once.
    Coasts(u32),
}

/// A ram: at whom, from where, in which direction, and to where it goes.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Ram {
    at: Foe,
    start: [f64; 2],
    towards: [f64; 2],
    end: [f64; 2],
    stage: Stage,
}

impl Ram {
    /// Where it runs, if it does.
    pub fn runs(&self) -> Option<[f64; 2]> {
        matches!(self.stage, Stage::Runs(_) | Stage::Coasts(_)).then_some(self.towards)
    }

    /// Whether it is for somebody in the block of `feet`.
    fn is_for(&self, feet: [f64; 3]) -> bool {
        let [x, z] = [0, 1].map(|axis| self.end[axis] - self.towards[axis] * BEYOND);
        x.floor() == feet[0].floor() && z.floor() == feet[2].floor()
    }

    /// The part of its way from `position` that is left.
    fn left(&self, position: [f64; 3]) -> f64 {
        (self.end[0] - position[0]) * self.towards[0]
            + (self.end[1] - position[2]) * self.towards[1]
    }
}

/// Ticks until the next ram of a goat with this voice.
pub(super) fn any_break(voice: VoiceType, random: &mut RandomSource) -> u32 {
    ticks(random, breaks(voice))
}

fn breaks(voice: VoiceType) -> [u32; 2] {
    if voice == VoiceType::Screaming {
        SCREAMERS_BREAK
    } else {
        BREAK
    }
}

/// The four rams at `at` in the block of `feet`, the one that starts nearest to
/// `position` first.
fn rams_at(at: Foe, feet: [f64; 3], position: [f64; 3]) -> [Ram; 4] {
    let [x, z] = [feet[0], feet[2]].map(|part| part.floor() + 0.5);
    let mut rams = [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]].map(|[dx, dz]| Ram {
        at,
        start: [x - dx * f64::from(RUN_UP), z - dz * f64::from(RUN_UP)],
        towards: [dx, dz],
        end: [x + dx * BEYOND, z + dz * BEYOND],
        stage: Stage::GoesThere(GIVES_UP),
    });
    let away = |ram: &Ram| (ram.start[0] - position[0]).hypot(ram.start[1] - position[2]);
    rams.sort_by(|a, b| away(a).total_cmp(&away(b)));
    rams
}

impl Game {
    /// Finds somebody to ram and a place to start from.
    pub(super) fn look_for_somebody_to_ram(
        &mut self,
        goat: &mut Goat,
        animal: &Animal,
    ) -> Option<Errand> {
        let mut near = self.those_to_ram(animal.position, SEES);
        near.sort_unstable_by(|(_, a), (_, b)| {
            let [a, b] = [a, b].map(|body| distance(body.feet, animal.position));
            a.total_cmp(&b)
        });
        let ram = near
            .into_iter()
            .take(TRIES)
            .find_map(|(foe, body)| self.ram_at(foe, body.feet, animal));
        let Some(ram) = ram else {
            self.find_nobody(goat, animal);
            return None;
        };
        self.go_on_ramming(goat, animal, ram)
    }

    /// The nearest clear ram at a foe that stands at `feet`.
    fn ram_at(&self, foe: Foe, feet: [f64; 3], animal: &Animal) -> Option<Ram> {
        let is_level = (feet[1] - animal.position[1]).abs() < 1.0;
        let mut rams = rams_at(foe, feet, animal.position).into_iter();
        rams.find(|ram| is_level && self.is_clear_run(ram, animal))
    }

    /// Those whom goats ram, not farther than `range` away.
    fn those_to_ram(&self, from: [f64; 3], range: f64) -> Vec<(Foe, FoeBody)> {
        let is_near = |at: [f64; 3]| distance(at, from) <= range;
        let players = self.players.iter();
        let players = players.filter(|(_, player)| is_near(player.position));
        let players = players.map(|(id, _)| Foe::Player(*id));
        let animals = self.animals.values();
        let animals = animals.filter(|one| one.kind != AnimalKind::Goat && is_near(one.position));
        let animals = animals.map(|one| Foe::Animal(one.entity_id));
        let monsters = self.monsters.values().filter(|mob| is_near(mob.position));
        let monsters = monsters.map(|mob| Foe::Monster(mob.entity_id));
        players
            .chain(animals)
            .chain(monsters)
            .filter_map(|foe| Some((foe, self.body_of(foe)?)))
            .collect()
    }

    /// Whether a goat can run from the start of a ram to its end without a wall or a
    /// hole in its way.
    fn is_clear_run(&self, ram: &Ram, animal: &Animal) -> bool {
        let y = animal.position[1].floor() as i32;
        let height = animal.bounds().1.ceil() as i32;
        (0..RUN_UP).all(|along| {
            let [x, z] = [0, 1].map(|axis| {
                (ram.start[axis] + ram.towards[axis] * f64::from(along)).floor() as i32
            });
            self.is_solid_support(x, y - 1, z)
                && (0..height).all(|up| !self.is_solid_support(x, y + up, z))
        })
    }

    /// Goes on with a ram for a tick.
    pub(super) fn go_on_ramming(
        &mut self,
        goat: &mut Goat,
        animal: &Animal,
        mut ram: Ram,
    ) -> Option<Errand> {
        // Until it runs it follows those who move to another block.
        if ram.runs().is_none() {
            let feet = self.body_of(ram.at).map(|body| body.feet);
            let feet = feet.filter(|feet| distance(*feet, animal.position) <= SEES);
            let next = feet.and_then(|feet| {
                if ram.is_for(feet) {
                    Some(ram)
                } else {
                    self.ram_at(ram.at, feet, animal)
                }
            });
            let Some(next) = next else {
                self.find_nobody(goat, animal);
                return None;
            };
            ram = next;
        }
        let [x, y, z] = animal.position;
        let face = [ram.end[0], y + animal.eye_height(), ram.end[1]];
        let errand = match &mut ram.stage {
            Stage::GoesThere(left) => {
                *left -= 1;
                if (ram.start[0] - x).hypot(ram.start[1] - z) > THERE {
                    if *left == 0 {
                        self.find_nobody(goat, animal);
                        return None;
                    }
                    let start = [ram.start[0], y, ram.start[1]];
                    goat.act = Act::Rams(ram);
                    return Some(Errand::along(start, Doing::Follows));
                }
                ram.stage = Stage::Lowers(LOWERS);
                Errand::at(animal.position, face, None)
            }
            Stage::Lowers(left) => {
                self.broadcast_animal_event(animal.entity_id, EVENT_LOWERS_HEAD);
                *left -= 1;
                if *left == 0 {
                    ram.stage = Stage::Runs(0);
                    let voice = (animal.kind, animal.voice_type, animal.is_baby());
                    self.play_voice(animal.position, voice, "prepare_ram");
                }
                Errand::at(animal.position, face, None)
            }
            Stage::Runs(ticks) => {
                *ticks += 1;
                let ticks = *ticks;
                if self.hits_somebody(animal, ram.towards) {
                    self.impact(goat, animal);
                    ram.stage = Stage::Coasts(ticks);
                } else if ram.left(animal.position) <= 0.0 || ticks > LONGEST_RUN {
                    self.rest_from_ram(goat, animal);
                    return Some(Errand::STAYS);
                }
                Errand::STAYS
            }
            Stage::Coasts(ticks) => {
                *ticks += 1;
                let ticks = *ticks;
                if ram.left(animal.position) <= 0.0 || ticks > LONGEST_RUN {
                    return Some(Errand::STAYS);
                }
                Errand::STAYS
            }
        };
        goat.act = Act::Rams(ram);
        Some(errand)
    }

    /// Lets a goat that found nobody, or no way to them, wait a little.
    fn find_nobody(&mut self, goat: &mut Goat, animal: &Animal) {
        self.broadcast_animal_event(animal.entity_id, EVENT_RAISES_HEAD);
        goat.rams_in = breaks(animal.voice_type)[0];
    }

    /// Ends the run of a goat, which rams nobody for a while.
    fn rest_from_ram(&mut self, goat: &mut Goat, animal: &Animal) {
        self.broadcast_animal_event(animal.entity_id, EVENT_RAISES_HEAD);
        goat.rams_in = any_break(animal.voice_type, &mut self.random);
    }

    /// Ends the run of a goat against somebody or a hard wall.
    fn impact(&mut self, goat: &mut Goat, animal: &Animal) {
        let voice = (animal.kind, animal.voice_type, animal.is_baby());
        self.play_voice(animal.position, voice, "ram_impact");
        self.rest_from_ram(goat, animal);
    }

    /// Throws whoever is in the way of a goat back. Returns whether there was somebody.
    fn hits_somebody(&mut self, animal: &Animal, towards: [f64; 2]) -> bool {
        let (half_width, height) = animal.bounds();
        let body = Room::of_body(animal.position, half_width, height);
        let near = self.those_to_ram(animal.position, SEES);
        let hit = near.into_iter().find(|(_, other)| {
            body.overlaps(&Room::of_body(other.feet, other.half_width, other.height))
        });
        let Some((foe, _)) = hit else {
            return false;
        };
        let (damage, push) = if animal.is_baby() {
            (YOUNG_DAMAGE, YOUNG_PUSH)
        } else {
            (DAMAGE, PUSH)
        };
        let who = (
            Striker::goat(animal.entity_id, animal.position),
            animal.kind.display_name(),
        );
        self.ram_foe(foe, damage, who, towards.map(|part| part * push));
        true
    }

    /// Lets a goat that ran into a wall stop, and lose a horn if the wall is hard.
    pub(super) fn run_into_wall(&mut self, animal: &mut Animal) {
        let Some(mut goat) = animal.goat.take() else {
            return;
        };
        if let Act::Rams(Ram {
            towards: [dx, dz],
            stage: stage @ (Stage::Runs(_) | Stage::Coasts(_)),
            ..
        }) = std::mem::take(&mut goat.act)
        {
            let [x, y, z] = animal.position;
            let ahead = animal.bounds().0 + 0.5;
            let [x, y, z] = [x + dx * ahead, y, z + dz * ahead].map(|part| part.floor() as i32);
            let is_hard = (y..y + 2).any(|y| {
                let block = split_state(self.state_name_at((x, y, z)).unwrap_or_default()).0;
                self.block_tags.contains(BREAKS_HORNS, block)
            });
            match stage {
                Stage::Runs(_) if is_hard => {
                    self.impact(&mut goat, animal);
                    if !animal.is_baby() {
                        self.break_a_horn(&mut goat, animal);
                    }
                }
                Stage::Runs(_) => self.rest_from_ram(&mut goat, animal),
                _ => {}
            }
        }
        animal.goat = Some(goat);
    }
}

#[cfg(test)]
mod tests;
