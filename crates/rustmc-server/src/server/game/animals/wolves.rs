//! Wolves: coats by biome, taming with bones, what their owner does with a click, and
//! the armor they wear.
//!
//! Why: a tame wolf is the only companion that fights, and its armor decides whether it
//! lives through that.
//! Done: all of that, with the tags they are saved by.
//! Whom they fight, begging and shaking off water: `pack`. The way to their owner: `pets`.
//! TODO: packs that appear by themselves in forests and taigas; the colors of armor are
//! kept and shown but only an owner's crafting table can change them.
//!
//! Sources: wolves with a player who clicked, struck and dressed them on the official
//! 26.3 server (docs/provenance/wolves.md); `wolf_variant/*.json`, `tags/item/wolf_food.json`
//! and `tags/damage_type/bypasses_wolf_armor.json`.

use std::collections::BTreeMap;

use super::care::Used;
use super::pets::{Pet, put_slot, slot_of};
use super::{Animal, AnimalKind, dye_color_of};
use crate::item::ItemStack;
use crate::net::framing::Packet;
use crate::protocol::ids::{DynamicRegistryIds, ProtocolIds};
use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::server::game::appearance::set_equipment_packet;
use crate::server::game::attributes::mob_attributes_packet;
use crate::server::game::entity_files::Kept;
use crate::server::game::harm::{Hazard, Source};
use crate::server::game::mobs::Foe;
use crate::server::join::GameMode;
use crate::storage::items::{read_stack, stack_tag};
use crate::storage::nbt::{Tag, compound};
use crate::vanilla::random::RandomSource;
use crate::world::inventory::OFF_HAND_SLOT;

/// The coats in the order of their registry.
const COATS: [&str; 9] = [
    "minecraft:ashen",
    "minecraft:black",
    "minecraft:chestnut",
    "minecraft:pale",
    "minecraft:rusty",
    "minecraft:snowy",
    "minecraft:spotted",
    "minecraft:striped",
    "minecraft:woods",
];
/// The coat of a wolf in any other biome, which clients take it for as well.
pub(super) const PLAIN_COAT: u8 = 3;

const COAT: &str = "variant";
const ANGRY_UNTIL: &str = "anger_end_time";
/// Who made it angry; RustMC keeps the time only.
const ANGRY_AT: &str = "angry_at";
const BODY: &str = "body";
const ATTRIBUTES: &str = "attributes";
const MAX_HEALTH: &str = "minecraft:max_health";
/// The drop chance of what somebody gave it: it always falls.
const ALWAYS_DROPS: f32 = 2.0;

const BONE: &str = "minecraft:bone";
const ARMOR: &str = "minecraft:wolf_armor";
const SCUTE: &str = "minecraft:armadillo_scute";
const SHEARS: &str = "minecraft:shears";

/// In one of so many cases a bone tames it.
const TAMED_SELDOM: u32 = 3;
/// Its health when it is tame.
const TAME_HEALTH: f32 = 40.0;
/// How much more a tame wolf gets from food than a player.
const FED: f32 = 2.0;
/// Entity Events: it was tamed or not, and its armor broke.
const EVENT_NOT_TAMED: u8 = 6;
const EVENT_TAMED: u8 = 7;
const EVENT_ARMOR_BROKE: u8 = 65;

/// The slot of what animals wear, in `Set Equipment`.
const BODY_SLOT: u8 = 6;
/// The armor points of wolf armor, which clients draw.
const ARMOR_POINTS: f64 = 11.0;
const ARMOR_MODIFIER: &str = "minecraft:armor.body";
/// How much wear one scute mends, on a wolf that sits.
const MENDED: u32 = 8;
/// The armor cracks when less than so much of it is left.
const CRACKS: [f64; 3] = [0.95, 0.69, 0.32];

/// What wolves eat.
pub(super) const FOOD: &[&str] = &[
    "minecraft:beef",
    "minecraft:chicken",
    "minecraft:cooked_beef",
    "minecraft:cooked_chicken",
    "minecraft:cooked_mutton",
    "minecraft:cooked_porkchop",
    "minecraft:cooked_rabbit",
    "minecraft:mutton",
    "minecraft:porkchop",
    "minecraft:rabbit",
    "minecraft:rotten_flesh",
    "minecraft:cod",
    "minecraft:cooked_cod",
    "minecraft:salmon",
    "minecraft:cooked_salmon",
    "minecraft:tropical_fish",
    "minecraft:pufferfish",
    "minecraft:rabbit_stew",
];

/// Whether a wolf begs for `item`.
pub(super) fn is_treat(item: &str) -> bool {
    item == BONE || FOOD.contains(&item)
}

/// What only wolves have.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Wolf {
    pub coat: u8,
    pub pet: Pet,
    pub armor: Option<ItemStack>,
    /// It wears something that RustMC cannot read, which stays in its tags.
    wears_unknown: bool,
    /// Its health or armor points changed, which viewers must hear.
    pub gear_changed: bool,
    /// Whom it fights, and ticks until it can bite.
    pub foe: Option<Foe>,
    pub bites_in: u32,
    /// For how many ticks it has not seen its foe, and after how many more it forgets them.
    pub unseen: u32,
    pub keeps: u32,
    /// The player it is angry with, also when it lost sight of them.
    pub grudge: Option<Foe>,
    /// The tick at which it calms down, and whether it was ever angry, so that viewers
    /// must hear that it is not.
    pub angry_until: Option<u64>,
    pub was_angry: bool,
    /// Whether it begs, and ticks until it notices a treat.
    pub begs: bool,
    pub begged: bool,
    pub notices_in: u32,
    /// Whether it is wet, and shakes when it is out of the water.
    pub is_wet: bool,
}

/// The coat of a wolf that appears in `biome`.
fn coat_of(biome: &str) -> u8 {
    match biome.trim_start_matches("minecraft:") {
        "snowy_taiga" => 0,
        "old_growth_pine_taiga" => 1,
        "old_growth_spruce_taiga" => 2,
        "bamboo_jungle" | "jungle" | "sparse_jungle" => 4,
        "grove" => 5,
        "savanna" | "savanna_plateau" | "windswept_savanna" => 6,
        "badlands" | "eroded_badlands" | "wooded_badlands" => 7,
        "forest" => 8,
        _ => PLAIN_COAT,
    }
}

/// How many cracks armor has that is worn by `wear` of `most`.
fn cracks(wear: u32, most: u32) -> usize {
    let left = f64::from(most.saturating_sub(wear)) / f64::from(most.max(1));
    CRACKS.iter().filter(|crack| left < **crack).count()
}

/// Whether armor keeps `source` from a wolf (the `bypasses_wolf_armor` tag).
fn is_kept_off(source: &Source) -> bool {
    let Source::World(hazard) = source else {
        return true;
    };
    !matches!(
        hazard,
        Hazard::Void
            | Hazard::Starve
            | Hazard::Drown
            | Hazard::Wall
            | Hazard::Freeze
            | Hazard::Cramming
            | Hazard::Magic
            | Hazard::Spell
            | Hazard::Wither
    )
}

/// The one piece of armor that a wolf takes from `held`.
fn one_of(held: &ItemStack) -> Option<ItemStack> {
    let one = ItemStack::try_new(ARMOR, 1, 1).ok()?;
    one.with_components(held.components().clone()).ok()
}

/// Notes the health of a tame wolf among its attributes. The official server takes it
/// from there and not from the owner.
fn raise_health(tags: &mut BTreeMap<String, Tag>) {
    let mut all = match tags.remove(ATTRIBUTES) {
        Some(Tag::List(all)) => all,
        _ => Vec::new(),
    };
    all.retain(|one| one.get("id").and_then(Tag::as_str) != Some(MAX_HEALTH));
    all.push(compound(&[
        ("id", Tag::String(MAX_HEALTH.to_owned())),
        ("base", Tag::Double(f64::from(TAME_HEALTH))),
    ]));
    tags.insert(ATTRIBUTES.to_owned(), Tag::List(all));
}

impl Wolf {
    pub fn read(
        kind: AnimalKind,
        tags: &BTreeMap<String, Tag>,
        max_stack: impl Fn(&str) -> Option<u16>,
    ) -> Option<Self> {
        if kind != AnimalKind::Wolf {
            return None;
        }
        let coat = tags.get(COAT).and_then(Tag::as_str);
        let coat = coat.and_then(|name| COATS.iter().position(|coat| *coat == name));
        let worn = slot_of(tags, BODY);
        let armor = worn.and_then(|worn| read_stack(worn, max_stack).ok());
        let armor = armor.filter(|worn| worn.item() == ARMOR);
        Some(Self {
            coat: coat.map_or(PLAIN_COAT, |coat| coat as u8),
            pet: Pet::read(tags),
            wears_unknown: worn.is_some() && armor.is_none(),
            armor,
            ..Self::default()
        })
    }

    pub fn write(&self, tags: &mut BTreeMap<String, Tag>) {
        self.pet.write(tags);
        let coat = COATS[usize::from(self.coat)];
        tags.insert(COAT.to_owned(), Tag::String(coat.to_owned()));
        let until = self.angry_until.map_or(-1, |tick| tick as i64);
        tags.insert(ANGRY_UNTIL.to_owned(), Tag::Long(until));
        tags.remove(ANGRY_AT);
        if self.is_tame() {
            raise_health(tags);
        }
        if self.wears_unknown {
            return;
        }
        let armor = self.armor.as_ref();
        put_slot(
            tags,
            BODY,
            armor.map(|armor| (stack_tag(armor), ALWAYS_DROPS)),
        );
    }

    pub fn is_tame(&self) -> bool {
        self.pet.owner.is_some()
    }

    pub fn max_health(&self) -> f32 {
        if self.is_tame() {
            TAME_HEALTH
        } else {
            AnimalKind::Wolf.max_health()
        }
    }

    /// Makes it belong to `owner`.
    fn tame(&mut self, owner: [u8; 16]) {
        self.pet.owner = Some(owner);
        self.gear_changed = true;
        self.calm_down();
    }

    /// The tick at which it calms down, as clients are told: -1 if it is calm.
    pub fn anger_end(&self) -> u64 {
        self.angry_until.unwrap_or(u64::MAX)
    }

    /// Fights `foe` from now on, and `keeps` them in mind for so many ticks out of sight.
    pub fn turn_on(&mut self, foe: Foe, keeps: u32) {
        (self.foe, self.unseen, self.keeps) = (Some(foe), 0, keeps);
        self.grudge = matches!(foe, Foe::Player(_)).then_some(foe);
    }

    pub fn calm_down(&mut self) {
        (self.foe, self.grudge, self.angry_until) = (None, None, None);
    }

    /// `Update Attributes` and `Set Equipment` with what is not as every wolf's, or with
    /// all of it if that `changed`.
    pub fn gear(
        &self,
        entity_id: i32,
        changed: bool,
        ids: &ProtocolIds,
        dynamic: &DynamicRegistryIds,
    ) -> Vec<Packet> {
        let armor = self
            .armor
            .is_some()
            .then_some((ARMOR_MODIFIER, ARMOR_POINTS));
        let mut told = Vec::new();
        if self.is_tame() || changed {
            let health = f64::from(self.max_health());
            told.extend(ids.attribute_id(MAX_HEALTH).map(|id| (id, health, None)));
        }
        if armor.is_some() || changed {
            told.extend(
                ids.attribute_id("minecraft:armor")
                    .map(|id| (id, 0.0, armor)),
            );
        }
        let mut packets = Vec::new();
        if !told.is_empty() {
            packets.push(mob_attributes_packet(entity_id, &told));
        }
        if self.armor.is_some() || changed {
            let worn = [(BODY_SLOT, self.armor.clone())];
            packets.extend(set_equipment_packet(entity_id, &worn, ids, dynamic));
        }
        packets
    }
}

impl Game {
    /// Gives a new wolf the coat of the biome it is in.
    pub(super) fn dress_wolf(&mut self, id: i32) {
        let Some(position) = self.animals.get(&id).map(|animal| animal.position) else {
            return;
        };
        let coat = coat_of(self.biome_name(position));
        if let Some(wolf) = self
            .animals
            .get_mut(&id)
            .and_then(|animal| animal.wolf.as_mut())
        {
            wolf.coat = coat;
        }
    }

    /// A click on a wolf with `item` in the hand. Returns whether that was all.
    pub(super) fn use_on_wolf(
        &mut self,
        id: ConnectionId,
        (slot, item): (u8, Option<&str>),
        entity_id: i32,
    ) -> Option<Used> {
        let player = self.players.get(&id)?;
        let (uuid, survival) = (player.profile.uuid, player.game_mode == GameMode::Survival);
        let held = player.inventory.get_slot(slot).cloned();
        let animal = self.animals.get_mut(&entity_id)?;
        let (chunk, position, health) = (animal.chunk(), animal.position, animal.health);
        let is_grown = !animal.is_baby();
        let wolf = animal.wolf.as_mut()?;
        let mut used = Used::SeenByOthers;
        let is_food = item.is_some_and(|item| AnimalKind::Wolf.is_food(item));
        let mut event = None;
        let mut sound = None;
        let mut takes = false;
        if !wolf.is_tame() {
            if is_food {
                // It falls in love, but only tame ones have young.
                return None;
            }
            if item != Some(BONE) || wolf.foe.is_some() || wolf.angry_until.is_some() {
                return Some(Used::Nothing);
            }
            (takes, used) = (true, Used::SeenByAll);
            event = Some(EVENT_NOT_TAMED);
            if self.random.next_int_bounded(TAMED_SELDOM) == 0 {
                wolf.tame(uuid);
                wolf.pet.sits = true;
                animal.health = TAME_HEALTH;
                (animal.route, animal.wander_target) = (None, None);
                event = Some(EVENT_TAMED);
            }
        } else if is_food && health < wolf.max_health() {
            takes = true;
            let food = item.and_then(|item| self.items.food(item));
            let more = food.map_or(0.0, |food| food.nutrition as f32) * FED;
            animal.health = (health + more).min(wolf.max_health());
        } else if is_food || wolf.pet.owner != Some(uuid) {
            // It may fall in love.
            return (!is_food).then_some(Used::Nothing);
        } else if let Some(color) = item.and_then(dye_color_of) {
            if wolf.pet.collar == color {
                return Some(Used::Nothing);
            }
            takes = true;
            wolf.pet.collar = color;
        } else if item == Some(ARMOR) && wolf.armor.is_none() && !wolf.wears_unknown && is_grown {
            takes = true;
            wolf.armor = held.as_ref().and_then(one_of);
            wolf.gear_changed = true;
            sound = Some("minecraft:item.armor.equip_wolf");
        } else if item == Some(SHEARS)
            && let Some(armor) = wolf.armor.take()
        {
            wolf.gear_changed = true;
            self.wear_item(id, slot, 1);
            self.spawn_entity_drop(armor, position);
            sound = Some("minecraft:item.armor.unequip_wolf");
        } else if item == Some(SCUTE)
            && wolf.pet.sits
            && let Some(armor) = &mut wolf.armor
            && let Some(wear) = armor.components().damage().filter(|wear| *wear > 0)
        {
            takes = true;
            armor
                .components_mut()
                .set_damage(Some(wear.saturating_sub(MENDED)).filter(|wear| *wear > 0));
            wolf.gear_changed = true;
            sound = Some("minecraft:item.wolf_armor.repair");
        } else if slot != OFF_HAND_SLOT {
            wolf.pet.sits = !wolf.pet.sits;
            wolf.pet.follows = false;
            wolf.calm_down();
            (animal.route, animal.wander_target) = (None, None);
        } else {
            return Some(Used::Nothing);
        }
        if let Some(animal) = self.animals.get_mut(&entity_id) {
            animal.meta_dirty = true;
        }
        self.entity_work.note(entity_id, chunk);
        if takes && survival {
            self.consume_player_slot(id, slot);
        }
        if let Some(sound) = sound {
            self.play_animal_sound(position, sound, 1.0, 1.0);
        }
        if let Some(event) = event {
            self.broadcast_animal_event(entity_id, event);
        }
        Some(used)
    }

    /// Lets the armor of a wolf take a blow of `damage`. Returns whether it did.
    pub(super) fn wear_wolf_armor(&mut self, id: i32, damage: f32, source: &Source) -> bool {
        let Some(animal) = self.animals.get_mut(&id) else {
            return false;
        };
        let position = animal.position;
        let voice = (animal.kind, animal.voice_type, animal.is_baby());
        let Some(wolf) = animal.wolf.as_mut().filter(|_| is_kept_off(source)) else {
            return false;
        };
        let Some(armor) = &mut wolf.armor else {
            return false;
        };
        let Some(most) = self.items.max_damage(ARMOR) else {
            return false;
        };
        let before = armor.components().damage().unwrap_or(0);
        let wear = before.saturating_add(damage.ceil() as u32);
        let is_broken = wear >= most;
        if is_broken {
            wolf.armor = None;
        } else {
            armor.components_mut().set_damage(Some(wear));
        }
        wolf.gear_changed = true;
        if cracks(wear, most) > cracks(before, most) || is_broken {
            self.play_animal_sound(position, "minecraft:item.wolf_armor.crack", 1.0, 1.0);
        }
        if is_broken {
            self.broadcast_animal_event(id, EVENT_ARMOR_BROKE);
            self.play_voice(position, voice, "hurt");
        } else {
            self.play_animal_sound(position, "minecraft:item.wolf_armor.damage", 1.0, 1.0);
        }
        true
    }

    /// The coat, collar and owner of a pup.
    pub(super) fn inherit_from_wolves(&mut self, pup: i32, parents: [i32; 2]) {
        let parents = parents.map(|id| self.animals.get(&id).and_then(|wolf| wolf.wolf.clone()));
        let [Some(one), Some(other)] = parents else {
            return;
        };
        let either =
            |random: &mut RandomSource, a: u8, b: u8| if random.next_bool() { a } else { b };
        let coat = either(&mut self.random, one.coat, other.coat);
        let collar = either(&mut self.random, one.pet.collar, other.pet.collar);
        let Some(animal) = self.animals.get_mut(&pup) else {
            return;
        };
        if let Some(wolf) = &mut animal.wolf {
            wolf.coat = coat;
            if let Some(owner) = one.pet.owner {
                wolf.tame(owner);
                wolf.pet.collar = collar;
                animal.health = TAME_HEALTH;
            }
            animal.meta_dirty = true;
        }
    }
}

impl Animal {
    /// Its health when nothing hurt it.
    pub(super) fn max_health(&self) -> f32 {
        let kind = self.kind.max_health();
        self.wolf.as_ref().map_or(kind, Wolf::max_health)
    }
}

#[cfg(test)]
mod tests;
