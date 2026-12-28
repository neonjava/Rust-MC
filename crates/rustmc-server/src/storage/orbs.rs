//! Experience orbs as they stand in entity files.
//!
//! Why: what a player lost by dying has to be there after a restart.
//! Done: place, speed, value, how many it is, age, health and fire; all other tags are
//! kept and written back unchanged.
//!
//! Sources: `/data get entity` of orbs on the official Java 26.3 server
//! (docs/provenance/hunger-and-experience.md).

use std::collections::BTreeMap;

use super::entities::{Placed, entity_id};
use super::nbt::Tag;

const ORB: &str = "minecraft:experience_orb";
/// The tag with the ticks for which an entity burns on.
pub const FIRE: &str = "Fire";

/// One orb, or several of one value that merged.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedOrb {
    pub placed: Placed,
    pub yaw: f32,
    pub value: i16,
    pub count: i32,
    /// Ticks it has been there.
    pub age: i16,
    pub health: i16,
    pub fire: i16,
    /// Its other tags.
    pub other: BTreeMap<String, Tag>,
}

/// Tags of a new orb as the official server writes them, which RustMC does not use.
pub fn new_orb_tags() -> BTreeMap<String, Tag> {
    let tags = [
        ("Invulnerable", Tag::Byte(0)),
        ("fall_distance", Tag::Double(0.0)),
        ("Air", Tag::Short(300)),
        ("PortalCooldown", Tag::Int(0)),
    ];
    tags.map(|(name, tag)| (name.to_owned(), tag)).into()
}

impl SavedOrb {
    /// The entity as it stands in a file.
    pub fn tag(self) -> Tag {
        let mut tags = self.other;
        self.placed.write(&mut tags);
        tags.extend(
            [
                ("id", Tag::String(ORB.to_owned())),
                (
                    "Rotation",
                    Tag::List([self.yaw, 0.0].map(Tag::Float).to_vec()),
                ),
                ("Value", Tag::Short(self.value)),
                ("Count", Tag::Int(self.count)),
                ("Age", Tag::Short(self.age)),
                ("Health", Tag::Short(self.health)),
                (FIRE, Tag::Short(self.fire)),
            ]
            .map(|(name, tag)| (name.to_owned(), tag)),
        );
        Tag::Compound(tags)
    }

    /// Reads an entity, if it is an orb in `chunk` that is worth something.
    pub fn read(tag: &Tag, chunk: (i32, i32)) -> Option<Self> {
        let Tag::Compound(tags) = tag else {
            return None;
        };
        if entity_id(tag) != Some(ORB) {
            return None;
        }
        let short = |name, missing| match tag.get(name) {
            Some(Tag::Short(value)) => Some(*value),
            None => Some(missing),
            Some(_) => None,
        };
        let yaw = match tag.get("Rotation").and_then(Tag::as_list) {
            Some([Tag::Float(yaw), ..]) if yaw.is_finite() => *yaw,
            _ => 0.0,
        };
        Some(Self {
            placed: Placed::read(tag, chunk)?,
            yaw,
            value: short("Value", 0).filter(|value| *value > 0)?,
            count: tag.get("Count").map_or(Some(1), Tag::as_i32)?.max(1),
            age: short("Age", 0)?,
            health: short("Health", Self::HEALTH)?,
            fire: short(FIRE, 0)?,
            other: tags.clone(),
        })
    }

    /// Health of an orb that appears.
    pub const HEALTH: i16 = 5;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn orb() -> SavedOrb {
        SavedOrb {
            placed: Placed {
                uuid: [7; 16],
                position: [1.5, 64.0, -3.5],
                velocity: [0.1, -0.2, 0.0],
                on_ground: true,
            },
            yaw: 90.0,
            value: 2_477,
            count: 40,
            age: 5_999,
            health: 2,
            fire: 159,
            other: new_orb_tags(),
        }
    }

    #[test]
    fn an_orb_comes_back_as_it_was() {
        let tag = orb().tag();
        let read = SavedOrb::read(&tag, (0, -1)).expect("an orb");
        assert_eq!(read.clone().tag(), tag);
        assert_eq!((read.value, read.count, read.age), (2_477, 40, 5_999));
        assert_eq!((read.health, read.fire, read.yaw), (2, 159, 90.0));
    }

    #[test]
    fn what_is_no_good_orb_stays_in_its_file() {
        let changed = |name: &str, tag: Tag| {
            let Tag::Compound(mut tags) = orb().tag() else {
                panic!("a compound");
            };
            tags.insert(name.to_owned(), tag);
            SavedOrb::read(&Tag::Compound(tags), (0, -1))
        };
        assert_eq!(SavedOrb::read(&orb().tag(), (0, 0)), None);
        assert_eq!(changed("Value", Tag::Short(0)), None);
        assert_eq!(changed("Age", Tag::String("old".to_owned())), None);
        let few = changed("Count", Tag::Int(-3)).expect("an orb");
        assert_eq!(few.count, 1);
    }
}
