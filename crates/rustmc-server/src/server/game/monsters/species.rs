//! One monster in the world: what it does now and how it stands.
//!
//! Why: the tick, the packets and the files of monsters all need the same state.
//! What its kind is like is in `kinds`.
//!
//! Sources: minecraft.wiki `Zombie`, `Skeleton`, `Spider` and `Creeper`.

use std::collections::BTreeMap;

use super::enderman::Ender;
use super::flying::Flyer;
use super::hopping::Hopper;
use super::hunt::Hunt;
use super::infesting::Vermin;
use super::kinds::MonsterKind;
use super::turning::Turning;
use super::villager::Villager;
use super::witch::Witch;
use crate::server::game::entity_files::ChunkPos;
use crate::server::game::harm::mobs::Frailty;
use crate::server::game::harm::{Exposure, MobBody, Protection, Shape};
use crate::server::game::mobs::{Mind, Pose};
use crate::server::game::paths::{Aim, Dares, Route, Traveller, Walker};
use crate::storage::nbt::Tag;

const HOSTILE_XP_REWARD: u32 = 5;
const ENDERMITE_XP_REWARD: u32 = 3;
/// What a young one leaves instead.
const YOUNG_XP_REWARD: u32 = 12;

/// One live hostile monster entity in the world.
#[derive(Debug, Clone)]
pub(in crate::server::game) struct Monster {
    pub kind: MonsterKind,
    pub entity_id: i32,
    pub uuid: [u8; 16],
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
    pub health: f32,
    pub protection: Protection,
    pub attack_cooldown: u32,
    pub dying_ticks: Option<u32>,
    pub exposure: Exposure,
    /// What those who see it were last told of that.
    pub shown: Exposure,
    pub swelling: bool,
    pub swell_changed: bool,
    /// How long the bow has been drawn, if it is up.
    pub bow_ticks: Option<u32>,
    pub bow_changed: bool,
    pub fuse_ticks: u32,
    /// Whether somebody lit this creeper, which explodes then wherever everybody is.
    pub is_lit: bool,
    /// Whether lightning struck this creeper.
    pub is_charged: bool,
    /// Whether somebody took the mushrooms of this bogged.
    pub is_sheared: bool,
    /// Whether it is a young one, which stays so.
    pub is_young: bool,
    /// What a zombie villager was.
    pub villager: Option<Villager>,
    /// The size and the hops of a slime.
    pub hopper: Option<Hopper>,
    /// What an enderman notices, and what it carries.
    pub ender: Option<Ender>,
    /// What a witch drinks, and what her potions do to her.
    pub witch: Option<Witch>,
    /// How a silverfish calls others, and how old an endermite is.
    pub vermin: Option<Vermin>,
    /// The size of a phantom, and where it flies.
    pub flyer: Option<Flyer>,
    /// Whether a creeper runs from a cat now.
    pub flees: bool,
    /// How far it is on its way to become another kind.
    pub turning: Turning,
    /// The share of a push that it does not feel.
    pub toughness: f64,
    pub provoked_ticks: u32,
    pub hunt: Hunt,
    /// Whether it looks angry: a zombie raises its arms.
    pub is_angry: bool,
    pub looked_angry: bool,
    /// Ticks since a player was near or hurt it.
    pub left_alone_ticks: u32,
    pub wander_target: Option<[f64; 2]>,
    /// The way it is on.
    pub route: Option<Route>,
    pub mind: Mind,
    pub meta_dirty: bool,
    /// The tags it was read with; RustMC's own values replace theirs.
    pub other: BTreeMap<String, Tag>,
    /// The chunk whose entity file has it.
    pub saved_in: Option<ChunkPos>,
}

impl Monster {
    /// Half its width, its height, and the height of its eyes.
    fn size(&self) -> (f64, f64, f64) {
        let (half_width, height, eyes) = self.kind.size(self.is_young);
        let times = match (&self.hopper, &self.flyer) {
            (Some(hopper), _) => f64::from(hopper.size),
            (None, Some(flyer)) => flyer.times(),
            (None, None) => 1.0,
        };
        (half_width * times, height * times, eyes * times)
    }

    /// Height of its eyes above its feet.
    pub fn eye_height(&self) -> f64 {
        self.size().2
    }

    /// Half its width, and its height.
    pub fn bounds(&self) -> (f64, f64) {
        let (half_width, height, _) = self.size();
        (half_width, height)
    }

    /// Blocks a tick, when it `hunts` and when it only wanders.
    pub(super) fn pace(&self, hunts: bool) -> f64 {
        let haste = self.witch.as_ref().map_or(1.0, Witch::haste);
        self.kind.pace(hunts, self.is_young) * haste * haste
    }

    /// Whether it can look for a way now: on the ground, and drowned also in the air.
    pub(super) fn plans_ways(&self) -> bool {
        self.on_ground || self.kind == MonsterKind::Drowned
    }

    /// The step of a spider whose way is behind it and that is not there yet.
    pub(super) fn runs_on(&mut self) -> [f64; 2] {
        let (half_width, _) = self.bounds();
        let climbs = self.kind.climbs();
        let route = self.route.as_mut().filter(|_| climbs);
        let step = route.and_then(|route| route.runs_on(self.position, half_width * 2.0));
        step.unwrap_or_default()
    }

    /// It on its way somewhere at `speed`, down drops of up to `deepest`
    /// blocks. It looks no farther than `range`.
    pub(super) fn traveller(
        &self,
        speed: f64,
        deepest: i32,
        (range, aim): (f64, Aim),
    ) -> Traveller {
        let (half_width, height) = self.bounds();
        Traveller {
            position: self.position,
            on_ground: self.plans_ways(),
            walker: Walker {
                half_width,
                height,
                deepest,
                floats: self.kind.floats(),
                dares: Dares {
                    fire: true,
                    water: false,
                },
            },
            aim,
            range,
            speed,
            climbs: self.kind.climbs(),
        }
    }

    /// What it calls now, in water or not. An angry enderman screams.
    pub(super) fn call(&self, in_water: bool) -> Option<&'static str> {
        if self.ender.as_ref().is_some_and(|ender| ender.is_angry) {
            return Some("minecraft:entity.enderman.scream");
        }
        self.kind.ambient_sound(in_water)
    }

    /// Where its eyes are.
    pub(super) fn eyes(&self) -> [f64; 3] {
        let [x, y, z] = self.position;
        [x, y + self.eye_height(), z]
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
            glides: self.flyer.is_some(),
        }
    }

    pub fn max_health(&self) -> f32 {
        let slime = self.hopper.as_ref().map(Hopper::health);
        slime.unwrap_or(self.kind.max_health())
    }

    /// The experience it leaves.
    pub(super) fn reward(&self) -> u32 {
        match &self.hopper {
            Some(hopper) => u32::from(hopper.size),
            None if self.kind == MonsterKind::Endermite => ENDERMITE_XP_REWARD,
            None if self.is_young => YOUNG_XP_REWARD,
            None => HOSTILE_XP_REWARD,
        }
    }

    pub fn is_alive(&self) -> bool {
        self.dying_ticks.is_none() && self.health > 0.0
    }

    /// What can hurt it now.
    fn frailty(&self) -> Frailty {
        let mut frailty = self.kind.frailty();
        frailty.drowns &= !self.witch.as_ref().is_some_and(Witch::breathes_under_water);
        frailty
    }

    /// The monster as the world finds it.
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
            frailty: self.frailty(),
            exposure: self.exposure,
            health: self.health,
        }
    }

    pub(super) fn distance_sq_to_eye(&self, eye: [f64; 3]) -> f64 {
        let (hw, h) = self.bounds();
        let cx = eye[0].clamp(self.position[0] - hw, self.position[0] + hw);
        let cy = eye[1].clamp(self.position[1], self.position[1] + h);
        let cz = eye[2].clamp(self.position[2] - hw, self.position[2] + hw);
        (eye[0] - cx).powi(2) + (eye[1] - cy).powi(2) + (eye[2] - cz).powi(2)
    }

    #[cfg(test)]
    pub(in crate::server::game) fn new_for_test(
        kind: MonsterKind,
        entity_id: i32,
        position: [f64; 3],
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
            protection: Protection::default(),
            attack_cooldown: 0,
            dying_ticks: None,
            exposure: Exposure::of_mob(&BTreeMap::new(), position[1]),
            shown: Exposure::of_mob(&BTreeMap::new(), position[1]),
            swelling: false,
            swell_changed: false,
            bow_ticks: None,
            bow_changed: false,
            fuse_ticks: 0,
            is_lit: false,
            is_charged: false,
            is_sheared: false,
            is_young: false,
            villager: None,
            hopper: Hopper::of(kind, &BTreeMap::new(), 0.0),
            ender: Ender::of(kind),
            witch: Witch::of(kind),
            vermin: Vermin::of(kind, &BTreeMap::new()),
            flyer: Flyer::of(kind, &BTreeMap::new()),
            flees: false,
            turning: Turning::default(),
            toughness: 0.0,
            provoked_ticks: 0,
            hunt: Hunt::default(),
            is_angry: false,
            looked_angry: false,
            left_alone_ticks: 0,
            wander_target: None,
            route: None,
            mind: Mind::default(),
            meta_dirty: false,
            other: BTreeMap::new(),
            saved_in: None,
        }
    }
}
