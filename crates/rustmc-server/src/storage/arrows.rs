//! Arrows as they stand in entity files.
//!
//! Why: arrows that stick in a wall can be collected later, also after a restart.
//! Done: place, speed, item, damage and who may pick it up; all other tags are
//! kept and written back unchanged.
//! TODO: `inBlockState` and `weapon` are not written; the official server finds the
//! block itself again.
//!
//! Sources: `/data get entity` of flying and stuck arrows on the official Java
//! 26.3 server (docs/provenance/bows.md).

use std::collections::BTreeMap;

use super::entities::{Placed, entity_id};
use super::items::{read_stack, stack_tag};
use super::nbt::Tag;
use crate::item::ItemStack;

/// The kinds of entity that are arrows, each with the item that is always it.
pub const ARROW: &str = "minecraft:arrow";
pub const SPECTRAL_ARROW: &str = "minecraft:spectral_arrow";
/// More damage per block of speed is damage in the file.
const MOST_DAMAGE: f64 = 1_000.0;

/// Who may take an arrow that sticks somewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pickup {
    Nobody,
    Everybody,
    /// Only players in Creative, who get nothing for it.
    Creative,
}

impl Pickup {
    fn from_id(id: i32) -> Self {
        match id {
            1 => Self::Everybody,
            2 => Self::Creative,
            _ => Self::Nobody,
        }
    }

    fn id(self) -> i8 {
        match self {
            Self::Nobody => 0,
            Self::Everybody => 1,
            Self::Creative => 2,
        }
    }
}

/// One arrow, flying or stuck.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedArrow {
    pub placed: Placed,
    pub yaw: f32,
    pub pitch: f32,
    /// What a player gets who picks it up.
    pub stack: ItemStack,
    /// Damage for each block per tick of its speed.
    pub damage: f64,
    pub is_critical: bool,
    pub is_stuck: bool,
    /// Ticks until it can be picked up.
    pub shake: u8,
    pub pickup: Pickup,
    /// Ticks it has been stuck.
    pub life: i16,
    /// Its other tags.
    pub other: BTreeMap<String, Tag>,
}

/// Tags of a new arrow as the official server writes them.
pub fn new_arrow_tags(owner: Option<[u8; 16]>) -> BTreeMap<String, Tag> {
    let mut tags = vec![
        ("PierceLevel", Tag::Byte(0)),
        ("Invulnerable", Tag::Byte(0)),
        ("fall_distance", Tag::Double(0.0)),
        ("Air", Tag::Short(300)),
        ("PortalCooldown", Tag::Int(0)),
        ("Fire", Tag::Short(0)),
        (
            "SoundEvent",
            Tag::String("minecraft:entity.arrow.hit".to_owned()),
        ),
        ("HasBeenShot", Tag::Byte(1)),
    ];
    if let Some(uuid) = owner {
        let parts = uuid.as_chunks::<4>().0;
        let parts = parts.iter().map(|part| i32::from_be_bytes(*part));
        tags.push(("Owner", Tag::IntArray(parts.collect())));
    }
    tags.into_iter()
        .map(|(name, tag)| (name.to_owned(), tag))
        .collect()
}

impl SavedArrow {
    /// The kind of entity that `item` flies as; none if it is no arrow.
    pub fn kind_of(item: &str) -> Option<&'static str> {
        match item {
            ARROW | "minecraft:tipped_arrow" => Some(ARROW),
            SPECTRAL_ARROW => Some(SPECTRAL_ARROW),
            _ => None,
        }
    }

    /// The entity as it stands in a file.
    pub fn tag(&self) -> Tag {
        let mut tags = self.other.clone();
        self.placed.write(&mut tags);
        let kind = Self::kind_of(self.stack.item()).unwrap_or(ARROW);
        let flag = |set: bool| Tag::Byte(i8::from(set));
        tags.extend(
            [
                ("id", Tag::String(kind.to_owned())),
                (
                    "Rotation",
                    Tag::List([self.yaw, self.pitch].map(Tag::Float).to_vec()),
                ),
                ("item", stack_tag(&self.stack)),
                ("damage", Tag::Double(self.damage)),
                ("crit", flag(self.is_critical)),
                ("inGround", flag(self.is_stuck)),
                ("shake", Tag::Byte(self.shake as i8)),
                ("pickup", Tag::Byte(self.pickup.id())),
                ("life", Tag::Short(self.life)),
            ]
            .map(|(name, tag)| (name.to_owned(), tag)),
        );
        Tag::Compound(tags)
    }

    /// Reads an entity, if it is an arrow RustMC can read in `chunk`.
    pub fn read(
        tag: &Tag,
        chunk: (i32, i32),
        max_stack: impl Fn(&str) -> Option<u16>,
    ) -> Option<Self> {
        let Tag::Compound(tags) = tag else {
            return None;
        };
        let id = entity_id(tag)?;
        if ![ARROW, SPECTRAL_ARROW].contains(&id) {
            return None;
        }
        let stack = read_stack(tag.get("item")?, max_stack).ok()?;
        // One arrow is one item; more could not be picked up as a whole.
        if Self::kind_of(stack.item()) != Some(id) || stack.count() != 1 {
            return None;
        }
        let number = |name| tag.get(name).and_then(Tag::as_i32).unwrap_or(0);
        let damage = match tag.get("damage") {
            Some(Tag::Double(damage)) if (0.0..=MOST_DAMAGE).contains(damage) => *damage,
            _ => return None,
        };
        let turned = match tag.get("Rotation")?.as_list()? {
            [Tag::Float(yaw), Tag::Float(pitch)] => [*yaw, *pitch],
            _ => return None,
        };
        let [yaw, pitch] = turned.map(|angle| if angle.is_finite() { angle } else { 0.0 });
        Some(Self {
            placed: Placed::read(tag, chunk)?,
            yaw,
            pitch,
            stack,
            damage,
            is_critical: number("crit") != 0,
            is_stuck: number("inGround") != 0,
            shake: number("shake").clamp(0, i32::from(i8::MAX)) as u8,
            pickup: Pickup::from_id(number("pickup")),
            life: number("life").clamp(0, i32::from(i16::MAX)) as i16,
            other: tags.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrow(item: &str) -> SavedArrow {
        SavedArrow {
            placed: Placed {
                uuid: [7; 16],
                position: [3.5, 64.05, -2.25],
                velocity: [0.0, -0.05, 1.5],
                on_ground: false,
            },
            yaw: 12.5,
            pitch: -40.0,
            stack: ItemStack::try_new(item, 1, 64).unwrap(),
            damage: 2.0,
            is_critical: true,
            is_stuck: false,
            shake: 3,
            pickup: Pickup::Everybody,
            life: 40,
            other: new_arrow_tags(Some([9; 16])),
        }
    }

    fn read(tag: &Tag) -> Option<SavedArrow> {
        SavedArrow::read(tag, (0, -1), |_| Some(64))
    }

    #[test]
    fn an_arrow_comes_back_from_its_file_as_it_was() {
        for item in [ARROW, "minecraft:tipped_arrow", SPECTRAL_ARROW] {
            let arrow = arrow(item);
            let tag = arrow.tag();
            let back = read(&tag).expect("an arrow");
            assert_eq!(back.tag(), tag);
            assert_eq!(
                (back.placed, back.stack, back.pickup, back.life),
                (arrow.placed, arrow.stack, arrow.pickup, arrow.life)
            );
            assert!(back.is_critical && !back.is_stuck);
            // Not in the chunk of this file.
            assert_eq!(SavedArrow::read(&tag, (5, 5), |_| Some(64)), None);
        }
    }

    #[test]
    fn damaged_arrows_stay_in_their_file() {
        let with = |name: &str, tag: Tag| {
            let Tag::Compound(mut tags) = arrow(ARROW).tag() else {
                unreachable!("an entity is a compound");
            };
            tags.insert(name.to_owned(), tag);
            read(&Tag::Compound(tags))
        };
        assert!(with("damage", Tag::Double(2.5)).is_some());
        assert_eq!(with("damage", Tag::Double(f64::NAN)), None);
        assert_eq!(with("damage", Tag::Double(1.0e9)), None);
        assert_eq!(with("item", Tag::Byte(1)), None);
        let many = ItemStack::try_new(ARROW, 2, 64).unwrap();
        assert_eq!(with("item", stack_tag(&many)), None);
        assert_eq!(with("id", Tag::String("minecraft:pig".to_owned())), None);
        assert_eq!(with("id", Tag::String(SPECTRAL_ARROW.to_owned())), None);
    }
}
