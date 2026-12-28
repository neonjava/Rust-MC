//! Attributes: the numbers of a player that items, effects and game modes change.
//!
//! Why: speed, reach, armor and health must follow what a player holds, wears
//! and has drunk, and the client has to be told or it moves and swings wrongly.
//! Done: the attributes the server reads or clients draw for players, their
//! limits, the three ways a modifier counts, the ones of worn and held items,
//! `Update Attributes` to the player and to those who see them, saving, and what
//! the `attribute` command asks for.
//! TODO: mobs still have fixed numbers. The attributes that no part of RustMC
//! reads yet (gravity, scale, knockback resistance and others) keep their saved tags.
//! Attack speed is sent, but blows do not grow weaker without a pause yet.
//!
//! Sources: measured on the official Java 26.3 server
//! (docs/provenance/effects.md); minecraft.wiki `Attribute` (how the three ways
//! are put together).

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use super::{Game, Player};
use crate::item::ItemStack;
use crate::java_packets::play::clientbound;
use crate::java_wire::{put_string, put_varint};
use crate::net::framing::Packet;
use crate::server::items::ItemTable;
use crate::server::join::GameMode;
use crate::storage::nbt::Tag;
use crate::world::container::EquipmentSlot;

/// The tag of a player's file with the attributes.
pub const ATTRIBUTES_TAG: &str = "attributes";
/// What the modifiers of effects are called, before the effect's name.
pub const EFFECT_PREFIX: &str = "minecraft:effect.";
/// The most modifiers one attribute keeps. Only a file or an operator can come
/// near it.
const MOST_MODIFIERS: usize = 128;

/// A number that modifiers can change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attribute {
    Armor,
    ArmorToughness,
    AttackDamage,
    AttackSpeed,
    BlockInteractionRange,
    EntityInteractionRange,
    Luck,
    MaxAbsorption,
    MaxHealth,
    MovementSpeed,
    SafeFallDistance,
}

/// What is fixed about an attribute.
struct Facts {
    name: &'static str,
    /// The value of a player without modifiers.
    base: f64,
    limits: [f64; 2],
}

impl Attribute {
    pub const ALL: [Self; 11] = [
        Self::Armor,
        Self::ArmorToughness,
        Self::AttackDamage,
        Self::AttackSpeed,
        Self::BlockInteractionRange,
        Self::EntityInteractionRange,
        Self::Luck,
        Self::MaxAbsorption,
        Self::MaxHealth,
        Self::MovementSpeed,
        Self::SafeFallDistance,
    ];

    fn facts(self) -> Facts {
        let (name, base, limits) = match self {
            Self::Armor => ("minecraft:armor", 0.0, [0.0, 30.0]),
            Self::ArmorToughness => ("minecraft:armor_toughness", 0.0, [0.0, 20.0]),
            Self::AttackDamage => ("minecraft:attack_damage", 1.0, [0.0, 2048.0]),
            Self::AttackSpeed => ("minecraft:attack_speed", 4.0, [0.0, 1024.0]),
            Self::BlockInteractionRange => ("minecraft:block_interaction_range", 4.5, [0.0, 64.0]),
            Self::EntityInteractionRange => {
                ("minecraft:entity_interaction_range", 3.0, [0.0, 64.0])
            }
            Self::Luck => ("minecraft:luck", 0.0, [-1024.0, 1024.0]),
            Self::MaxAbsorption => ("minecraft:max_absorption", 0.0, [0.0, 2048.0]),
            Self::MaxHealth => ("minecraft:max_health", 20.0, [1.0, 1024.0]),
            // The official number is a 32-bit one.
            Self::MovementSpeed => (
                "minecraft:movement_speed",
                f64::from(crate::server::join::DEFAULT_MOVEMENT_SPEED),
                [0.0, 1024.0],
            ),
            Self::SafeFallDistance => ("minecraft:safe_fall_distance", 3.0, [-1024.0, 1024.0]),
        };
        Facts { name, base, limits }
    }

    pub fn name(self) -> &'static str {
        self.facts().name
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|attribute| attribute.name() == name)
    }

    /// Its English name.
    pub fn title(self) -> &'static str {
        match self {
            Self::Armor => "Armor",
            Self::ArmorToughness => "Armor Toughness",
            Self::AttackDamage => "Attack Damage",
            Self::AttackSpeed => "Attack Speed",
            Self::BlockInteractionRange => "Block Interaction Range",
            Self::EntityInteractionRange => "Entity Interaction Range",
            Self::Luck => "Luck",
            Self::MaxAbsorption => "Max Absorption",
            Self::MaxHealth => "Max Health",
            Self::MovementSpeed => "Speed",
            Self::SafeFallDistance => "Safe Fall Distance",
        }
    }

    /// Clients are never told this one.
    fn is_kept_from_clients(self) -> bool {
        self == Self::AttackDamage
    }
}

/// How a modifier counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// Added to the base.
    Add = 0,
    /// Adds a share of the base with all that was added to it.
    AddShare = 1,
    /// Multiplies everything by one more than its amount.
    Multiply = 2,
}

impl Operation {
    pub const ALL: [Self; 3] = [Self::Add, Self::AddShare, Self::Multiply];

    /// What data packs, files and commands call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Add => "add_value",
            Self::AddShare => "add_multiplied_base",
            Self::Multiply => "add_multiplied_total",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|operation| operation.name() == name)
    }
}

/// One change to an attribute, known by its `id`.
#[derive(Debug, Clone, PartialEq)]
pub struct Modifier {
    pub id: Cow<'static, str>,
    pub amount: f64,
    pub operation: Operation,
    /// Comes from something that is there anyway when the player is back, such
    /// as an item; the official server does not save these.
    pub passing: bool,
}

/// An attribute that differs from its base, or did.
#[derive(Debug, Clone, PartialEq)]
struct Entry {
    attribute: Attribute,
    base: f64,
    modifiers: Vec<Modifier>,
    value: f64,
    /// Clients do not know the newest state.
    changed: bool,
}

impl Entry {
    fn new(attribute: Attribute) -> Self {
        let base = attribute.facts().base;
        Self {
            attribute,
            base,
            modifiers: Vec::new(),
            value: base,
            changed: false,
        }
    }

    fn is_plain(&self) -> bool {
        self.modifiers.is_empty() && self.base == self.attribute.facts().base
    }

    /// Works the value out anew after a change.
    fn update(&mut self) {
        let of = |operation| {
            self.modifiers
                .iter()
                .filter(move |modifier| modifier.operation == operation)
                .map(|modifier| modifier.amount)
        };
        let sum = self.base + of(Operation::Add).sum::<f64>();
        let shared = sum
            + of(Operation::AddShare)
                .map(|share| sum * share)
                .sum::<f64>();
        let value: f64 = of(Operation::Multiply).fold(shared, |value, by| value * (1.0 + by));
        let [least, most] = self.attribute.facts().limits;
        // Huge numbers of opposite signs can leave no number at all.
        self.value = if value.is_nan() {
            least
        } else {
            value.clamp(least, most)
        };
        self.changed = true;
    }
}

/// The attributes of one player. Those without an entry have their base value.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Attributes {
    entries: Vec<Entry>,
}

/// One attribute of a mob: its number in the protocol, its base value, and what a
/// modifier called so adds to it.
pub type MobAttribute = (u32, f64, Option<(&'static str, f64)>);

/// `Update Attributes` for a mob.
pub fn mob_attributes_packet(entity_id: i32, told: &[MobAttribute]) -> Packet {
    /// The modifier is added to the base value.
    const ADDED: u32 = 0;
    let mut body = Vec::with_capacity(64);
    put_varint(entity_id as u32, &mut body);
    put_varint(told.len() as u32, &mut body);
    for (id, base, modifier) in told {
        put_varint(*id, &mut body);
        body.extend(base.to_be_bytes());
        put_varint(u32::from(modifier.is_some()), &mut body);
        if let Some((name, amount)) = modifier {
            put_string(name, &mut body);
            body.extend(amount.to_be_bytes());
            put_varint(ADDED, &mut body);
        }
    }
    Packet {
        id: clientbound::UPDATE_ATTRIBUTES,
        body,
    }
}

impl Attributes {
    fn entry(&self, attribute: Attribute) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|entry| entry.attribute == attribute)
    }

    fn entry_mut(&mut self, attribute: Attribute) -> &mut Entry {
        let at = self
            .entries
            .iter()
            .position(|entry| entry.attribute == attribute)
            .unwrap_or_else(|| {
                self.entries.push(Entry::new(attribute));
                self.entries.len() - 1
            });
        &mut self.entries[at]
    }

    pub fn value(&self, attribute: Attribute) -> f64 {
        self.entry(attribute)
            .map_or_else(|| attribute.facts().base, |entry| entry.value)
    }

    /// How far from the eyes a creature may be for a blow or a click to count.
    fn creature_reach(&self) -> f64 {
        self.value(Attribute::EntityInteractionRange) + CREATURE_ALLOWANCE
    }

    pub fn base(&self, attribute: Attribute) -> f64 {
        self.entry(attribute)
            .map_or_else(|| attribute.facts().base, |entry| entry.base)
    }

    /// Sets the base value; `None` puts back the one of every player.
    pub fn set_base(&mut self, attribute: Attribute, base: Option<f64>) {
        let base = base
            .filter(|base| base.is_finite())
            .unwrap_or(attribute.facts().base);
        if self.base(attribute) != base {
            let entry = self.entry_mut(attribute);
            entry.base = base;
            entry.update();
        }
    }

    pub fn modifier(&self, attribute: Attribute, id: &str) -> Option<&Modifier> {
        self.entry(attribute)?
            .modifiers
            .iter()
            .find(|modifier| modifier.id == id)
    }

    /// Adds a modifier, in place of one with its id; `false` when it is left out
    /// for being no number or one too many.
    pub fn set(&mut self, attribute: Attribute, modifier: Modifier) -> bool {
        if !modifier.amount.is_finite() {
            return false;
        }
        if self.modifier(attribute, &modifier.id) == Some(&modifier) {
            return true;
        }
        let entry = self.entry_mut(attribute);
        let known = entry
            .modifiers
            .iter()
            .position(|other| other.id == modifier.id);
        match known {
            Some(at) => entry.modifiers[at] = modifier,
            None if entry.modifiers.len() < MOST_MODIFIERS => entry.modifiers.push(modifier),
            None => return false,
        }
        entry.update();
        true
    }

    /// Takes a modifier away; `false` when there was none.
    pub fn remove(&mut self, attribute: Attribute, id: &str) -> bool {
        if self.modifier(attribute, id).is_none() {
            return false;
        }
        let entry = self.entry_mut(attribute);
        entry.modifiers.retain(|modifier| modifier.id != id);
        entry.update();
        true
    }

    /// A modifier that is there while something is the case.
    pub fn set_while(
        &mut self,
        holds: bool,
        attribute: Attribute,
        id: &'static str,
        amount: f64,
        operation: Operation,
    ) {
        if holds {
            let modifier = Modifier {
                id: Cow::Borrowed(id),
                amount,
                operation,
                passing: true,
            };
            self.set(attribute, modifier);
        } else {
            self.remove(attribute, id);
        }
    }

    /// `Update Attributes` with those that changed since the last one.
    pub fn changes(
        &mut self,
        entity_id: i32,
        id_of: impl Fn(&str) -> Option<u32>,
    ) -> Option<Packet> {
        // Most ticks change nothing.
        if !self.entries.iter().any(|entry| entry.changed) {
            return None;
        }
        let packet = self.packet(entity_id, id_of, |entry| entry.changed);
        for entry in &mut self.entries {
            entry.changed = false;
        }
        self.entries.retain(|entry| !entry.is_plain());
        packet
    }

    /// `Update Attributes` with all that are not as every player's, for a client
    /// that sees the player for the first time.
    pub fn whole(&self, entity_id: i32, id_of: impl Fn(&str) -> Option<u32>) -> Option<Packet> {
        self.packet(entity_id, id_of, |entry| !entry.is_plain())
    }

    fn packet(
        &self,
        entity_id: i32,
        id_of: impl Fn(&str) -> Option<u32>,
        wanted: impl Fn(&Entry) -> bool,
    ) -> Option<Packet> {
        let told: Vec<(u32, &Entry)> = self
            .entries
            .iter()
            .filter(|entry| wanted(entry) && !entry.attribute.is_kept_from_clients())
            .filter_map(|entry| Some((id_of(entry.attribute.name())?, entry)))
            .collect();
        if told.is_empty() {
            return None;
        }
        let mut body = Vec::with_capacity(64 * told.len());
        put_varint(entity_id as u32, &mut body);
        put_varint(told.len() as u32, &mut body);
        for (id, entry) in told {
            put_varint(id, &mut body);
            body.extend(entry.base.to_be_bytes());
            put_varint(entry.modifiers.len() as u32, &mut body);
            for modifier in &entry.modifiers {
                put_string(&modifier.id, &mut body);
                body.extend(modifier.amount.to_be_bytes());
                put_varint(modifier.operation as u32, &mut body);
            }
        }
        Some(Packet {
            id: clientbound::UPDATE_ATTRIBUTES,
            body,
        })
    }

    /// The attributes of a player who died: set base values stay, modifiers go.
    /// All count as changed, since the client starts with a new player.
    pub fn after_death(&mut self) {
        for entry in &mut self.entries {
            entry.modifiers.clear();
            entry.update();
        }
    }

    /// The attributes in the tags of a player's file. The modifiers of effects
    /// are left out: they come back with their effects, and one whose effect is
    /// gone must not stay for good.
    pub fn restored(tags: &BTreeMap<String, Tag>) -> Self {
        let mut all = Self::default();
        let saved = tags.get(ATTRIBUTES_TAG).and_then(Tag::as_list);
        for tag in saved.unwrap_or(&[]) {
            let Some(attribute) = text(tag, "id").and_then(Attribute::named) else {
                continue;
            };
            // The official server sets this one back whenever a player joins.
            if attribute != Attribute::MovementSpeed {
                all.set_base(attribute, number(tag, "base"));
            }
            let modifiers = tag.get("modifiers").and_then(Tag::as_list);
            for modifier in modifiers.unwrap_or(&[]) {
                let (Some(id), Some(amount), Some(operation)) = (
                    text(modifier, "id"),
                    number(modifier, "amount"),
                    text(modifier, "operation").and_then(Operation::named),
                ) else {
                    continue;
                };
                if !id.starts_with(EFFECT_PREFIX) {
                    let modifier = Modifier {
                        id: Cow::Owned(id.to_owned()),
                        amount,
                        operation,
                        passing: false,
                    };
                    all.set(attribute, modifier);
                }
            }
        }
        all
    }

    /// Puts the attributes among a player's tags, next to the saved ones that
    /// RustMC does not know.
    pub fn write(&self, tags: &mut BTreeMap<String, Tag>) {
        let mut list = match tags.remove(ATTRIBUTES_TAG) {
            Some(Tag::List(list)) => list,
            _ => Vec::new(),
        };
        list.retain(|tag| text(tag, "id").and_then(Attribute::named).is_none());
        list.extend(self.entries.iter().filter_map(Self::saved));
        if !list.is_empty() {
            tags.insert(ATTRIBUTES_TAG.to_owned(), Tag::List(list));
        }
    }

    fn saved(entry: &Entry) -> Option<Tag> {
        let modifiers: Vec<Tag> = entry
            .modifiers
            .iter()
            .filter(|modifier| !modifier.passing)
            .map(|modifier| {
                compound([
                    ("id", Tag::String(modifier.id.to_string())),
                    ("amount", Tag::Double(modifier.amount)),
                    ("operation", Tag::String(modifier.operation.name().into())),
                ])
            })
            .collect();
        if modifiers.is_empty() && entry.base == entry.attribute.facts().base {
            return None;
        }
        let name = Tag::String(entry.attribute.name().to_owned());
        let mut tag = BTreeMap::from([
            ("id".to_owned(), name),
            ("base".to_owned(), Tag::Double(entry.base)),
        ]);
        if !modifiers.is_empty() {
            tag.insert("modifiers".to_owned(), Tag::List(modifiers));
        }
        Some(Tag::Compound(tag))
    }
}

fn compound<const N: usize>(tags: [(&str, Tag); N]) -> Tag {
    Tag::Compound(BTreeMap::from(
        tags.map(|(name, tag)| (name.to_owned(), tag)),
    ))
}

pub(super) fn text<'a>(tag: &'a Tag, name: &str) -> Option<&'a str> {
    match tag.get(name)? {
        Tag::String(text) => Some(text),
        _ => None,
    }
}

pub(super) fn number(tag: &Tag, name: &str) -> Option<f64> {
    match tag.get(name)? {
        Tag::Double(number) => Some(*number),
        Tag::Float(number) => Some(f64::from(*number)),
        other => other.as_i32().map(f64::from),
    }
}

/// The places whose items change their player, as the items' data calls them:
/// the main hand, then what is worn and the off hand.
const PLACES: [Option<EquipmentSlot>; 6] = [
    None,
    Some(EquipmentSlot::OffHand),
    Some(EquipmentSlot::Feet),
    Some(EquipmentSlot::Legs),
    Some(EquipmentSlot::Chest),
    Some(EquipmentSlot::Head),
];

/// The item in each of `PLACES` whose modifiers a player has.
pub type Gear = [Option<Box<str>>; PLACES.len()];

/// How much farther players in Creative reach, for blocks and for creatures.
const CREATIVE_BLOCK_RANGE: f64 = 0.5;
const CREATIVE_ENTITY_RANGE: f64 = 2.0;
/// How much farther than the attribute says blows and clicks reach: 6 blocks in all in Survival and
/// 8 in Creative.
const CREATURE_ALLOWANCE: f64 = 3.0;

impl Player {
    /// How far the player reaches for blocks.
    pub(super) fn block_range(&self) -> f64 {
        self.attributes.value(Attribute::BlockInteractionRange)
    }

    /// How far from the eyes of the player a creature may be for a blow or a click to count.
    pub(super) fn creature_reach(&self) -> f64 {
        self.attributes.creature_reach()
    }

    /// Takes over what the player holds and wears, and their game mode. A new weapon is
    /// ready only some time after the tick `now`.
    pub(super) fn refresh_attributes(&mut self, items: &ItemTable, now: u64) {
        let worn = super::appearance::equipment_refs(&self.inventory);
        for ((had, new), place) in self.gear.iter_mut().zip(worn).zip(PLACES) {
            let new = new.map(ItemStack::item);
            if had.as_deref() == new {
                continue;
            }
            if place.is_none() {
                self.struck_at = now;
            }
            let of = |item| {
                let all = items.modifiers(item).iter();
                all.filter(move |modifier| modifier.slot == place)
            };
            for old in had.as_deref().into_iter().flat_map(of) {
                self.attributes.remove(old.attribute, &old.modifier.id);
            }
            for one in new.into_iter().flat_map(of) {
                self.attributes.set(one.attribute, one.modifier.clone());
            }
            *had = new.map(Into::into);
        }
        let creative = self.game_mode == GameMode::Creative;
        for (attribute, id, amount) in [
            (
                Attribute::BlockInteractionRange,
                "minecraft:creative_mode_block_range",
                CREATIVE_BLOCK_RANGE,
            ),
            (
                Attribute::EntityInteractionRange,
                "minecraft:creative_mode_entity_range",
                CREATIVE_ENTITY_RANGE,
            ),
        ] {
            self.attributes
                .set_while(creative, attribute, id, amount, Operation::Add);
        }
    }
}

impl Game {
    /// Brings every player's attributes up to date and tells what changed to
    /// them and to those who see them.
    pub(super) fn tick_attributes(&mut self) {
        let mut updates = Vec::new();
        for (&id, player) in &mut self.players {
            player.refresh_attributes(&self.items, self.tick);
            player.refresh_health();
            let id_of = |name: &str| self.ids.attribute_id(name);
            if let Some(packet) = player.attributes.changes(player.entity_id, id_of) {
                updates.push((id, player.entity_id, Arc::new(packet)));
            }
        }
        for (id, entity_id, packet) in updates {
            self.send_about(id, entity_id, &packet, true);
        }
    }
}

#[cfg(test)]
mod tests;
