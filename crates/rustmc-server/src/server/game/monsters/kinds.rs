//! What tells one kind of monster from another: health, size, pace, voice.
//!
//! Why: a husk is a zombie in most ways. One table with a family for each kind
//! keeps the behaviour in one place and the differences in another.
//! Done: the four first monsters and their relatives, slimes, endermen, witches, silverfish,
//! endermites and phantoms.
//! TODO: the higher step of drowned and endermen (one block), that they swim, their tridents;
//! giants and wither skeletons.
//!
//! Sources: `/attribute`, sizes from hits and sounds of all kinds on the official
//! Java 26.3 server (docs/provenance/animals-and-monsters.md); entity types and
//! sounds in `reports/registries.json`.

use super::super::combat::Difficulty;
use super::super::harm::Frailty;
use super::super::mobs::{Glances, Habits, Rhythm, WALKING_LIMIT, speed};
use crate::server::ProtocolIds;
use crate::server::game::effects::EffectKind;

/// What a kind behaves like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::server::game) enum Family {
    Zombie,
    Skeleton,
    Spider,
    Creeper,
    Slime,
    Enderman,
    Witch,
    /// Silverfish and endermites.
    Vermin,
    Phantom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MonsterKind {
    Zombie,
    Skeleton,
    Spider,
    Creeper,
    Husk,
    ZombieVillager,
    Drowned,
    Stray,
    Bogged,
    Parched,
    CaveSpider,
    Slime,
    Enderman,
    Witch,
    Silverfish,
    Endermite,
    Phantom,
}

/// Half the width, the height, and the height of the eyes.
type Size = (f64, f64, f64);

/// The names of its sounds.
/// What is heard when a kind walks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Own(&'static str),
    /// That of the block below.
    Ground,
    Silent,
}

struct Voice {
    ambient: Option<&'static str>,
    step: Step,
    hurt: &'static str,
    death: &'static str,
}

/// The sounds of a kind that has all of them.
macro_rules! voice {
    ($kind:literal) => {
        Voice {
            ambient: Some(concat!("minecraft:entity.", $kind, ".ambient")),
            step: Step::Own(concat!("minecraft:entity.", $kind, ".step")),
            hurt: concat!("minecraft:entity.", $kind, ".hurt"),
            death: concat!("minecraft:entity.", $kind, ".death"),
        }
    };
}

/// How a skeleton shoots.
pub(super) struct Bow {
    /// Ticks from a shot to raising the bow again, on Hard and otherwise.
    pub rest: (u32, u32),
    /// What its arrows do besides hurting, and for how many ticks.
    pub effect: Option<(EffectKind, u32)>,
}

struct Traits {
    name: &'static str,
    id: &'static str,
    spawn_egg: &'static str,
    family: Family,
    health: f32,
    size: Size,
    /// The size of its young, if it can have any.
    young: Option<Size>,
    burns_by_day: bool,
    /// Whether frost cannot hurt it.
    stands_frost: bool,
    voice: Voice,
    bow: Option<Bow>,
}

const ZOMBIE_SIZE: Size = (0.3, 1.95, 1.74);
const SKELETON_SIZE: Size = (0.3, 1.99, 1.74);

/// Young zombies differ only in their eyes.
const fn young(eyes: f64) -> Option<Size> {
    Some((0.245, 0.98, eyes))
}

/// Skeletons and strays shoot more often than bogged and parched.
const QUICK: (u32, u32) = (20, 40);
const SLOW: (u32, u32) = (50, 70);

/// The kinds of `MonsterKind`, in its order.
static TRAITS: [Traits; MonsterKind::ALL.len()] = [
    Traits {
        name: "Zombie",
        id: "minecraft:zombie",
        spawn_egg: "minecraft:zombie_spawn_egg",
        family: Family::Zombie,
        health: 20.0,
        size: ZOMBIE_SIZE,
        young: young(0.775),
        burns_by_day: true,
        stands_frost: false,
        voice: voice!("zombie"),
        bow: None,
    },
    Traits {
        name: "Skeleton",
        id: "minecraft:skeleton",
        spawn_egg: "minecraft:skeleton_spawn_egg",
        family: Family::Skeleton,
        health: 20.0,
        size: SKELETON_SIZE,
        young: None,
        burns_by_day: true,
        stands_frost: true,
        voice: voice!("skeleton"),
        bow: Some(Bow {
            rest: QUICK,
            effect: None,
        }),
    },
    Traits {
        name: "Spider",
        id: "minecraft:spider",
        spawn_egg: "minecraft:spider_spawn_egg",
        family: Family::Spider,
        health: 16.0,
        size: (0.7, 0.9, 0.65),
        young: None,
        burns_by_day: false,
        stands_frost: false,
        voice: voice!("spider"),
        bow: None,
    },
    Traits {
        name: "Creeper",
        id: "minecraft:creeper",
        spawn_egg: "minecraft:creeper_spawn_egg",
        family: Family::Creeper,
        health: 20.0,
        size: (0.3, 1.7, 1.445),
        young: None,
        burns_by_day: false,
        stands_frost: false,
        // It is silent, and its steps sound like the ground.
        voice: Voice {
            ambient: None,
            step: Step::Ground,
            hurt: "minecraft:entity.creeper.hurt",
            death: "minecraft:entity.creeper.death",
        },
        bow: None,
    },
    Traits {
        name: "Husk",
        id: "minecraft:husk",
        spawn_egg: "minecraft:husk_spawn_egg",
        family: Family::Zombie,
        health: 20.0,
        size: ZOMBIE_SIZE,
        young: young(0.825),
        burns_by_day: false,
        stands_frost: false,
        voice: voice!("husk"),
        bow: None,
    },
    Traits {
        name: "Zombie Villager",
        id: "minecraft:zombie_villager",
        spawn_egg: "minecraft:zombie_villager_spawn_egg",
        family: Family::Zombie,
        health: 20.0,
        size: ZOMBIE_SIZE,
        young: young(0.67),
        burns_by_day: true,
        stands_frost: false,
        voice: voice!("zombie_villager"),
        bow: None,
    },
    Traits {
        name: "Drowned",
        id: "minecraft:drowned",
        spawn_egg: "minecraft:drowned_spawn_egg",
        family: Family::Zombie,
        health: 20.0,
        size: ZOMBIE_SIZE,
        young: young(0.775),
        burns_by_day: true,
        stands_frost: false,
        voice: voice!("drowned"),
        bow: None,
    },
    Traits {
        name: "Stray",
        id: "minecraft:stray",
        spawn_egg: "minecraft:stray_spawn_egg",
        family: Family::Skeleton,
        health: 20.0,
        size: SKELETON_SIZE,
        young: None,
        burns_by_day: true,
        stands_frost: true,
        voice: voice!("stray"),
        bow: Some(Bow {
            rest: QUICK,
            effect: Some((EffectKind::Slowness, 600)),
        }),
    },
    Traits {
        name: "Bogged",
        id: "minecraft:bogged",
        spawn_egg: "minecraft:bogged_spawn_egg",
        family: Family::Skeleton,
        health: 16.0,
        size: SKELETON_SIZE,
        young: None,
        burns_by_day: true,
        stands_frost: false,
        voice: voice!("bogged"),
        bow: Some(Bow {
            rest: SLOW,
            effect: Some((EffectKind::Poison, 100)),
        }),
    },
    Traits {
        name: "Parched",
        id: "minecraft:parched",
        spawn_egg: "minecraft:parched_spawn_egg",
        family: Family::Skeleton,
        health: 16.0,
        size: SKELETON_SIZE,
        young: None,
        burns_by_day: false,
        stands_frost: false,
        voice: voice!("parched"),
        bow: Some(Bow {
            rest: SLOW,
            effect: Some((EffectKind::Weakness, 600)),
        }),
    },
    Traits {
        name: "Cave Spider",
        id: "minecraft:cave_spider",
        spawn_egg: "minecraft:cave_spider_spawn_egg",
        family: Family::Spider,
        health: 12.0,
        size: (0.35, 0.5, 0.45),
        young: None,
        burns_by_day: false,
        stands_frost: false,
        voice: voice!("spider"),
        bow: None,
    },
    Traits {
        name: "Slime",
        id: "minecraft:slime",
        spawn_egg: "minecraft:slime_spawn_egg",
        family: Family::Slime,
        // Those of the smallest; `hopping` makes the others of them.
        health: 1.0,
        size: (0.26, 0.52, 0.325),
        young: None,
        burns_by_day: false,
        stands_frost: false,
        voice: Voice {
            ambient: None,
            step: Step::Ground,
            hurt: "minecraft:entity.slime.hurt",
            death: "minecraft:entity.slime.death",
        },
        bow: None,
    },
    Traits {
        name: "Enderman",
        id: "minecraft:enderman",
        spawn_egg: "minecraft:enderman_spawn_egg",
        family: Family::Enderman,
        health: 40.0,
        size: (0.3, 2.9, 2.55),
        young: None,
        burns_by_day: false,
        stands_frost: false,
        // Its steps sound like the ground.
        voice: Voice {
            ambient: Some("minecraft:entity.enderman.ambient"),
            step: Step::Ground,
            hurt: "minecraft:entity.enderman.hurt",
            death: "minecraft:entity.enderman.death",
        },
        bow: None,
    },
    Traits {
        name: "Witch",
        id: "minecraft:witch",
        spawn_egg: "minecraft:witch_spawn_egg",
        family: Family::Witch,
        health: 26.0,
        size: (0.3, 1.95, 1.62),
        young: None,
        burns_by_day: false,
        stands_frost: false,
        // Her steps sound like the ground.
        voice: Voice {
            ambient: Some("minecraft:entity.witch.ambient"),
            step: Step::Ground,
            hurt: "minecraft:entity.witch.hurt",
            death: "minecraft:entity.witch.death",
        },
        bow: None,
    },
    // Both have a sound for steps in the game, but none is heard when they walk.
    Traits {
        name: "Silverfish",
        id: "minecraft:silverfish",
        spawn_egg: "minecraft:silverfish_spawn_egg",
        family: Family::Vermin,
        health: 8.0,
        size: (0.2, 0.3, 0.13),
        young: None,
        burns_by_day: false,
        stands_frost: false,
        voice: Voice {
            ambient: Some("minecraft:entity.silverfish.ambient"),
            step: Step::Silent,
            hurt: "minecraft:entity.silverfish.hurt",
            death: "minecraft:entity.silverfish.death",
        },
        bow: None,
    },
    Traits {
        name: "Endermite",
        id: "minecraft:endermite",
        spawn_egg: "minecraft:endermite_spawn_egg",
        family: Family::Vermin,
        health: 8.0,
        size: (0.2, 0.3, 0.13),
        young: None,
        burns_by_day: false,
        stands_frost: false,
        voice: Voice {
            ambient: Some("minecraft:entity.endermite.ambient"),
            step: Step::Silent,
            hurt: "minecraft:entity.endermite.hurt",
            death: "minecraft:entity.endermite.death",
        },
        bow: None,
    },
    Traits {
        name: "Phantom",
        id: "minecraft:phantom",
        spawn_egg: "minecraft:phantom_spawn_egg",
        family: Family::Phantom,
        health: 20.0,
        // That of the smallest; `flying` makes the others of it.
        size: (0.45, 0.5, 0.175),
        young: None,
        burns_by_day: true,
        stands_frost: false,
        // Clients let its wings flap.
        voice: Voice {
            ambient: Some("minecraft:entity.phantom.ambient"),
            step: Step::Silent,
            hurt: "minecraft:entity.phantom.hurt",
            death: "minecraft:entity.phantom.death",
        },
        bow: None,
    },
];

/// How much faster young ones are.
const YOUNG_PACE: f64 = 1.5;

impl MonsterKind {
    pub const ALL: [Self; 17] = [
        Self::Zombie,
        Self::Skeleton,
        Self::Spider,
        Self::Creeper,
        Self::Husk,
        Self::ZombieVillager,
        Self::Drowned,
        Self::Stray,
        Self::Bogged,
        Self::Parched,
        Self::CaveSpider,
        Self::Slime,
        Self::Enderman,
        Self::Witch,
        Self::Silverfish,
        Self::Endermite,
        Self::Phantom,
    ];

    fn traits(self) -> &'static Traits {
        &TRAITS[self as usize]
    }

    pub(in crate::server::game) fn family(self) -> Family {
        self.traits().family
    }

    pub fn display_name(self) -> &'static str {
        self.traits().name
    }

    /// Its name in the entity-type registry.
    pub fn entity_id_name(self) -> &'static str {
        self.traits().id
    }

    pub fn parse(name: &str) -> Option<Self> {
        let is_it = |kind: &Self| {
            let id = kind.entity_id_name();
            id == name || id.strip_prefix("minecraft:") == Some(name)
        };
        Self::ALL.into_iter().find(is_it)
    }

    pub fn from_spawn_egg(item: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.traits().spawn_egg == item)
    }

    pub fn max_health(self) -> f32 {
        self.traits().health
    }

    /// Whether there are young ones.
    pub(super) fn has_young(self) -> bool {
        self.traits().young.is_some()
    }

    /// Whether it stays up in water. Others sink.
    pub(super) fn floats(self) -> bool {
        matches!(
            self.family(),
            Family::Spider
                | Family::Creeper
                | Family::Slime
                | Family::Enderman
                | Family::Witch
                | Family::Vermin
        )
    }

    /// Whether it goes up walls.
    /// How much faster it gets in each tick of a fall than others, in blocks a tick.
    pub(super) fn heavier(self) -> f64 {
        if self == Self::Drowned { 0.008 } else { 0.0 }
    }

    pub(super) fn climbs(self) -> bool {
        self.family() == Family::Spider
    }

    pub(super) fn size(self, is_young: bool) -> Size {
        let traits = self.traits();
        traits.young.filter(|_| is_young).unwrap_or(traits.size)
    }

    /// Armor points it has without wearing any.
    pub(super) fn armor(self) -> f32 {
        match self.family() {
            Family::Zombie => 2.0,
            _ => 0.0,
        }
    }

    pub(super) fn chase_range(self) -> f64 {
        match self.family() {
            Family::Zombie => 35.0,
            Family::Enderman => 64.0,
            _ => 16.0,
        }
    }

    /// What it likes to look at. Silverfish look at nothing.
    pub(super) fn habits(self) -> Habits {
        if self == Self::Silverfish {
            return Habits::BLIND;
        }
        Habits {
            notices: 8.0,
            glances: Glances::Seldom(70),
            neck: WALKING_LIMIT,
            looks_ahead: self == Self::Endermite,
        }
    }

    /// When one that has nothing to do sets off.
    pub(super) fn rhythm(self) -> Rhythm {
        match self {
            Self::Silverfish => Rhythm::Seldom(20),
            Self::Drowned => Rhythm::Seldom(240),
            _ => Rhythm::USUAL,
        }
    }

    /// Blocks a tick, when it `hunts` and when it only wanders.
    pub(super) fn pace(self, hunts: bool, is_young: bool) -> f64 {
        let (attribute, idle) = match self.family() {
            Family::Zombie => (0.23, 1.0),
            Family::Skeleton => (0.25, 1.0),
            Family::Spider => (0.3, 0.8),
            Family::Creeper => (0.25, 0.8),
            Family::Witch | Family::Vermin => (0.25, 1.0),
            // One hops, the other flies: `hopping` and `flying`.
            Family::Slime | Family::Phantom => (0.0, 0.0),
            // Its anger adds to its speed.
            Family::Enderman if hunts => (0.45, 1.0),
            Family::Enderman => (0.3, 1.0),
        };
        let attribute = if is_young {
            attribute * YOUNG_PACE
        } else {
            attribute
        };
        speed(attribute, if hunts { 1.0 } else { idle })
    }

    /// Whether it is a skeleton, which wolves hunt.
    pub(in crate::server::game) fn is_skeleton(self) -> bool {
        self.family() == Family::Skeleton
    }

    pub(super) fn melee_damage(self, difficulty: Difficulty) -> f32 {
        if self == Self::Silverfish {
            return match difficulty {
                Difficulty::Peaceful => 0.0,
                Difficulty::Easy | Difficulty::Normal => 1.0,
                Difficulty::Hard => 1.5,
            };
        }
        match (self.family(), difficulty) {
            (_, Difficulty::Peaceful) => 0.0,
            (Family::Zombie, Difficulty::Easy) => 2.5,
            (Family::Zombie, Difficulty::Normal) => 3.0,
            (Family::Zombie, Difficulty::Hard) => 4.5,
            (Family::Spider | Family::Vermin, Difficulty::Hard) => 3.0,
            (Family::Enderman, Difficulty::Easy) => 4.5,
            (Family::Enderman, Difficulty::Normal) => 7.0,
            (Family::Enderman, Difficulty::Hard) => 10.5,
            _ => 2.0,
        }
    }

    /// Whether healing hurts it and harm heals it.
    pub(in crate::server::game) fn is_undead(self) -> bool {
        matches!(
            self.family(),
            Family::Zombie | Family::Skeleton | Family::Phantom
        )
    }

    pub(super) fn frailty(self) -> Frailty {
        Frailty {
            falls_further: 0.0,
            falls: self.family() != Family::Phantom,
            drowns: !self.is_undead(),
            freezes: !self.traits().stands_frost,
            burns_in_sunlight: self.traits().burns_by_day,
            hates_water: self.family() == Family::Enderman,
            is_poisoned: !self.is_undead() && self.family() != Family::Spider,
            is_pricked: true,
        }
    }

    pub(super) fn bow(self) -> Option<&'static Bow> {
        self.traits().bow.as_ref()
    }

    pub(super) fn ambient_sound(self, in_water: bool) -> Option<&'static str> {
        if self == Self::Drowned && in_water {
            return Some("minecraft:entity.drowned.ambient_water");
        }
        self.traits().voice.ambient
    }

    /// How its feet sound.
    pub(super) fn step(self) -> Step {
        self.traits().voice.step
    }

    pub(super) fn hurt_sound(self, in_water: bool) -> &'static str {
        if self == Self::Drowned && in_water {
            return "minecraft:entity.drowned.hurt_water";
        }
        self.traits().voice.hurt
    }

    pub(super) fn death_sound(self, in_water: bool) -> &'static str {
        if self == Self::Drowned && in_water {
            return "minecraft:entity.drowned.death_water";
        }
        self.traits().voice.death
    }
}

/// The number of each kind in the registry of entity types, if it is there.
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::server::game) struct MonsterTypeIds([Option<u32>; MonsterKind::ALL.len()]);

impl MonsterTypeIds {
    pub fn from_ids(ids: &ProtocolIds) -> Self {
        Self(MonsterKind::ALL.map(|kind| ids.entity_type_id(kind.entity_id_name())))
    }

    pub fn get(&self, kind: MonsterKind) -> Option<u32> {
        self.0[kind as usize]
    }

    pub fn any_registered(&self) -> bool {
        self.0.iter().any(Option::is_some)
    }

    #[cfg(test)]
    pub fn all_for_test() -> Self {
        Self(MonsterKind::ALL.map(|kind| Some(kind as u32)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_in_the_order_of_the_kinds() {
        for (place, kind) in MonsterKind::ALL.into_iter().enumerate() {
            assert_eq!(kind as usize, place);
            let short = kind.entity_id_name().strip_prefix("minecraft:").unwrap();
            assert_eq!(MonsterKind::parse(short), Some(kind));
            assert_eq!(MonsterKind::parse(kind.entity_id_name()), Some(kind));
            let title = kind.display_name().to_lowercase().replace(' ', "_");
            assert_eq!(title, short);
            let egg = format!("minecraft:{short}_spawn_egg");
            assert_eq!(MonsterKind::from_spawn_egg(&egg), Some(kind));
            assert_eq!(kind.bow().is_some(), kind.family() == Family::Skeleton);
            assert_eq!(kind.has_young(), kind.family() == Family::Zombie);
        }
        assert_eq!(MonsterKind::parse("cow"), None);
    }

    #[test]
    fn young_ones_are_small_and_quick() {
        let husk = MonsterKind::Husk;
        assert_eq!(husk.size(true), (0.245, 0.98, 0.825));
        assert!(husk.pace(true, true) > husk.pace(true, false) * 1.4);
        // There is no young skeleton.
        let stray = MonsterKind::Stray;
        assert_eq!(stray.size(true), stray.size(false));
    }
}
