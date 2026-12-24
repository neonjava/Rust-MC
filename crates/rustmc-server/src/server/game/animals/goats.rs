//! Goats: horns, screamers, milk, and what they keep in world files.
//!
//! Why: goats live on mountains, where they jump from rock to rock and ram whoever stands
//! still, and their horns are instruments.
//! Done: new ones that scream or lack a horn, what the young inherit, a horn that breaks
//! off, and the ticks until they ram or jump again. How they ram is in `ram`, how they
//! jump in `vault`.
//! TODO: horns that players blow.
//!
//! Sources: goats watched on the official 26.3 server (docs/provenance/goats.md);
//! `tags/instrument/{regular,screaming}_goat_horns.json`.

use std::collections::BTreeMap;

use super::pets::Errand;
use super::ram::Ram;
use super::species::VoiceType;
use super::vault::Vault;
use super::{Animal, AnimalKind};
use crate::item::{ItemComponents, ItemStack};
use crate::server::game::Game;
use crate::storage::nbt::Tag;
use crate::vanilla::random::RandomSource;

const SCREAMS: &str = "IsScreamingGoat";
const LEFT_HORN: &str = "HasLeftHorn";
const RIGHT_HORN: &str = "HasRightHorn";
const BRAIN: &str = "Brain";
const MEMORIES: &str = "memories";
const VALUE: &str = "value";
const RAMS_IN: &str = "minecraft:ram_cooldown_ticks";
const JUMPS_IN: &str = "minecraft:long_jump_cooling_down";

/// In 100 new ones so many scream, and one in ten grown ones lacks a horn.
const SCREAMERS: u32 = 2;
const LACKS_HORN_SELDOM: u32 = 10;

const HORN: &str = "minecraft:goat_horn";
/// The instrument that a horn has if it names none.
const USUAL: &str = "minecraft:ponder_goat_horn";
const CALM_HORNS: [&str; 4] = [
    USUAL,
    "minecraft:sing_goat_horn",
    "minecraft:seek_goat_horn",
    "minecraft:feel_goat_horn",
];
const SCREAMING_HORNS: [&str; 4] = [
    "minecraft:admire_goat_horn",
    "minecraft:call_goat_horn",
    "minecraft:yearn_goat_horn",
    "minecraft:dream_goat_horn",
];

/// What a goat is about.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) enum Act {
    #[default]
    Nothing,
    Rams(Ram),
    Jumps(Vault),
}

/// What only goats have.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Goat {
    /// Whether it has its left and its right horn.
    pub horns: [bool; 2],
    pub act: Act,
    /// Ticks until it looks for somebody to ram, and for a place to jump to.
    pub rams_in: u32,
    pub jumps_in: u32,
    /// Whether viewers saw it jump, so that they must hear that it stands again.
    pub was_in_the_air: bool,
}

/// The memories that a goat of the official server has.
fn memory(tags: &BTreeMap<String, Tag>, name: &str) -> Option<u32> {
    let kept = tags.get(BRAIN)?.get(MEMORIES)?.get(name)?.get(VALUE)?;
    u32::try_from(kept.as_i32()?).ok()
}

/// The compound `name` in `tags`, which stays what it was apart from what is put in.
fn within<'a>(tags: &'a mut BTreeMap<String, Tag>, name: &str) -> &'a mut BTreeMap<String, Tag> {
    let tag = tags.entry(name.to_owned()).or_insert(Tag::Byte(0));
    if !matches!(tag, Tag::Compound(_)) {
        *tag = Tag::Compound(BTreeMap::new());
    }
    match tag {
        Tag::Compound(all) => all,
        _ => unreachable!("it was just made one"),
    }
}

impl Goat {
    pub fn read(kind: AnimalKind, tags: &BTreeMap<String, Tag>) -> Option<Self> {
        let has = |name: &str| tags.get(name).and_then(Tag::as_i32) != Some(0);
        (kind == AnimalKind::Goat).then(|| Self {
            horns: [LEFT_HORN, RIGHT_HORN].map(has),
            act: Act::Nothing,
            rams_in: memory(tags, RAMS_IN).unwrap_or(0),
            jumps_in: memory(tags, JUMPS_IN).unwrap_or(0),
            was_in_the_air: false,
        })
    }

    pub fn write(&self, screams: bool, tags: &mut BTreeMap<String, Tag>) {
        for (name, is) in [
            (SCREAMS, screams),
            (LEFT_HORN, self.horns[0]),
            (RIGHT_HORN, self.horns[1]),
        ] {
            tags.insert(name.to_owned(), Tag::Byte(i8::from(is)));
        }
        let memories = within(within(tags, BRAIN), MEMORIES);
        for (name, ticks) in [(RAMS_IN, self.rams_in), (JUMPS_IN, self.jumps_in)] {
            let value = Tag::Int(i32::try_from(ticks).unwrap_or(i32::MAX));
            within(memories, name).insert(VALUE.to_owned(), value);
        }
    }

    /// Forgets what it was about, since something hurt it.
    pub fn startle(&mut self) {
        self.act = Act::Nothing;
    }

    /// The direction in which it runs at somebody, if it does.
    pub fn runs(&self) -> Option<[f64; 2]> {
        match &self.act {
            Act::Rams(ram) => ram.runs(),
            _ => None,
        }
    }

    pub fn is_in_the_air(&self) -> bool {
        matches!(&self.act, Act::Jumps(vault) if vault.is_in_the_air())
    }
}

/// The voice of the goat that `tags` tell of.
pub(super) fn voice_of(tags: &BTreeMap<String, Tag>) -> VoiceType {
    let screams = tags.get(SCREAMS).and_then(Tag::as_i32) == Some(1);
    if screams {
        VoiceType::Screaming
    } else {
        VoiceType::Classic
    }
}

/// Ticks from `least` to `most`.
pub(super) fn ticks(random: &mut RandomSource, [least, most]: [u32; 2]) -> u32 {
    least + random.next_int_bounded(most - least + 1)
}

impl Game {
    /// Lets a new goat scream now and then, or lack a horn.
    pub(super) fn dress_goat(&mut self, id: i32) {
        let Some(animal) = self.animals.get_mut(&id) else {
            return;
        };
        let is_grown = !animal.is_baby();
        let Some(goat) = &mut animal.goat else {
            return;
        };
        if self.random.next_int_bounded(100) < SCREAMERS {
            animal.voice_type = VoiceType::Screaming;
        }
        if is_grown && self.random.next_int_bounded(LACKS_HORN_SELDOM) == 0 {
            goat.horns[usize::from(self.random.next_bool())] = false;
        }
        goat.rams_in = super::ram::any_break(animal.voice_type, &mut self.random);
        goat.jumps_in = super::vault::break_after_a_jump(&mut self.random);
    }

    /// Gives a young goat the voice of a parent, and both horns.
    pub(super) fn inherit_from_goats(&mut self, young: i32, parents: [i32; 2]) {
        let parent = parents[usize::from(self.random.next_bool())];
        let Some(voice) = self.animals.get(&parent).map(|parent| parent.voice_type) else {
            return;
        };
        let Some(animal) = self.animals.get_mut(&young) else {
            return;
        };
        let Some(goat) = &mut animal.goat else {
            return;
        };
        goat.horns = [true; 2];
        goat.rams_in = super::ram::any_break(voice, &mut self.random);
        animal.voice_type = voice;
        animal.meta_dirty = true;
    }

    /// What a goat does now that other animals do not; none if nothing. It begins with
    /// nothing new while it is `busy`.
    pub(super) fn goat_errand(&mut self, animal: &mut Animal, busy: bool) -> Option<Errand> {
        let mut goat = animal.goat.take()?;
        let was_in_the_air = goat.is_in_the_air();
        goat.rams_in = goat.rams_in.saturating_sub(1);
        goat.jumps_in = goat.jumps_in.saturating_sub(1);
        let errand = match std::mem::take(&mut goat.act) {
            Act::Rams(ram) => self.go_on_ramming(&mut goat, animal, ram),
            Act::Jumps(vault) => self.go_on_jumping(&mut goat, animal, vault),
            Act::Nothing if busy || !animal.on_ground || animal.in_love_ticks > 0 => None,
            Act::Nothing if goat.rams_in == 0 => self.look_for_somebody_to_ram(&mut goat, animal),
            Act::Nothing if goat.jumps_in == 0 => self.look_for_a_jump(&mut goat, animal),
            Act::Nothing => None,
        };
        let is_in_the_air = goat.is_in_the_air();
        goat.was_in_the_air |= is_in_the_air;
        animal.meta_dirty |= was_in_the_air != is_in_the_air;
        animal.goat = Some(goat);
        errand
    }

    /// Lets a horn of a goat fall, if it has one.
    pub(super) fn break_a_horn(&mut self, goat: &mut Goat, animal: &mut Animal) {
        let which = match goat.horns {
            [false, false] => return,
            [true, true] => usize::from(self.random.next_bool()),
            [left, _] => usize::from(!left),
        };
        let horns = if animal.voice_type == VoiceType::Screaming {
            SCREAMING_HORNS
        } else {
            CALM_HORNS
        };
        let instrument = horns[self.random.next_int_bounded(horns.len() as u32) as usize];
        let most = self.items.max_stack(HORN).unwrap_or(1);
        let Ok(horn) = ItemStack::try_new(HORN, 1, most) else {
            return;
        };
        let names = (instrument != USUAL).then_some(instrument);
        let components = names.map_or(Ok(ItemComponents::default()), |name| {
            ItemComponents::default().with_instrument(name)
        });
        let Ok(components) = components else {
            return;
        };
        let Ok(horn) = horn.with_components(components) else {
            return;
        };
        goat.horns[which] = false;
        animal.meta_dirty = true;
        self.spawn_entity_drop(horn, animal.position);
        let sound = "minecraft:entity.goat.horn_break";
        self.play_animal_sound(animal.position, sound, 1.0, 1.0);
    }
}

#[cfg(test)]
mod tests;
