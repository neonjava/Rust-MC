//! Species definitions, constants, dye/wool tables, and `Animal` state for
//! farm animals (`cow`, `pig`, `sheep`, `chicken`), cats, ocelots, wolves, rabbits, foxes,
//! goats and armadillos.
//!
//! Why: separating species metadata, bounds, food/sound tables, and state from
//! the AI tick loop keeps both files concise and readable.
//! Done: `AnimalKind`, `AnimalTypeIds`, `Animal`, wool/dye helpers, and
//! `weapon_damage`.
//! TODO: pig saddling.
//!
//! Sources: entity type IDs (`cow=30`, `pig=101`, `sheep=114`, `chicken=26`)
//! and sound names from Official Java 26.3 `registries.json`; bounds and food
//! rules from minecraft.wiki `Cow`, `Pig`, `Sheep`, `Chicken`.

use std::collections::BTreeMap;

use super::appetite::Appetite;
use super::armadillos::Armadillo;
use super::cats::Cat;
use super::climates::Climate;
use super::foxes::Fox;
use super::goats::Goat;
use super::pounce;
use super::rabbits::Rabbit;
use super::wolves::{self, Wolf};
use crate::server::ProtocolIds;
use crate::server::game::entity_files::ChunkPos;
use crate::server::game::harm::{EASY_DROP, Exposure, Frailty, MobBody, Protection, Shape};
use crate::server::game::mobs::{
    Glances, Habits, Mind, Pose, Rhythm, WALKING_LIMIT, between, speed,
};
use crate::server::game::paths::{Aim, Dares, Route, Traveller, Walker};
use crate::storage::nbt::Tag;
use crate::vanilla::random::RandomSource;

/// Supported passive animal species.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AnimalKind {
    Cow,
    Pig,
    Sheep,
    Chicken,
    Cat,
    Ocelot,
    Wolf,
    Rabbit,
    Fox,
    Goat,
    Armadillo,
}

/// 16 vanilla dye/wool color names indexed by sheep `Color` (`0..=15`).
const WOOL_COLORS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// What makes a kind.
struct Traits {
    name: &'static str,
    id: &'static str,
    spawn_egg: &'static str,
    health: f32,
    /// Its speed attribute, and how much faster it follows, joins and flees.
    speed: f64,
    paces: [f64; 3],
    /// Half the width, the height, and the height of the eyes, grown and young.
    size: Size,
    young: Size,
    food: &'static [&'static str],
    /// Its voices in the order of their registry.
    voices: &'static [VoiceType],
    /// How loud it calls.
    volume: f32,
    /// Whether falls hurt it.
    falls: bool,
}

type Size = (f64, f64, f64);

/// In the order of `AnimalKind::ALL`.
static TRAITS: [Traits; AnimalKind::ALL.len()] = [
    Traits {
        name: "Cow",
        id: "minecraft:cow",
        spawn_egg: "minecraft:cow_spawn_egg",
        health: 10.0,
        speed: 0.2,
        paces: [1.25, 1.25, 2.0],
        size: (0.45, 1.4, 1.3),
        young: (0.225, 0.7, 0.69),
        food: &["minecraft:wheat"],
        voices: &[VoiceType::Classic, VoiceType::Moody],
        volume: 0.4,
        falls: true,
    },
    Traits {
        name: "Pig",
        id: "minecraft:pig",
        spawn_egg: "minecraft:pig_spawn_egg",
        health: 10.0,
        speed: 0.25,
        paces: [1.2, 1.1, 1.25],
        size: (0.45, 0.9, 0.765),
        young: (0.225, 0.45, 0.40625),
        food: &["minecraft:carrot", "minecraft:potato", "minecraft:beetroot"],
        voices: &[VoiceType::Big, VoiceType::Classic, VoiceType::Mini],
        volume: 1.0,
        falls: true,
    },
    Traits {
        name: "Sheep",
        id: "minecraft:sheep",
        spawn_egg: "minecraft:sheep_spawn_egg",
        health: 8.0,
        speed: 0.23,
        paces: [1.1, 1.1, 1.25],
        size: (0.45, 1.3, 1.235),
        young: (0.225, 0.65, 0.65625),
        food: &["minecraft:wheat"],
        voices: &[VoiceType::Classic],
        volume: 1.0,
        falls: true,
    },
    Traits {
        name: "Chicken",
        id: "minecraft:chicken",
        spawn_egg: "minecraft:chicken_spawn_egg",
        health: 4.0,
        speed: 0.25,
        paces: [1.0, 1.1, 1.4],
        size: (0.2, 0.7, 0.644),
        young: (0.1, 0.35, 0.28125),
        food: &[
            "minecraft:wheat_seeds",
            "minecraft:melon_seeds",
            "minecraft:pumpkin_seeds",
            "minecraft:beetroot_seeds",
            "minecraft:torchflower_seeds",
            "minecraft:pitcher_pod",
        ],
        voices: &[VoiceType::Classic, VoiceType::Picky],
        volume: 1.0,
        falls: false,
    },
    Traits {
        name: "Cat",
        id: "minecraft:cat",
        spawn_egg: "minecraft:cat_spawn_egg",
        health: 10.0,
        speed: 0.3,
        paces: [1.0, 1.1, 1.5],
        size: (0.3, 0.7, 0.35),
        young: (0.15, 0.35, 0.34375),
        food: FISH,
        voices: &[VoiceType::Classic, VoiceType::Royal],
        volume: 1.0,
        falls: true,
    },
    Traits {
        name: "Ocelot",
        id: "minecraft:ocelot",
        spawn_egg: "minecraft:ocelot_spawn_egg",
        health: 10.0,
        speed: 0.3,
        paces: [1.0, 1.1, 1.5],
        size: (0.3, 0.7, 0.595),
        young: (0.15, 0.35, 0.34375),
        food: FISH,
        voices: &[VoiceType::Classic],
        volume: 1.0,
        falls: true,
    },
    Traits {
        name: "Wolf",
        id: "minecraft:wolf",
        spawn_egg: "minecraft:wolf_spawn_egg",
        health: 8.0,
        speed: 0.3,
        paces: [1.0, 1.1, 1.5],
        size: (0.3, 0.85, 0.68),
        young: (0.15, 0.425, 0.34375),
        food: wolves::FOOD,
        voices: &[
            VoiceType::Angry,
            VoiceType::Big,
            VoiceType::Classic,
            VoiceType::Cute,
            VoiceType::Grumpy,
            VoiceType::Puglin,
            VoiceType::Sad,
        ],
        volume: 0.4,
        falls: true,
    },
    Traits {
        name: "Rabbit",
        id: "minecraft:rabbit",
        spawn_egg: "minecraft:rabbit_spawn_egg",
        health: 3.0,
        speed: 0.3,
        paces: [1.0, 0.8, 2.2],
        size: (0.245, 0.6, 0.59),
        young: (0.12, 0.4, 0.39),
        food: &[
            "minecraft:carrot",
            "minecraft:golden_carrot",
            "minecraft:dandelion",
        ],
        voices: &[VoiceType::Classic],
        volume: 1.0,
        falls: true,
    },
    Traits {
        name: "Fox",
        id: "minecraft:fox",
        spawn_egg: "minecraft:fox_spawn_egg",
        health: 10.0,
        speed: 0.3,
        paces: [1.2, 1.25, 2.2],
        size: (0.3, 0.7, 0.4),
        young: (0.18, 0.42, 0.344),
        food: &["minecraft:sweet_berries", "minecraft:glow_berries"],
        voices: &[VoiceType::Classic],
        volume: 1.0,
        falls: true,
    },
    Traits {
        name: "Goat",
        id: "minecraft:goat",
        spawn_egg: "minecraft:goat_spawn_egg",
        health: 10.0,
        speed: 0.2,
        paces: [1.25, 1.25, 2.0],
        size: (0.45, 1.3, 1.105),
        young: (0.225, 0.65, 0.594),
        food: &["minecraft:wheat"],
        voices: &[VoiceType::Classic],
        volume: 1.0,
        falls: true,
    },
    Traits {
        name: "Armadillo",
        id: "minecraft:armadillo",
        spawn_egg: "minecraft:armadillo_spawn_egg",
        health: 12.0,
        speed: 0.14,
        paces: [1.25, 1.25, 2.0],
        size: (0.35, 0.65, 0.26),
        young: (0.21, 0.39, 0.21875),
        food: &["minecraft:spider_eye"],
        voices: &[VoiceType::Classic],
        volume: 1.0,
        falls: true,
    },
];

/// What cats and ocelots eat.
const FISH: &[&str] = &["minecraft:cod", "minecraft:salmon"];

impl AnimalKind {
    /// Whether its steps have no sound of their own, so that the ground is heard.
    pub(super) fn walks_softly(self) -> bool {
        matches!(self, Self::Cat | Self::Ocelot | Self::Rabbit | Self::Fox)
    }

    pub const ALL: [Self; 11] = [
        Self::Cow,
        Self::Pig,
        Self::Sheep,
        Self::Chicken,
        Self::Cat,
        Self::Ocelot,
        Self::Wolf,
        Self::Rabbit,
        Self::Fox,
        Self::Goat,
        Self::Armadillo,
    ];
    /// Those of a farm, which appear on grass.
    pub(super) const OF_FARMS: [Self; 4] = [Self::Cow, Self::Pig, Self::Sheep, Self::Chicken];

    /// Whether it is a cat or an ocelot.
    pub(super) fn is_feline(self) -> bool {
        matches!(self, Self::Cat | Self::Ocelot)
    }

    fn traits(self) -> &'static Traits {
        &TRAITS[self as usize]
    }

    pub fn entity_id_name(self) -> &'static str {
        self.traits().id
    }

    pub fn display_name(self) -> &'static str {
        self.traits().name
    }

    pub fn parse(name: &str) -> Option<Self> {
        let short = |id: &'static str| id.trim_start_matches("minecraft:");
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        Self::ALL
            .into_iter()
            .find(|kind| short(kind.traits().id) == name)
    }

    pub fn from_spawn_egg(item: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.traits().spawn_egg == item)
    }

    pub fn max_health(self) -> f32 {
        self.traits().health
    }

    /// The voices its kind has, in the order of their registry.
    pub(super) fn voice_types(self) -> &'static [VoiceType] {
        self.traits().voices
    }

    /// How loud it calls.
    pub(super) fn volume(self) -> f32 {
        self.traits().volume
    }

    /// What it likes to look at.
    pub(super) fn habits(self) -> Habits {
        Habits {
            notices: match self {
                Self::Fox => 24.0,
                Self::Cat | Self::Ocelot | Self::Rabbit => 10.0,
                Self::Wolf => 8.0,
                _ => 6.0,
            },
            glances: match self {
                Self::Cat | Self::Ocelot | Self::Rabbit | Self::Goat => Glances::Never,
                Self::Armadillo => Glances::Aside,
                Self::Wolf => Glances::Seldom(70),
                _ => Glances::Seldom(100),
            },
            neck: match self {
                Self::Goat => 15.0,
                Self::Armadillo => 32.0,
                _ => WALKING_LIMIT,
            },
            looks_ahead: false,
        }
    }

    /// Ticks it is silent at least between two calls.
    pub(super) fn silence(self) -> u32 {
        match self {
            Self::Ocelot => 900,
            _ => 120,
        }
    }

    /// When one that has nothing to do sets off.
    pub(super) fn rhythm(self) -> Rhythm {
        match self {
            Self::Goat => Rhythm::Steady {
                first: 44,
                again: 65,
                rest: [30, 60],
            },
            Self::Armadillo => Rhythm::Restless {
                first: 36,
                again: [52, 65],
                rest: [30, 60],
            },
            _ => Rhythm::USUAL,
        }
    }

    /// How exactly it goes where it wanders.
    pub(super) fn stroll(self) -> Aim {
        match self {
            Self::Goat | Self::Armadillo => Aim::Stroll { stops: 0 },
            _ => Aim::STROLL,
        }
    }

    /// How long it runs about after a blow at least and at most, in ticks.
    pub(super) fn panic(self) -> [u32; 2] {
        match self {
            // It only keeps away from people.
            Self::Ocelot => [0; 2],
            Self::Goat => [108, 148],
            // Then it runs from whoever struck it.
            Self::Fox => [44, 48],
            _ => [40, 64],
        }
    }

    /// Ticks without a push between two legs of its flight, after the one in which it arrived.
    pub(super) fn halts(self) -> u32 {
        match self {
            Self::Fox => 1,
            _ => 2,
        }
    }

    /// Blocks a tick at which it does something.
    pub(super) fn pace(self, does: Doing) -> f64 {
        let [follows, joins, flees] = self.traits().paces;
        let factor = match does {
            Doing::Walks | Doing::Strolls if self == Self::Rabbit => 0.6,
            Doing::Strolls if matches!(self, Self::Cat | Self::Ocelot) => 0.8,
            Doing::Walks | Doing::Strolls => 1.0,
            Doing::Follows => follows,
            Doing::Joins => joins,
            Doing::Flees => flees,
            Doing::Creeps => 0.6,
            // It runs slower from who is close.
            Doing::Shies if self == Self::Fox => 1.6,
            Doing::Bolts if self == Self::Fox => 1.4,
            Doing::Stalks => 1.5,
            // At somebody, with its horns.
            Doing::Bolts if self == Self::Goat => 3.0,
            Doing::Shies => 0.8,
            // It sprints.
            Doing::Bolts => 1.33 * 1.3,
        };
        speed(self.traits().speed, factor)
    }

    fn size(self, baby: bool) -> Size {
        if baby {
            self.traits().young
        } else {
            self.traits().size
        }
    }

    pub fn bounds(self, baby: bool) -> (f64, f64) {
        let (half_width, height, _) = self.size(baby);
        (half_width, height)
    }

    pub fn is_food(self, item: &str) -> bool {
        self.traits().food.contains(&item)
    }
}

/// The voice an animal was born with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::server::game) enum VoiceType {
    #[default]
    Classic,
    Moody,
    Big,
    Mini,
    Picky,
    Royal,
    Angry,
    Cute,
    Grumpy,
    Puglin,
    Sad,
    /// The one of some goats, which no registry has.
    Screaming,
}

impl VoiceType {
    /// Its name in the registry and in saved worlds.
    pub fn name(self) -> &'static str {
        match self {
            Self::Classic => "minecraft:classic",
            Self::Moody => "minecraft:moody",
            Self::Big => "minecraft:big",
            Self::Mini => "minecraft:mini",
            Self::Picky => "minecraft:picky",
            Self::Royal => "minecraft:royal",
            Self::Angry => "minecraft:angry",
            Self::Cute => "minecraft:cute",
            Self::Grumpy => "minecraft:grumpy",
            Self::Puglin => "minecraft:puglin",
            Self::Sad => "minecraft:sad",
            Self::Screaming => "minecraft:screaming",
        }
    }
}

/// What an animal is going somewhere for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Doing {
    /// With nothing in mind.
    Strolls,
    Walks,
    /// After its food.
    Follows,
    /// To the grown animals it belongs to.
    Joins,
    Flees,
    /// Up to a fish or to its prey, crouching.
    Creeps,
    /// Away from somebody it fears, and from one who is close.
    Shies,
    Bolts,
    /// Up to prey that it pounces on.
    Stalks,
}

/// The numbers of the kinds in the protocol, from `registries.json`.
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::server::game) struct AnimalTypeIds([Option<u32>; AnimalKind::ALL.len()]);

impl AnimalTypeIds {
    pub fn from_ids(ids: &ProtocolIds) -> Self {
        Self(AnimalKind::ALL.map(|kind| ids.entity_type_id(kind.entity_id_name())))
    }

    pub fn get(&self, kind: AnimalKind) -> Option<u32> {
        self.0[kind as usize]
    }

    #[cfg(test)]
    pub fn set(&mut self, kind: AnimalKind, id: u32) {
        self.0[kind as usize] = Some(id);
    }

    pub fn any_registered(&self) -> bool {
        self.0.iter().any(Option::is_some)
    }
}

/// Maps `<color>_dye` item name to vanilla wool color byte (`0..=15`).
pub fn dye_color_of(item: &str) -> Option<u8> {
    let short = item.strip_prefix("minecraft:")?.strip_suffix("_dye")?;
    WOOL_COLORS
        .iter()
        .position(|&c| c == short)
        .map(|i| i as u8)
}

/// Maps wool color byte (`0..=15`) to its `minecraft:<color>_wool` item name.
pub fn wool_item_of(color: u8) -> String {
    let name = WOOL_COLORS
        .get(usize::from(color))
        .copied()
        .unwrap_or("white");
    format!("minecraft:{name}_wool")
}

/// One live passive animal entity in the world.
#[derive(Debug, Clone)]
pub(in crate::server::game) struct Animal {
    pub kind: AnimalKind,
    pub entity_id: i32,
    pub uuid: [u8; 16],
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
    pub health: f32,
    /// Negative while a baby (`-24000..0`), `0` once adult.
    pub age: i32,
    /// For how many more ticks a young one shows that it was fed.
    pub glad_ticks: u32,
    pub in_love_ticks: u32,
    pub breed_cooldown: u32,
    pub mate_ticks: u32,
    pub protection: Protection,
    pub exposure: Exposure,
    /// What those who see it were last told of that.
    pub shown: Exposure,
    pub panic_ticks: u32,
    /// The height of the water that it runs to because it burns.
    pub douses_at: Option<f64>,
    /// Ticks until it runs on after a leg of its flight, or walks up to who struck it.
    pub halts: u32,
    pub(super) appetite: Appetite,
    pub dying_ticks: Option<u32>,
    pub wander_target: Option<[f64; 2]>,
    /// The way it is on.
    pub route: Option<Route>,
    /// Sheep wool color (`0..=15`) and sheared flag.
    pub wool_color: u8,
    pub sheared: bool,
    pub voice_type: VoiceType,
    /// What a cow, pig or chicken looks like.
    pub climate: Climate,
    /// For how many more ticks a sheep eats.
    pub meal_ticks: u32,
    /// Ticks until adult chicken lays an egg.
    pub egg_ticks: u32,
    /// What only cats and ocelots have.
    pub(super) cat: Option<Cat>,
    /// What only wolves have.
    pub(super) wolf: Option<Wolf>,
    /// What only rabbits have.
    pub(super) rabbit: Option<Rabbit>,
    /// What only foxes have.
    pub(super) fox: Option<Fox>,
    /// What only goats have.
    pub(super) goat: Option<Goat>,
    /// What only armadillos have.
    pub(super) armadillo: Option<Armadillo>,
    pub mind: Mind,
    pub meta_dirty: bool,
    /// Whether it goes at a foe, and whether it ever did.
    pub charges: bool,
    pub charged: bool,
    pub grew_up: bool,
    /// The tags it was read with; RustMC's own values replace theirs.
    pub other: BTreeMap<String, Tag>,
    /// The chunk whose entity file has it.
    pub saved_in: Option<ChunkPos>,
}

/// How much further than others foxes and goats fall unhurt, in blocks.
const FOX_FALLS: f32 = 2.0;
const GOAT_FALLS: f32 = 10.0;

impl Animal {
    pub fn is_baby(&self) -> bool {
        self.age < 0
    }

    /// Whether it looks for one of its kind to have young with: wild cats and wolves
    /// do not, nor who sits.
    pub(super) fn seeks_mate(&self) -> bool {
        let pet = self.cat.as_ref().map(|cat| &cat.pet);
        let pet = pet.or(self.wolf.as_ref().map(|wolf| &wolf.pet));
        let is_free = self.kind == AnimalKind::Ocelot
            || pet.is_none_or(|pet| pet.owner.is_some() && !pet.sits);
        self.in_love_ticks > 0 && !self.is_baby() && is_free
    }

    /// Lets it look for another place to run to from somebody.
    pub(super) fn forget_refuge(&mut self) {
        let of_cat = self.cat.as_mut().map(|cat| &mut cat.flees_to);
        let of_rabbit = self.rabbit.as_mut().map(|rabbit| &mut rabbit.flees_to);
        let of_fox = self.fox.as_mut().map(|fox| &mut fox.flees_to);
        for refuge in [of_cat, of_rabbit, of_fox].into_iter().flatten() {
            *refuge = None;
        }
    }

    /// Something hurts it, so it runs about for a while.
    pub(super) fn panics(&mut self, random: &mut RandomSource) {
        self.panic_ticks = between(self.kind.panic(), random);
        self.halts = 0;
    }

    /// It on its way somewhere at `speed`.
    pub(super) fn traveller(&self, speed: f64, aim: Aim) -> Traveller {
        /// How far animals look for a way, and foxes, which see prey from so far.
        const RANGE: f64 = 16.0;
        let range = if self.kind == AnimalKind::Fox {
            pounce::SEES
        } else {
            RANGE
        };
        let (half_width, height) = self.bounds();
        Traveller {
            position: self.position,
            on_ground: self.on_ground,
            walker: Walker {
                half_width,
                height,
                deepest: EASY_DROP,
                floats: true,
                dares: Dares {
                    fire: false,
                    water: self.kind == AnimalKind::Chicken || self.douses_at.is_some(),
                },
            },
            aim,
            range,
            speed,
            climbs: false,
        }
    }

    /// How it stands now, for those who see it.
    pub(super) fn pose(&self) -> Pose {
        Pose {
            entity_id: self.entity_id,
            position: self.position,
            velocity: self.velocity,
            yaw: self.yaw,
            pitch: self.pitch,
            head: self.mind.look.head,
            on_ground: self.on_ground,
            glides: false,
        }
    }

    pub fn is_alive(&self) -> bool {
        self.dying_ticks.is_none() && self.health > 0.0
    }

    pub(in crate::server::game) fn bounds(&self) -> (f64, f64) {
        self.kind.bounds(self.is_baby())
    }

    /// The animal as the world finds it.
    pub(in crate::server::game) fn body(&self) -> MobBody {
        let (half_width, height) = self.bounds();
        MobBody {
            position: self.position,
            shape: Shape {
                half_width,
                height,
                eye_height: self.eye_height(),
            },
            on_ground: self.on_ground,
            frailty: Frailty {
                falls: self.kind.traits().falls,
                falls_further: match self.kind {
                    AnimalKind::Fox => FOX_FALLS,
                    AnimalKind::Goat => GOAT_FALLS,
                    _ => 0.0,
                },
                is_pricked: self.kind != AnimalKind::Fox,
                ..Frailty::default()
            },
            exposure: self.exposure,
            health: self.health,
        }
    }

    /// Height of the eyes above the feet.
    pub(in crate::server::game) fn eye_height(&self) -> f64 {
        self.kind.size(self.is_baby()).2
    }

    pub(super) fn distance_sq_to_eye(&self, eye: [f64; 3]) -> f64 {
        let (hw, h) = self.bounds();
        let cx = eye[0].clamp(self.position[0] - hw, self.position[0] + hw);
        let cy = eye[1].clamp(self.position[1], self.position[1] + h);
        let cz = eye[2].clamp(self.position[2] - hw, self.position[2] + hw);
        let dx = eye[0] - cx;
        let dy = eye[1] - cy;
        let dz = eye[2] - cz;
        dx * dx + dy * dy + dz * dz
    }

    #[cfg(test)]
    pub(in crate::server::game) fn new_for_test(
        kind: AnimalKind,
        entity_id: i32,
        position: [f64; 3],
        age: i32,
        wool_color: u8,
        sheared: bool,
    ) -> Self {
        Self {
            kind,
            entity_id,
            uuid: [entity_id as u8; 16],
            position,
            velocity: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            on_ground: true,
            health: kind.max_health(),
            age,
            glad_ticks: 0,
            in_love_ticks: 0,
            breed_cooldown: 0,
            mate_ticks: 0,
            protection: Protection::default(),
            exposure: Exposure::of_mob(&BTreeMap::new(), position[1]),
            shown: Exposure::of_mob(&BTreeMap::new(), position[1]),
            panic_ticks: 0,
            douses_at: None,
            halts: 0,
            appetite: Appetite::default(),
            dying_ticks: None,
            wander_target: None,
            route: None,
            wool_color,
            sheared,
            voice_type: VoiceType::Classic,
            climate: Climate::default(),
            meal_ticks: 0,
            egg_ticks: 6_000,
            cat: Cat::read(kind, &BTreeMap::new()),
            wolf: Wolf::read(kind, &BTreeMap::new(), |_| None),
            rabbit: Rabbit::read(kind, &BTreeMap::new()),
            fox: Fox::read(kind, &BTreeMap::new(), |_| None),
            goat: Goat::read(kind, &BTreeMap::new()),
            armadillo: Armadillo::read(kind, &BTreeMap::new()),
            mind: Mind::default(),
            meta_dirty: false,
            charges: false,
            charged: false,
            grew_up: false,
            other: BTreeMap::new(),
            saved_in: None,
        }
    }
}
