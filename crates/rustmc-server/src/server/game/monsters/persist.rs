//! Monsters between the world and its files.
//!
//! Why: a monster that was near a player must not vanish because the server
//! restarted, or a world would be safer after a restart.
//! Done: what each kind adds to the tags all mobs have.
//! TODO: what monsters wear is kept but not shown.
//!
//! Sources: the files the official 26.3 server wrote (docs/provenance/saved-files.md).

use super::Monster;
use crate::server::game::entity_files::{ChunkPos, Kept};
use crate::storage::mobs::SavedMob;
use crate::storage::nbt::{Tag, compound};

/// What a mob holds and wears. A skeleton without a bow would not shoot on the
/// official server.
const EQUIPMENT: &str = "equipment";
/// Whether a creeper is charged.
pub(super) const POWERED: &str = "powered";
/// Whether somebody lit it.
pub(super) const LIT: &str = "ignited";
/// Whether a zombie is young, and whether a bogged lost its mushrooms.
pub(super) const YOUNG: &str = "IsBaby";
pub(super) const SHEARED: &str = "sheared";

impl Kept for Monster {
    fn uuid(&self) -> [u8; 16] {
        self.uuid
    }

    fn position(&self) -> [f64; 3] {
        self.position
    }

    fn saved_in(&mut self) -> &mut Option<ChunkPos> {
        &mut self.saved_in
    }

    fn tag(&self) -> Option<Tag> {
        self.is_alive().then(|| self.saved().tag())
    }
}

impl Monster {
    /// It as it stands in a file.
    pub(super) fn saved(&self) -> SavedMob {
        let mut mob = SavedMob::new(
            self.kind.entity_id_name(),
            self.uuid,
            self.position,
            self.yaw,
            self.health,
        );
        mob.placed.velocity = self.velocity;
        mob.placed.on_ground = self.on_ground;
        mob.pitch = self.pitch;
        if self.kind.bow().is_some() {
            let bow = compound(&[
                ("id", Tag::String("minecraft:bow".to_owned())),
                ("count", Tag::Int(1)),
            ]);
            let holds = compound(&[("mainhand", bow)]);
            mob.other.insert(EQUIPMENT.to_owned(), holds);
        }
        mob.other.extend(self.other.clone());
        if self.is_charged {
            mob.other.insert(POWERED.to_owned(), Tag::Byte(1));
        }
        if self.is_lit {
            mob.other.insert(LIT.to_owned(), Tag::Byte(1));
        }
        if self.is_sheared {
            mob.other.insert(SHEARED.to_owned(), Tag::Byte(1));
        }
        if let Some(hopper) = &self.hopper {
            hopper.write(&mut mob.other);
        }
        if let Some(ender) = &self.ender {
            ender.write(&mut mob.other);
        }
        if let Some(vermin) = &self.vermin {
            vermin.write(&mut mob.other);
        }
        if let Some(flyer) = &self.flyer {
            flyer.write(&mut mob.other);
        }
        self.turning.write(self.kind, &mut mob.other);
        self.exposure.write(&mut mob.other, self.position[1]);
        mob
    }
}

#[cfg(test)]
mod tests {
    use super::super::MonsterKind;
    use super::*;

    #[test]
    fn a_charged_creeper_is_saved_as_powered() {
        let mut creeper = Monster::new_for_test(MonsterKind::Creeper, 3, [0.0; 3]);
        let saved = |creeper: &Monster| match creeper.tag() {
            Some(Tag::Compound(tags)) => tags.get(POWERED).cloned(),
            _ => panic!("no compound"),
        };
        assert_eq!(saved(&creeper), None);
        creeper.is_charged = true;
        assert_eq!(saved(&creeper), Some(Tag::Byte(1)));
    }
}
