//! What the world itself does to a body: lava, fire, water, walls, hot or
//! sharp blocks, the cold of powder snow (`freeze`) and the end of a fall
//! (`landing`), for players here and for animals and monsters in `mobs`.
//!
//! Why: survival has to be dangerous, and the server owns health, air and the
//! burning timer, so a client cannot ignore any of them.
//!
//! Measured tick by tick on the official Java 26.3 server
//! (docs/provenance/harmful-blocks.md):
//! - A box 0.6 wide that overlaps lava or fire is in it. Lava deals 4 and
//!   sets the burning timer to 300 ticks; fire and soul fire deal 1 and 2.
//! - In fire the timer climbs from -20 by one per tick; at 0 it becomes 160.
//! - A burning player takes 1 damage whenever the timer is a multiple of 20.
//!   Water and rain put the fire out at once, but do not send the timer of
//!   someone who stands in fire back.
//! - With the eyes under water, air drops by one per tick from 300; at -20 it
//!   goes back to 0 and 2 damage are dealt. Out of water it gains 4 per tick.
//! - A box 0.48 wide at eye height inside a full block suffocates.
//! - A player who no longer fits standing crouches, or else crawls, from the
//!   next tick, with the eyes lower: a block dropped on the head hurts once.
//!   One who cannot even crawl stays as they are.
//! - Within 10 ticks of a hit only a larger one counts, and only by the
//!   difference.
//! - A berry bush pricks who moves in it, and a wither rose gives Wither again and again.
//!
//! Done: everything above, and campfires, magma blocks and cactus.
//! TODO: Respiration and fire protection.
//!
//! Sources: measurements on the official Java 26.3 server; the damage type and
//! tag files of its data report; minecraft.wiki `Damage` (sneaking on magma).

use super::game_rules::GameRule;
use crate::server::game::combat::Push;
use std::sync::Arc;

mod exposure;
pub(super) mod freeze;
mod landing;
pub(super) mod mobs;

pub use exposure::{Exposure, Harmed};
pub(super) use mobs::{EASY_DROP, drop_dared};
pub use mobs::{Frailty, MobBody, Protection, Source, Striker};

use super::combat::damage_after_armor;
use super::digging::entity_event_packet;
use super::dying::{Beast, Cause, How, Who};
use super::effects::{Effect, EffectKind};
use super::explosion::shapes::cuboids;
use super::falling::split_state;
use super::fluids::{FluidKind, fluid_state_of_name};
use super::health::takes_damage;
use super::hunger::{self, Difficulty};
use super::{Game, Player};
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::net::framing::Packet;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::join::GameMode;
use crate::server::placement::is_full_block;
use crate::vanilla::feature::BlockTags;

const FIRE_DAMAGE: f32 = 1.0;
/// `Entity Event` for the bubbles of someone who drowns.
const ENTITY_EVENT_DROWNS: u8 = 67;
const SOUL_FIRE_DAMAGE: f32 = 2.0;
const CAMPFIRE_DAMAGE: f32 = 1.0;
const SOUL_CAMPFIRE_DAMAGE: f32 = 2.0;

/// The way along x or z in a tick from which on a berry bush pricks.
const PRICKED_FROM: f64 = 0.003;
/// For how many ticks a wither rose gives Wither.
const ROSE_TICKS: u32 = 40;

const HALF_WIDTH: f64 = 0.3;
const STANDING_HEIGHT: f64 = 1.8;
const CROUCHING_HEIGHT: f64 = 1.5;
/// Height of a crawling or swimming player, and of their eyes.
const CRAWLING_HEIGHT: f64 = 0.6;
const CRAWLING_EYE: f64 = 0.4;
/// Width and height of a sleeping player, and how high their eyes are.
const SLEEPING_SIZE: f64 = 0.2;
/// How wide the box at eye height is that walls are checked with, as a share of
/// the body.
const EYE_WIDTH: f64 = 0.8;
/// How far the feet may be from a block's top and still stand on it.
const ON_TOP: f64 = 0.003;
/// Keeps a box that only touches a cell's side out of that cell.
const TOUCH: f64 = 1.0e-5;
/// Parts in the height of a full source or falling fluid.
const FLUID_PARTS: f64 = 9.0;

/// Blocks that are lower than a cell and still suffocate, with their height.
const LOW_SUFFOCATING: [(&str, f64); 4] = [
    ("soul_sand", 0.875),
    ("mud", 0.875),
    ("farmland", 0.9375),
    ("dirt_path", 0.9375),
];
/// Full blocks, besides leaves, glass and copper grates, that do not suffocate.
const OPEN_FULL_BLOCKS: [&str; 2] = ["chorus_flower", "mangrove_roots"];
/// How far below the feet the block lies that a player walks on.
const GROUND_DEPTH: f64 = 0.2;
/// World Event: a block breaks, with its particles and sound.
pub(super) const EVENT_BLOCK_BREAKS: i32 = 2001;

/// A way the world hurts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hazard {
    Fall,
    /// A fall onto the tip of a dripstone.
    Stalagmite,
    Void,
    Starve,
    Drown,
    Lava,
    Fire,
    Burning,
    Wall,
    HotFloor,
    Campfire,
    Cactus,
    BerryBush,
    Freeze,
    /// Too many others in the same place.
    Cramming,
    /// Poison, and harming potions that somebody drank.
    Magic,
    /// Harming potions that somebody threw.
    Spell,
    Wither,
    Lightning,
}

impl Hazard {
    /// What others hear of a player whom it hurts.
    fn cry(self) -> &'static str {
        match self {
            Self::Drown => "minecraft:entity.player.hurt_drown",
            Self::Freeze => "minecraft:entity.player.hurt_freeze",
            Self::BerryBush => "minecraft:entity.player.hurt_sweet_berry_bush",
            _ if self.is_fire() => "minecraft:entity.player.hurt_on_fire",
            _ => super::combat::HURT,
        }
    }

    /// The damage type the client is told.
    pub fn damage_type(self) -> &'static str {
        match self {
            Self::Fall => "minecraft:fall",
            Self::Stalagmite => "minecraft:stalagmite",
            Self::Void => "minecraft:out_of_world",
            Self::Starve => "minecraft:starve",
            Self::Drown => "minecraft:drown",
            Self::Lava => "minecraft:lava",
            Self::Fire => "minecraft:in_fire",
            Self::Burning => "minecraft:on_fire",
            Self::Wall => "minecraft:in_wall",
            Self::HotFloor => "minecraft:hot_floor",
            Self::Campfire => "minecraft:campfire",
            Self::Cactus => "minecraft:cactus",
            Self::BerryBush => "minecraft:sweet_berry_bush",
            Self::Freeze => "minecraft:freeze",
            Self::Cramming => "minecraft:cramming",
            Self::Magic => "minecraft:magic",
            Self::Spell => "minecraft:indirect_magic",
            Self::Wither => "minecraft:wither",
            Self::Lightning => "minecraft:lightning_bolt",
        }
    }

    /// The `exhaustion` of the damage type's file.
    pub fn exhaustion(self) -> f32 {
        match self {
            Self::Lava
            | Self::Fire
            | Self::HotFloor
            | Self::Campfire
            | Self::Cactus
            | Self::BerryBush
            | Self::Lightning => 0.1,
            _ => 0.0,
        }
    }

    /// Whether armor helps (the `bypasses_armor` damage type tag).
    pub fn armor_helps(self) -> bool {
        matches!(
            self,
            Self::Lava
                | Self::Fire
                | Self::HotFloor
                | Self::Campfire
                | Self::Cactus
                | Self::BerryBush
                | Self::Lightning
        )
    }

    /// Whether resistance helps (the `bypasses_resistance` damage type tag).
    fn is_resisted(self) -> bool {
        !matches!(self, Self::Void | Self::Starve)
    }

    /// Whether fire resistance keeps it off (the `is_fire` damage type tag).
    pub(super) fn is_fire(self) -> bool {
        matches!(
            self,
            Self::Lava | Self::Fire | Self::Burning | Self::HotFloor | Self::Campfire
        )
    }

    /// The game rule that keeps players from it.
    fn rule(self) -> Option<GameRule> {
        match self {
            Self::Fall | Self::Stalagmite => Some(GameRule::FallDamage),
            Self::Drown => Some(GameRule::DrowningDamage),
            Self::Freeze => Some(GameRule::FreezeDamage),
            _ => self.is_fire().then_some(GameRule::FireDamage),
        }
    }
}

/// How much room a player takes up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Body {
    #[default]
    Standing,
    Crouching,
    Crawling,
    Sleeping,
}

impl Body {
    pub(super) fn height(self) -> f64 {
        match self {
            Self::Standing => STANDING_HEIGHT,
            Self::Crouching => CROUCHING_HEIGHT,
            Self::Crawling => CRAWLING_HEIGHT,
            Self::Sleeping => SLEEPING_SIZE,
        }
    }

    fn eye(self, feet: [f64; 3]) -> [f64; 3] {
        match self {
            Self::Standing => super::reach::eye_position(feet, false),
            Self::Crouching => super::reach::eye_position(feet, true),
            Self::Crawling => [feet[0], feet[1] + CRAWLING_EYE, feet[2]],
            Self::Sleeping => [feet[0], feet[1] + SLEEPING_SIZE, feet[2]],
        }
    }

    fn shape(self) -> Shape {
        Shape {
            half_width: match self {
                Self::Sleeping => SLEEPING_SIZE / 2.0,
                _ => HALF_WIDTH,
            },
            height: self.height(),
            eye_height: self.eye([0.0; 3])[1],
        }
    }
}

/// The size of a body, of a player or a mob.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub half_width: f64,
    pub height: f64,
    pub eye_height: f64,
}

/// A player who stands upright.
const STANDING: Shape = Shape {
    half_width: HALF_WIDTH,
    height: STANDING_HEIGHT,
    eye_height: super::reach::EYE_HEIGHT,
};

/// What a player's body is touching.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Surroundings {
    pub eyes_in_water: bool,
    pub in_water: bool,
    pub in_rain: bool,
    pub in_lava: bool,
    /// Damage of the hottest fire touched.
    pub fire: Option<f32>,
    pub campfire: Option<f32>,
    pub cactus: bool,
    /// Whether there is a berry bush that pricks who moves.
    pub bush: bool,
    pub rose: bool,
    pub magma: bool,
    pub in_wall: bool,
    /// The column of the nearest powder snow touched.
    pub powder_snow: Option<(i32, i32)>,
    /// Whether there is a block, of any kind, right below the feet.
    pub over_block: bool,
}

/// Whether who was at `from` and is at `to` a tick later moved enough to be pricked.
fn is_pricked(from: [f64; 3], to: [f64; 3]) -> bool {
    [0, 2]
        .iter()
        .any(|axis| (to[*axis] - from[*axis]).abs() >= PRICKED_FROM)
}

/// The part of a hit of `amount` that counts while `protected` ticks remain
/// from a hit of `last`.
pub(super) fn counted(amount: f32, protected: u32, last: f32) -> Option<f32> {
    let above = if protected == 0 {
        amount
    } else {
        amount - last
    };
    (above > 0.0).then_some(above)
}

pub(super) fn short(state: &str) -> &str {
    let (base, _) = split_state(state);
    base.strip_prefix("minecraft:").unwrap_or(base)
}

/// How far up its cell the block `state` suffocates; `None` when it does not.
fn suffocating_height(state: &str, tags: &BlockTags) -> Option<f64> {
    let (base, _) = split_state(state);
    let name = short(state);
    if let Some((_, height)) = LOW_SUFFOCATING.iter().find(|(low, _)| *low == name) {
        return Some(*height);
    }
    let open = tags.contains("minecraft:leaves", base)
        || (tags.contains("minecraft:impermeable", base) && name != "barrier")
        || name.ends_with("copper_grate")
        || OPEN_FULL_BLOCKS.contains(&name);
    (!open && tags.contains("minecraft:causes_suffocation", base) && is_full_block(state, tags))
        .then_some(1.0)
}

/// Whether the block `state` takes the breath of who is in it.
pub(super) fn suffocates(state: &str, tags: &BlockTags) -> bool {
    suffocating_height(state, tags).is_some()
}

/// The kind of fluid in a cell and how far up the cell it stands.
pub(super) fn fluid_in(state: &str) -> Option<(FluidKind, f64)> {
    // A bubble column is water that lets its swimmer breathe.
    let fluid = fluid_state_of_name(state)?;
    Some((fluid.kind, f64::from(fluid.amount) / FLUID_PARTS))
}

fn is_air(state: &str) -> bool {
    matches!(short(state), "air" | "cave_air" | "void_air")
}

/// The square of the distance from a place to the middle of a column.
fn away_squared((x, z): (f64, f64), (cx, cz): (i32, i32)) -> f64 {
    (f64::from(cx) + 0.5 - x).powi(2) + (f64::from(cz) + 0.5 - z).powi(2)
}

/// The cells that the range `from..to` overlaps.
fn cells(from: f64, to: f64) -> std::ops::RangeInclusive<i32> {
    ((from + TOUCH).floor() as i32)..=((to - TOUCH).floor() as i32)
}

/// What a body with its feet at `position` touches; `state_at` names the block of
/// a cell, `None` where no chunk is loaded.
pub(super) fn surroundings<'a>(
    position: [f64; 3],
    shape: Shape,
    sneaking: bool,
    tags: &BlockTags,
    state_at: impl Fn(i32, i32, i32) -> Option<&'a str>,
) -> Surroundings {
    let [x, y, z] = position;
    let mut at = Surroundings::default();
    let Shape {
        half_width,
        height,
        eye_height,
    } = shape;
    let mut snow_away = f64::INFINITY;
    let ground = (y - GROUND_DEPTH).floor() as i32;
    for cx in cells(x - half_width, x + half_width) {
        for cz in cells(z - half_width, z + half_width) {
            at.over_block |= state_at(cx, ground, cz).is_some_and(|state| !is_air(state));
            for cy in cells(y, y + height) {
                let Some(state) = state_at(cx, cy, cz) else {
                    continue;
                };
                let (base, properties) = split_state(state);
                let lit = !properties.split(',').any(|pair| pair == "lit=false");
                match short(state) {
                    "fire" => at.fire = at.fire.or(Some(FIRE_DAMAGE)),
                    "soul_fire" => at.fire = Some(SOUL_FIRE_DAMAGE),
                    "cactus" => at.cactus = true,
                    "sweet_berry_bush" => {
                        at.bush |= !properties.split(',').any(|pair| pair == "age=0");
                    }
                    "wither_rose" => at.rose = true,
                    "powder_snow" => {
                        let away = away_squared((x, z), (cx, cz));
                        if away < snow_away {
                            snow_away = away;
                            at.powder_snow = Some((cx, cz));
                        }
                    }
                    "soul_campfire" if lit => at.campfire = Some(SOUL_CAMPFIRE_DAMAGE),
                    _ if lit && tags.contains("minecraft:campfires", base) => {
                        at.campfire = at.campfire.or(Some(CAMPFIRE_DAMAGE));
                    }
                    _ => {}
                }
                if let Some((kind, level)) = fluid_in(state) {
                    // The same fluid above fills the cell to the top.
                    let above = state_at(cx, cy + 1, cz).and_then(fluid_in);
                    let level = if above.is_some_and(|(other, _)| other == kind) {
                        1.0
                    } else {
                        level
                    };
                    if y < f64::from(cy) + level {
                        match kind {
                            FluidKind::Water => at.in_water = true,
                            FluidKind::Lava => at.in_lava = true,
                        }
                    }
                }
            }
        }
    }

    let eye = [x, y + eye_height, z];
    let eye_half_width = half_width * EYE_WIDTH;
    let eye_cell = |v: f64| v.floor() as i32;
    if let Some(state) = state_at(eye_cell(x), eye_cell(eye[1]), eye_cell(z))
        && let Some((FluidKind::Water, level)) = fluid_in(state)
    {
        let above = state_at(eye_cell(x), eye_cell(eye[1]) + 1, eye_cell(z)).and_then(fluid_in);
        let level = if matches!(above, Some((FluidKind::Water, _))) {
            1.0
        } else {
            level
        };
        at.eyes_in_water = eye[1] < f64::from(eye_cell(eye[1])) + level;
    }
    for cx in cells(x - eye_half_width, x + eye_half_width) {
        for cz in cells(z - eye_half_width, z + eye_half_width) {
            let cy = eye_cell(eye[1]);
            at.in_wall |= state_at(cx, cy, cz)
                .and_then(|state| suffocating_height(state, tags))
                .is_some_and(|height| eye[1] < f64::from(cy) + height);
        }
    }

    // Magma burns the one who stands on it: of the blocks under the feet, the
    // nearest to the middle of the body.
    if !sneaking && (y - y.round()).abs() < ON_TOP {
        let cy = y.round() as i32 - 1;
        let mut nearest: Option<(f64, &str)> = None;
        for cx in cells(x - half_width, x + half_width) {
            for cz in cells(z - half_width, z + half_width) {
                let Some(state) = state_at(cx, cy, cz)
                    .filter(|state| !super::animals::physics::is_passable_block(state))
                else {
                    continue;
                };
                let away = away_squared((x, z), (cx, cz));
                if nearest.is_none_or(|(best, _)| away < best) {
                    nearest = Some((away, state));
                }
            }
        }
        at.magma = nearest.is_some_and(|(_, state)| short(state) == "magma_block");
    }
    at
}

/// The room a player at `position` can take: the one they want, or the next
/// smaller one when a block is in the way. `None` when even
/// crawling is in the way: the player then stays as they are.
pub(super) fn body_that_fits<'a>(
    position: [f64; 3],
    wanted: Body,
    tags: &BlockTags,
    state_at: impl Fn(i32, i32, i32) -> Option<&'a str>,
) -> Option<Body> {
    let [x, y, z] = position;
    let fits = |body: Body| {
        let from = [x - HALF_WIDTH + TOUCH, y + TOUCH, z - HALF_WIDTH + TOUCH];
        let to = [
            x + HALF_WIDTH - TOUCH,
            y + body.height() - TOUCH,
            z + HALF_WIDTH - TOUCH,
        ];
        cells(from[0], to[0]).all(|cx| {
            cells(from[2], to[2]).all(|cz| {
                cells(from[1], to[1]).all(|cy| {
                    let Some(state) = state_at(cx, cy, cz)
                        .filter(|state| !super::animals::physics::is_passable_block(state))
                    else {
                        return true;
                    };
                    let corner = [f64::from(cx), f64::from(cy), f64::from(cz)];
                    let from = std::array::from_fn(|axis| from[axis] - corner[axis]);
                    let to = std::array::from_fn(|axis| to[axis] - corner[axis]);
                    !cuboids(state, tags)
                        .iter()
                        .any(|cuboid| cuboid.overlaps(from, to))
                })
            })
        })
    };
    if !fits(Body::Crawling) {
        None
    } else if fits(wanted) {
        Some(wanted)
    } else if fits(Body::Crouching) {
        Some(Body::Crouching)
    } else {
        Some(Body::Crawling)
    }
}

impl Player {
    /// The body the player takes where nothing is in the way. One who flies does not crouch.
    pub(super) fn wanted_body(&self, swims: bool) -> Body {
        if self.asleep.is_some() {
            Body::Sleeping
        } else if swims {
            Body::Crawling
        } else if self.sneaking && !self.flying {
            Body::Crouching
        } else {
            Body::Standing
        }
    }

    pub(super) fn eyes(&self) -> [f64; 3] {
        self.health.body.eye(self.position)
    }

    pub(super) fn eye_height(&self) -> f64 {
        self.health.body.shape().eye_height
    }
}

/// Whether a player who `swam` swims in the next tick: from when they `sprint` with their eyes
/// under water until they stop sprinting, leave it or fly.
fn swims_on(swam: bool, sprints: bool, at: &Surroundings, feet_in_water: bool) -> bool {
    let is_deep = if swam {
        at.in_water
    } else {
        at.eyes_in_water && feet_in_water
    };
    sprints && is_deep
}

impl Game {
    /// Moves every player's air, burning timer and frost on and hurts them for
    /// what they touch.
    pub(super) fn tick_harm(&mut self) {
        let ids: Vec<ConnectionId> = self.players.keys().copied().collect();
        for id in ids {
            let Some(player) = self.players.get(&id) else {
                continue;
            };
            if player.health.dead {
                continue;
            }
            let (position, body, sneaking) = (player.position, player.health.body, player.sneaking);
            let state_at = |x, y, z| {
                let state = self.store.block(x, y, z)?;
                self.source.tables.state_name(state)
            };
            let mut at = surroundings(position, body.shape(), sneaking, &self.block_tags, state_at);
            at.in_rain = self.rains_on(position, body.height());
            let stood = player.health.stood.unwrap_or(position);
            at.bush &= is_pricked(stood, position);
            let [x, y, z] = position.map(|at| at.floor() as i32);
            let feet_in_water = matches!(
                state_at(x, y, z).and_then(fluid_in),
                Some((FluidKind::Water, _))
            );
            let sprints = player.sprinting && !player.flying;
            let swims = swims_on(player.swims, sprints, &at, feet_in_water);
            // Like the official server, the body gives way one tick later.
            let wanted = player.wanted_body(swims);
            let is_free = player.asleep.is_some() || player.game_mode == GameMode::Spectator;
            let next_body = if is_free {
                Some(wanted)
            } else {
                body_that_fits(position, wanted, &self.block_tags, state_at)
            };
            let vulnerable = takes_damage(player.game_mode);
            let (tick, entity_id) = (self.tick, player.entity_id);
            let flicker = 1 + self.random.next_int_bounded(2) as i32;
            let Some(player) = self.players.get_mut(&id) else {
                continue;
            };
            player.swims = swims;
            player.health.body = next_body.unwrap_or(body);
            player.health.stood = Some(position);
            if at.in_lava {
                player.health.exposure.slow_fall(position[1]);
            }
            if player.floats() {
                player.health.exposure.reset_fall();
            }
            let breathes = player.breathes_under_water();
            let mut harmed = Harmed::default();
            if vulnerable {
                harmed = player.health.exposure.tick_harm(&at, flicker, breathes);
            } else {
                player.health.exposure.rest();
            }
            if player.game_mode != GameMode::Spectator {
                let warm = freeze::is_dressed_warm(&player.inventory);
                let cold = player.health.exposure.tick_freezing(&at, warm, tick);
                harmed.hits.extend(cold.filter(|_| vulnerable));
            }
            let frozen = player.health.exposure.frozen;
            freeze::slow_down(
                &mut player.attributes,
                if at.over_block { frozen } else { 0 },
            );
            hunger::speed_up(&mut player.attributes, player.sprinting);
            if harmed.melted
                && let Some(column) = at.powder_snow
            {
                self.melt_snow(position, body.height(), column);
            }
            if harmed.extinguished {
                self.play_extinguished(position);
            }
            for (amount, hazard) in harmed.hits {
                if hazard == Hazard::Drown {
                    self.show_drowning(entity_id);
                }
                if self.hurt_by_world(id, amount, hazard) && hazard == Hazard::Lava {
                    self.play_scorched(position);
                }
            }
            if at.rose && vulnerable && self.difficulty != Difficulty::Peaceful {
                self.give_effect(id, EffectKind::Wither, Effect::plain(ROSE_TICKS));
            }
        }
    }

    /// The bubbles of someone who has no air left.
    fn show_drowning(&self, entity_id: i32) {
        let bubbles = entity_event_packet(entity_id, ENTITY_EVENT_DROWNS);
        self.tell_who_sees(entity_id, bubbles);
    }

    /// Water or snow puts out someone who burned.
    pub(super) fn play_extinguished(&mut self, position: [f64; 3]) {
        let pitch = 1.6 + (self.random.next_float() - self.random.next_float()) * 0.4;
        let sound = "minecraft:entity.generic.extinguish_fire";
        self.play_combat_sound(position, sound, 0.7, pitch);
    }

    /// Lava hurts someone.
    fn play_scorched(&mut self, position: [f64; 3]) {
        let pitch = 2.0 + self.random.next_float() * 0.4;
        self.play_combat_sound(position, "minecraft:entity.generic.burn", 0.4, pitch);
    }

    /// Breaks the powder snow in `column` that a burning body touches.
    fn melt_snow(&mut self, position: [f64; 3], height: f64, (x, z): (i32, i32)) {
        for y in cells(position[1], position[1] + height) {
            let Some(state) = self.store.block(x, y, z) else {
                continue;
            };
            let name = self.source.tables.state_name(state);
            if name.map(short) == Some("powder_snow")
                && self.set_block((x, y, z), self.source.tables.air_state())
            {
                self.show_breaking(((x, y, z), state), None);
                self.after_break((x, y, z), state, None, None);
            }
        }
    }

    /// Hurts a player with something that is not a creature; `false` when the
    /// player was still protected by an earlier hit.
    pub(super) fn hurt_by_world(&mut self, id: ConnectionId, amount: f32, hazard: Hazard) -> bool {
        self.hurt_by(id, amount, hazard, None)
    }

    /// Hurts a player with a bottle that somebody threw, and pushes them away
    /// from it.
    pub(super) fn hurt_by_spell(
        &mut self,
        id: ConnectionId,
        amount: f32,
        culprit: &Culprit,
    ) -> bool {
        self.hurt_by(id, amount, Hazard::Spell, Some(culprit))
    }

    fn hurt_by(
        &mut self,
        id: ConnectionId,
        amount: f32,
        hazard: Hazard,
        culprit: Option<&Culprit>,
    ) -> bool {
        if hazard
            .rule()
            .is_some_and(|rule| !self.game_rules.is_on(rule))
        {
            return false;
        }
        let Some(player) = self.players.get_mut(&id) else {
            return false;
        };
        if player.health.dead || amount <= 0.0 {
            return false;
        }
        if hazard.is_fire() && player.effects.has(EffectKind::FireResistance) {
            return false;
        }
        let fresh = player.hurt_ticks == 0;
        let Some(above) = counted(amount, player.hurt_ticks, player.last_hurt) else {
            return false;
        };
        player.last_hurt = amount;
        let at = player.position;
        let mut dealt = above;
        if hazard.armor_helps() {
            let (defense, toughness) = player.armor();
            dealt = damage_after_armor(above, defense, toughness);
        }
        if hazard.is_resisted() {
            dealt = player.resisted(dealt);
        }
        let cause = culprit.map_or(Cause::World(hazard), |culprit| {
            Cause::By(How::Spell, Who::Mob(culprit.who))
        });
        let entity_id = player.entity_id;
        if fresh {
            player.hurt_ticks = super::combat::PLAYER_HURT_IMMUNITY_TICKS;
        }
        self.note_wound(id, dealt, &cause);
        if fresh {
            match culprit {
                Some(culprit) => self.show_spell(id, hazard, culprit),
                None => {
                    self.broadcast_world_damage(Some(id), entity_id, hazard);
                    if hazard != Hazard::Drown {
                        self.stop_player(id);
                    }
                }
            }
        }
        if hazard.armor_helps() {
            self.wear_armor(id, above, None);
        }
        self.damage(id, dealt, cause);
        if fresh {
            self.play_pain(id, at, hazard.cry());
        }
        true
    }

    /// Shows how a bottle hurts a player, and pushes them.
    fn show_spell(&mut self, id: ConnectionId, hazard: Hazard, culprit: &Culprit) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let entity_id = player.entity_id;
        let striker = Striker {
            id: culprit.entity_id,
            with: culprit.missile_id,
            from: culprit.from,
            kind: hazard.damage_type(),
        };
        let packet = self.blow_packet(entity_id, &striker);
        self.tell_who_sees(entity_id, packet);
        self.push_player(id, culprit.from, Push::ByMob);
    }

    /// `Damage Event` without an attacker, to those who see it and, if it is a
    /// player, to `own`.
    pub(super) fn broadcast_world_damage(
        &self,
        own: Option<ConnectionId>,
        entity_id: i32,
        hazard: Hazard,
    ) {
        let mut body = Vec::new();
        put_varint(entity_id as u32, &mut body);
        let kind = self.dynamic_ids.damage_type_id(hazard.damage_type());
        put_varint(kind.unwrap_or(0), &mut body);
        // No causing entity, no direct entity, no source position.
        body.extend([0, 0, 0]);
        let packet = Arc::new(Packet {
            id: clientbound::DAMAGE_EVENT,
            body,
        });
        for (&viewer_id, viewer) in &self.players {
            if Some(viewer_id) == own || viewer.seen.contains(&entity_id) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&packet)));
            }
        }
    }

    /// Tells everyone who sees the mob `entity_id` that `striker` hit it. Only players get
    /// `Hurt Animation` as well.
    pub(super) fn broadcast_blow(&self, entity_id: i32, striker: &Striker) {
        let packet = Arc::new(self.blow_packet(entity_id, striker));
        for viewer in self.players.values() {
            if viewer.seen.contains(&entity_id) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&packet)));
            }
        }
    }

    /// `Damage Event` for a blow at the entity `struck`.
    pub(super) fn blow_packet(&self, struck: i32, striker: &Striker) -> Packet {
        const NO_PLACE: u8 = 0;
        let kind = self.dynamic_ids.damage_type_id(striker.kind).unwrap_or(0);
        let mut body = Vec::new();
        // Entities are sent one higher, since 0 stands for nobody.
        let [culprit, with] = [striker.id, striker.with].map(|id| id as u32 + 1);
        for part in [struck as u32, kind, culprit, with] {
            put_varint(part, &mut body);
        }
        body.push(NO_PLACE);
        Packet {
            id: clientbound::DAMAGE_EVENT,
            body,
        }
    }
}

/// Who hurts a player with what.
#[derive(Debug, Clone, Copy)]
pub(super) struct Culprit {
    pub who: Beast,
    pub entity_id: i32,
    pub missile_id: i32,
    pub from: [f64; 3],
}

#[cfg(test)]
mod tests;
