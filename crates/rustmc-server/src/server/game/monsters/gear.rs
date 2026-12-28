//! What monsters hold and wear.
//!
//! Why: a zombie with a sword hits harder and one with a helmet walks by day, so players
//! have to see it, and it has to count.
//! Done: what new monsters get; armor against blows, weapons in blows, headgear against the
//! sun; what they leave; what they wear in saved worlds.
//! TODO: monsters that pick items up; enchanted gear; the tridents of new drowned, which
//! would need to throw them; blows with a spear.
//!
//! Sources: 2,000 to 3,000 new monsters of each kind on each difficulty, blows, sunlight and
//! 830 deaths on the official Java 26.3 server (docs/provenance/monster-gear.md);
//! minecraft.wiki `Drowned` (what new ones hold).

use std::collections::BTreeMap;

use super::afflict::danger;
use super::kinds::{Family, MonsterKind};
use super::packets::monster_event;
use crate::item::ItemStack;
use crate::server::game::Game;
use crate::server::game::appearance::EquipmentEntry;
use crate::server::game::attributes::{Attribute, Operation};
use crate::server::game::combat::Difficulty;
use crate::server::items::ItemTable;
use crate::storage::items::{read_stack, stack_tag};
use crate::storage::nbt::{Tag, compound};
use crate::vanilla::random::RandomSource;
use crate::world::container::EquipmentSlot;

/// The tags with what a mob holds and wears, and how likely it leaves each thing.
pub(super) const EQUIPMENT: &str = "equipment";
const DROP_CHANCES: &str = "drop_chances";

/// The slots by their numbers in `Set Equipment`: their names in files, and where players
/// wear what goes there.
const SLOTS: [(&str, Option<EquipmentSlot>); 6] = [
    ("mainhand", None),
    ("offhand", Some(EquipmentSlot::OffHand)),
    ("feet", Some(EquipmentSlot::Feet)),
    ("legs", Some(EquipmentSlot::Legs)),
    ("chest", Some(EquipmentSlot::Chest)),
    ("head", Some(EquipmentSlot::Head)),
];
const MAIN_HAND: u8 = 0;
const HEAD: u8 = 5;
/// `Entity Event`: what it had on its head broke.
const EVENT_HEAD_BREAKS: u8 = 49;

const BOW: &str = "minecraft:bow";
/// The chance that something falls when a player killed its owner.
const USUAL_CHANCE: f32 = 0.085;
/// What has a greater chance than this falls as it is, whoever killed its owner.
const SURE: f32 = 1.0;

/// The chance that a new zombie holds a weapon, and how many parts of six are each.
const ARMED: f32 = 0.01;
const ARMED_ON_HARD: f32 = 0.05;
const WEAPONS: [(&str, u32); 3] = [
    ("minecraft:iron_sword", 1),
    ("minecraft:iron_spear", 1),
    ("minecraft:iron_shovel", 4),
];
/// The chances that a new drowned holds a fishing rod, and a shell in the other hand.
const FISHES: f32 = 0.0375;
const HAS_SHELL: f32 = 0.03;
/// The chance of armor in the most dangerous world, and that another piece follows.
const ARMORED: f64 = 0.15;
const ANOTHER: f32 = 0.75;
const ANOTHER_ON_HARD: f32 = 0.9;
/// The danger from which on there is armor, and how much more makes it most likely.
const DANGER_FROM: f64 = 2.0;
const DANGER_RANGE: f64 = 2.0;
/// What armor is made of, from the worst to the best: one of the first three, and a few
/// times a small chance of the next better.
const MATERIALS: [&str; 6] = [
    "leather",
    "copper",
    "golden",
    "chainmail",
    "iron",
    "diamond",
];
const USUAL_MATERIALS: u32 = 3;
const BETTER: f32 = 0.095;
const TRIES: u32 = 3;
/// The pieces in the order in which it gets them.
const PIECES: [(&str, &str); 4] = [
    ("head", "helmet"),
    ("chest", "chestplate"),
    ("legs", "leggings"),
    ("feet", "boots"),
];

/// One thing a monster holds or wears.
#[derive(Debug, Clone, PartialEq)]
struct Worn {
    slot: u8,
    stack: ItemStack,
    /// How likely it falls.
    chance: f32,
}

/// All that a monster holds and wears.
#[derive(Debug, Clone, Default, PartialEq)]
pub(in crate::server::game) struct Gear {
    worn: Vec<Worn>,
    /// Whether those who see it do not know yet that its hat wore out a little, or broke.
    pub hat_changed: bool,
}

impl Gear {
    /// What one of a `kind` with these tags has. Items that RustMC does not know stay in the
    /// tags. Who shoots always has a bow.
    pub fn of(kind: MonsterKind, tags: &BTreeMap<String, Tag>, items: &ItemTable) -> Self {
        let within = |all: &str, name: &str| tags.get(all).and_then(|all| all.get(name));
        let max_stack = |item: &str| items.max_stack(item);
        let mut worn: Vec<_> = (0..)
            .zip(SLOTS)
            .filter_map(|(slot, (name, _))| {
                let stack = read_stack(within(EQUIPMENT, name)?, max_stack).ok()?;
                let chance = match within(DROP_CHANCES, name) {
                    Some(Tag::Float(chance)) if chance.is_finite() => *chance,
                    _ => USUAL_CHANCE,
                };
                Some(Worn {
                    slot,
                    stack,
                    chance,
                })
            })
            .collect();
        let holds = within(EQUIPMENT, SLOTS[usize::from(MAIN_HAND)].0).is_some();
        if kind.bow().is_some()
            && !holds
            && let Ok(stack) = ItemStack::try_new(BOW, 1, 1)
        {
            worn.push(Worn {
                slot: MAIN_HAND,
                stack,
                chance: USUAL_CHANCE,
            });
        }
        Self {
            worn,
            hat_changed: false,
        }
    }

    /// Everything for `Set Equipment`.
    pub fn entries(&self) -> Vec<EquipmentEntry> {
        let entry = |worn: &Worn| (worn.slot, Some(worn.stack.clone()));
        self.worn.iter().map(entry).collect()
    }

    /// The news for `Set Equipment` after its hat changed.
    pub fn hat_now(&self) -> EquipmentEntry {
        let hat = self.worn.iter().find(|worn| worn.slot == HEAD);
        (HEAD, hat.map(|hat| hat.stack.clone()))
    }

    /// How much all of it adds to `attribute`.
    pub fn adds(&self, attribute: Attribute, items: &ItemTable) -> f32 {
        let modifiers = self.worn.iter().flat_map(|worn| {
            let place = SLOTS[usize::from(worn.slot)].1;
            let all = items.modifiers(worn.stack.item()).iter();
            all.filter(move |one| one.slot == place && one.attribute == attribute)
        });
        let added = modifiers.filter(|one| one.modifier.operation == Operation::Add);
        added.map(|one| one.modifier.amount as f32).sum()
    }

    fn hat(&mut self) -> Option<&mut Worn> {
        self.worn.iter_mut().find(|worn| worn.slot == HEAD)
    }
}

/// A new thing in a file.
fn item_tag(name: String) -> Tag {
    compound(&[("id", Tag::String(name)), ("count", Tag::Int(1))])
}

/// The tags with what a new monster of `kind` has, in a world that is as dangerous as
/// `danger`.
fn new_gear(
    kind: MonsterKind,
    difficulty: Difficulty,
    danger: f64,
    random: &mut RandomSource,
) -> Vec<(String, Tag)> {
    let is_hard = difficulty == Difficulty::Hard;
    let mut has = BTreeMap::new();
    let mut chances = BTreeMap::new();
    if kind.bow().is_some() {
        has.insert("mainhand".to_owned(), item_tag(BOW.to_owned()));
    }
    if kind == MonsterKind::Drowned {
        if random.next_float() < FISHES {
            let rod = item_tag("minecraft:fishing_rod".to_owned());
            has.insert("mainhand".to_owned(), rod);
        }
        if random.next_float() < HAS_SHELL {
            const KEPT: f32 = 2.0;
            let shell = item_tag("minecraft:nautilus_shell".to_owned());
            has.insert("offhand".to_owned(), shell);
            chances.insert("offhand".to_owned(), Tag::Float(KEPT));
        }
    } else if matches!(kind.family(), Family::Zombie | Family::Skeleton) {
        let share = ((danger - DANGER_FROM) / DANGER_RANGE).clamp(0.0, 1.0);
        if random.next_double() < ARMORED * share {
            let better = (0..TRIES).filter(|_| random.next_float() < BETTER).count();
            let material = random.next_int_bounded(USUAL_MATERIALS) as usize + better;
            let another = if is_hard { ANOTHER_ON_HARD } else { ANOTHER };
            for (at, (slot, piece)) in PIECES.into_iter().enumerate() {
                if at > 0 && random.next_float() >= another {
                    break;
                }
                let name = format!("minecraft:{}_{piece}", MATERIALS[material]);
                has.insert(slot.to_owned(), item_tag(name));
            }
        }
        let armed = if is_hard { ARMED_ON_HARD } else { ARMED };
        if kind.family() == Family::Zombie && random.next_float() < armed {
            let mut at = random.next_int_bounded(WEAPONS.iter().map(|(_, parts)| parts).sum());
            let weapon = WEAPONS.into_iter().find(|(_, parts)| {
                let is_it = at < *parts;
                at = at.saturating_sub(*parts);
                is_it
            });
            has.extend(weapon.map(|(name, _)| ("mainhand".to_owned(), item_tag(name.to_owned()))));
        }
    }
    [(EQUIPMENT, has), (DROP_CHANCES, chances)]
        .into_iter()
        .filter(|(_, all)| !all.is_empty())
        .map(|(name, all)| (name.to_owned(), Tag::Compound(all.into_iter().collect())))
        .collect()
}

/// How much is left of something that lasts `most` uses when its owner drops it: a random
/// part of a random part, so most things are nearly broken.
fn left_of(most: u32, random: &mut RandomSource) -> u32 {
    let at_most = random.next_int_bounded(most.max(1));
    random.next_int_bounded(at_most + 1)
}

/// `stack` after it lost `wear` of what it lasts.
fn worn_by(stack: &ItemStack, wear: u32) -> Option<ItemStack> {
    let components = stack.components().clone().with_damage(wear);
    stack.clone().with_components(components).ok()
}

impl Game {
    /// What a new monster of `kind` holds and wears, as tags.
    pub(super) fn gear_for(&mut self, kind: MonsterKind) -> Vec<(String, Tag)> {
        let danger = danger(self.difficulty, self.day_time);
        new_gear(kind, self.difficulty, danger, &mut self.random)
    }

    /// What `gear` leaves of itself when its owner dies.
    pub(super) fn drops_of_gear(&mut self, gear: &Gear, by_player: bool) -> Vec<ItemStack> {
        let mut left = Vec::new();
        for worn in &gear.worn {
            let is_sure = worn.chance > SURE;
            if !is_sure && (!by_player || self.random.next_float() >= worn.chance) {
                continue;
            }
            let lasts = self.items.max_damage(worn.stack.item());
            let stack = match lasts.filter(|_| !is_sure) {
                Some(most) => {
                    let wear = most - left_of(most, &mut self.random);
                    worn_by(&worn.stack, wear)
                }
                None => Some(worn.stack.clone()),
            };
            left.extend(stack);
        }
        left
    }

    /// Whether something on the head of a mob keeps the sun off it. That wears it.
    pub(in crate::server::game) fn is_shaded_by_hat(&mut self, id: i32) -> bool {
        /// It wears by one less than this at most, each time.
        const WEAR: u32 = 2;
        let Some(mob) = self.monsters.get_mut(&id) else {
            return false;
        };
        let Some(hat) = mob.gear.hat() else {
            return false;
        };
        let Some(lasts) = self.items.max_damage(hat.stack.item()) else {
            return true;
        };
        let more = self.random.next_int_bounded(WEAR);
        if more == 0 {
            return true;
        }
        let wear = hat.stack.components().damage().unwrap_or(0) + more;
        let left = (wear < lasts).then(|| worn_by(&hat.stack, wear)).flatten();
        let tag = left.as_ref().map(stack_tag);
        if let Some(Tag::Compound(all)) = mob.other.get_mut(EQUIPMENT) {
            let name = SLOTS[usize::from(HEAD)].0;
            match tag {
                Some(tag) => all.insert(name.to_owned(), tag),
                None => all.remove(name),
            };
        }
        let breaks = left.is_none();
        match left {
            Some(left) => hat.stack = left,
            None => mob.gear.worn.retain(|worn| worn.slot != HEAD),
        }
        mob.gear.hat_changed = true;
        if breaks {
            self.tell_who_sees(id, monster_event(id, EVENT_HEAD_BREAKS));
        }
        true
    }
}

#[cfg(test)]
mod tests;
