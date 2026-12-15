//! What grows on cave walls and floors: vines, lichen, sculk and magma.
//!
//! Why: these features look for a wall, floor or ceiling around a position
//! and attach to it.
//! Done: `vines`, `multiface_growth` with its one-step spread,
//! `underwater_magma`. Not done: `sculk_patch` follows the documented result
//! (sculk spreading over exposed blocks from the start, veins at its edge,
//! now and then a sensor or shrieker) with its own walk, because the exact
//! order in which the game's charges move is not documented.
//!
//! Sources: minecraft.wiki `Vines`, `Glow Lichen`, `Sculk Vein`, `Sculk`,
//! `Sculk Catalyst`, `Magma Block`, `Configured feature`.

use std::sync::Arc;

use serde_json::Value;

use super::feature::{Placer, Pos};
use super::plants::{Plants, SIDES};
use super::provider::{Loader, direction_name, float_or, int, int_or, need};
use crate::vanilla::random::DecorationRandom;
use crate::world::Direction;
use crate::worldgen::blocks::StateSet;
use crate::worldgen::{BlockTable, Region, State};

fn side(direction: Direction, (x, y, z): Pos) -> Pos {
    direction.offset(x, y, z)
}

fn read(region: &Region<'_>, (x, y, z): Pos) -> State {
    region.get(x, y, z)
}

/// Shuffles as the game does: from the end, each with one draw.
pub fn shuffle<T>(items: &mut [T], random: &mut DecorationRandom) {
    for left in (2..=items.len()).rev() {
        items.swap(left - 1, random.next_int_bounded(left as i32) as usize);
    }
}

/// A block that clings to faces, with the state of every combination.
#[derive(Debug)]
struct Faces {
    /// States by bits of [`Direction::ALL`] and bit 6 for water.
    states: Vec<State>,
    members: StateSet,
}

const WATER_BIT: usize = 1 << 6;

impl Faces {
    fn new(blocks: &BlockTable, name: &str) -> Result<Self, String> {
        let default = blocks
            .default_state(name)
            .ok_or_else(|| format!("unknown block {name}"))?;
        let states = (0..WATER_BIT * 2)
            .map(|bits| {
                let mut state = default;
                for (index, way) in Direction::ALL.into_iter().enumerate() {
                    let on = if bits >> index & 1 != 0 {
                        "true"
                    } else {
                        "false"
                    };
                    state = blocks.with(state, direction_name(way), on);
                }
                let wet = if bits & WATER_BIT != 0 {
                    "true"
                } else {
                    "false"
                };
                blocks.with(state, "waterlogged", wet)
            })
            .collect();
        Ok(Self {
            states,
            members: blocks.states_of(&[name]),
        })
    }

    /// The face bits of a state, none when it is another block.
    fn bits(&self, state: State) -> Option<usize> {
        if !self.members.contains(state) {
            return None;
        }
        self.states.iter().position(|other| *other == state)
    }

    /// The state after attaching to one more face of a position, if the block
    /// there is free and the face is not taken.
    fn attach(
        &self,
        region: &Region<'_>,
        plants: &Plants,
        at: Pos,
        face: Direction,
    ) -> Option<State> {
        let state = read(region, at);
        let bits = match self.bits(state) {
            Some(bits) => bits,
            None if region.blocks.is_air(state) => 0,
            None if region.blocks.is_liquid(state) && region.blocks.has_water(state) => WATER_BIT,
            None => return None,
        };
        let face_bit = 1 << face as usize;
        if bits & face_bit != 0 || !plants.is_sturdy(read(region, side(face, at))) {
            return None;
        }
        self.states.get(bits | face_bit).copied()
    }
}

/// One vine on the first wall or ceiling around an empty block.
#[derive(Debug)]
pub struct Vines {
    plants: Arc<Plants>,
    /// The state hanging on each of [`Direction::ALL`]; none below.
    states: [Option<State>; 6],
}

impl Vines {
    pub fn new(loader: &Loader<'_>) -> Result<Self, String> {
        let vine = loader
            .blocks
            .default_state("minecraft:vine")
            .ok_or("no vine block")?;
        Ok(Self {
            plants: Arc::clone(&loader.plants),
            states: Direction::ALL.map(|way| {
                (way != Direction::Down)
                    .then(|| loader.blocks.with(vine, direction_name(way), "true"))
            }),
        })
    }

    pub fn place(&self, placer: &mut Placer<'_, '_>, at: Pos) -> bool {
        let region = &mut *placer.region;
        if !region.contains(at.0, at.1, at.2) || !region.blocks.is_air(read(region, at)) {
            return false;
        }
        for (way, state) in Direction::ALL.into_iter().zip(self.states) {
            let wall = read(region, side(way, at));
            if let Some(state) = state
                && (self.plants.is_sturdy(wall) || region.blocks.is_leaves(wall))
            {
                return region.set(at.0, at.1, at.2, state);
            }
        }
        false
    }
}

/// Glow lichen and sculk veins.
#[derive(Debug)]
pub struct MultifaceGrowth {
    plants: Arc<Plants>,
    faces: Faces,
    /// Faces it may start on, in the order they are shuffled from.
    ways: Vec<Direction>,
    ground: StateSet,
    spread: f32,
}

impl MultifaceGrowth {
    pub fn parse(value: &Value, loader: &Loader<'_>) -> Result<Self, String> {
        let name = need(value, "block")?
            .as_str()
            .ok_or("block is not a name")?;
        let allowed = |key: &str| value.get(key).and_then(Value::as_bool).unwrap_or(false);
        let mut ways = Vec::new();
        if allowed("can_place_on_ceiling") {
            ways.push(Direction::Up);
        }
        if allowed("can_place_on_floor") {
            ways.push(Direction::Down);
        }
        if allowed("can_place_on_wall") {
            ways.extend([
                Direction::North,
                Direction::East,
                Direction::South,
                Direction::West,
            ]);
        }
        Ok(Self {
            plants: Arc::clone(&loader.plants),
            faces: Faces::new(loader.blocks, name)?,
            ways,
            ground: loader.blocks.holder_set(need(value, "can_be_placed_on")?),
            spread: float_or(value, "chance_of_spreading", 0.5)?,
        })
    }

    pub fn place(&self, placer: &mut Placer<'_, '_>, at: Pos) -> bool {
        if !placer.region.contains(at.0, at.1, at.2) || !self.is_open(placer.region, at, false) {
            return false;
        }
        let mut buffer = [Direction::Up; 6];
        let ways = self.shuffled(&mut buffer, None, placer.random);
        if self.attach(placer, at, ways) {
            return true;
        }
        for way in ways.iter().copied() {
            // The search looks at the direct neighbour only, however long its
            // range is: the game steps from the start every time.
            let mut buffer = [Direction::Up; 6];
            let others = self.shuffled(&mut buffer, Some(way.opposite()), placer.random);
            let next = side(way, at);
            if self.is_open(placer.region, next, true) && self.attach(placer, next, others) {
                return true;
            }
        }
        false
    }

    fn shuffled<'b>(
        &self,
        buffer: &'b mut [Direction; 6],
        except: Option<Direction>,
        random: &mut DecorationRandom,
    ) -> &'b [Direction] {
        let mut count = 0;
        for way in self.ways.iter().filter(|way| Some(**way) != except) {
            buffer[count] = *way;
            count += 1;
        }
        shuffle(&mut buffer[..count], random);
        &buffer[..count]
    }

    fn is_open(&self, region: &Region<'_>, at: Pos, or_itself: bool) -> bool {
        let state = read(region, at);
        region.blocks.is_air(state)
            || region.blocks.is_liquid(state) && region.blocks.has_water(state)
            || or_itself && self.faces.members.contains(state)
    }

    fn attach(&self, placer: &mut Placer<'_, '_>, at: Pos, ways: &[Direction]) -> bool {
        for face in ways.iter().copied() {
            if !self.ground.contains(read(placer.region, side(face, at))) {
                continue;
            }
            let Some(state) = self.faces.attach(placer.region, &self.plants, at, face) else {
                return false;
            };
            placer.region.set(at.0, at.1, at.2, state);
            if placer.random.next_float() < self.spread {
                spread(&self.faces, &self.plants, placer, at, face);
            }
            return true;
        }
        false
    }
}

/// Grows one step from a face in the first direction that has room: around
/// the inner corner, along the wall or around the outer corner.
fn spread(
    faces: &Faces,
    plants: &Plants,
    placer: &mut Placer<'_, '_>,
    at: Pos,
    face: Direction,
) -> bool {
    let mut ways = Direction::ALL;
    shuffle(&mut ways, placer.random);
    let held = faces.bits(read(placer.region, at)).unwrap_or(0);
    for way in ways {
        if way == face || way == face.opposite() || held >> (way as usize) & 1 != 0 {
            continue;
        }
        let along = side(way, at);
        for (to, on) in [
            (at, way),
            (along, face),
            (side(face, along), way.opposite()),
        ] {
            if let Some(state) = faces.attach(placer.region, plants, to, on) {
                return placer.region.set(to.0, to.1, to.2, state);
            }
        }
    }
    false
}

/// Magma in the floor under cave water.
#[derive(Debug)]
pub struct UnderwaterMagma {
    plants: Arc<Plants>,
    magma: State,
    range: i32,
    radius: i32,
    chance: f32,
}

impl UnderwaterMagma {
    pub fn parse(value: &Value, loader: &Loader<'_>) -> Result<Self, String> {
        Ok(Self {
            plants: Arc::clone(&loader.plants),
            magma: loader
                .blocks
                .default_state("minecraft:magma_block")
                .ok_or("no magma block")?,
            range: int(value, "floor_search_range")?,
            radius: int(value, "placement_radius_around_floor")?,
            chance: float_or(value, "placement_probability_per_valid_position", 0.0)?,
        })
    }

    pub fn place(&self, placer: &mut Placer<'_, '_>, (x, y, z): Pos) -> bool {
        let region = &mut *placer.region;
        let blocks = region.blocks;
        let wet = |region: &Region<'_>, y: i32| blocks.has_water(region.get(x, y, z));
        if !wet(region, y) {
            return false;
        }
        let Some(floor) = (1..=self.range).map(|n| y - n).find(|y| !wet(region, *y)) else {
            return false;
        };
        let reach = -self.radius..=self.radius;
        let mut any = false;
        for dz in reach.clone() {
            for dy in reach.clone() {
                for dx in reach.clone() {
                    if placer.random.next_float() >= self.chance {
                        continue;
                    }
                    let (x, y, z) = (x + dx, floor + dy, z + dz);
                    let state = region.get(x, y, z);
                    let closed =
                        |x: i32, y: i32, z: i32| self.plants.is_sturdy(region.get(x, y, z));
                    if !blocks.is_air(state)
                        && !blocks.has_water(state)
                        && closed(x, y - 1, z)
                        && SIDES.iter().all(|(dx, dz)| closed(x + dx, y, z + dz))
                    {
                        any |= region.set(x, y, z, self.magma);
                    }
                }
            }
        }
        any
    }
}

/// A patch of sculk spreading from an open block next to a wall.
#[derive(Debug)]
pub struct SculkPatch {
    plants: Arc<Plants>,
    veins: Faces,
    sculk: State,
    sensor: State,
    shrieker: State,
    inhibitors: StateSet,
    replaceable: StateSet,
    charges: i32,
    amount: i32,
    attempts: i32,
    rounds: i32,
    growth_rounds: i32,
}

/// Out of this many charges that come to rest on sculk, one grows a sensor.
const SENSOR_ODDS: i32 = 10;
/// Out of this many growths, one is a shrieker.
const SHRIEKER_ODDS: i32 = 11;
/// No growth when this many already stand nearby.
const MAX_GROWTHS_NEARBY: usize = 2;
/// How far nearby growths count, sideways and up or down.
const GROWTH_RANGE: (i32, i32) = (4, 2);

impl SculkPatch {
    pub fn parse(value: &Value, loader: &Loader<'_>) -> Result<Self, String> {
        let blocks = loader.blocks;
        let named = |name: &str| {
            blocks
                .default_state(name)
                .ok_or_else(|| format!("unknown block {name}"))
        };
        Ok(Self {
            plants: Arc::clone(&loader.plants),
            veins: Faces::new(blocks, "minecraft:sculk_vein")?,
            sculk: named("minecraft:sculk")?,
            sensor: named("minecraft:sculk_sensor")?,
            shrieker: blocks.with(named("minecraft:sculk_shrieker")?, "can_summon", "true"),
            inhibitors: blocks.tag("minecraft:sculk_growth_inhibitors"),
            replaceable: blocks.tag("minecraft:sculk_replaceable_world_gen"),
            charges: int(value, "charge_count")?,
            amount: int(value, "amount_per_charge")?,
            attempts: int(value, "spread_attempts")?,
            rounds: int_or(value, "spread_rounds", 1)?,
            growth_rounds: int_or(value, "growth_rounds", 0)?,
        })
    }

    pub fn place(&self, placer: &mut Placer<'_, '_>, at: Pos) -> bool {
        let region = &*placer.region;
        let blocks = region.blocks;
        let here = read(region, at);
        if !region.contains(at.0, at.1, at.2)
            || !(blocks.is_air(here) || blocks.is_liquid(here) && blocks.has_water(here))
        {
            return false;
        }
        let start = Direction::ALL
            .into_iter()
            .map(|way| side(way, at))
            .find(|wall| self.is_ground(read(region, *wall)));
        let Some(start) = start else {
            return Direction::ALL
                .into_iter()
                .any(|way| self.plants.is_sturdy(read(region, side(way, at))));
        };
        for round in 0..self.rounds + self.growth_rounds {
            for _ in 0..self.charges {
                self.walk(placer, start, round < self.growth_rounds);
            }
        }
        true
    }

    fn is_ground(&self, state: State) -> bool {
        state == self.sculk || self.replaceable.contains(state)
    }

    /// One charge: a walk over exposed blocks that turns each into sculk
    /// until the charge or the attempts run out.
    fn walk(&self, placer: &mut Placer<'_, '_>, start: Pos, grows: bool) {
        let (mut at, mut charge) = (start, self.amount);
        for _ in 0..self.attempts {
            if charge <= 0 {
                break;
            }
            if read(placer.region, at) != self.sculk {
                placer.region.set(at.0, at.1, at.2, self.sculk);
                charge -= 1;
                self.fringe(placer, at);
            } else if grows || placer.random.next_int_bounded(self.attempts.max(1)) == 0 {
                self.grow(placer, at);
            }
            let mut step = || placer.random.next_int_bounded(3) - 1;
            let next = (at.0 + step(), at.1 + step(), at.2 + step());
            // Charges go along faces and edges, never across a corner.
            let moved = [next.0 != at.0, next.1 != at.1, next.2 != at.2];
            if moved.iter().filter(|moved| **moved).count() < 3
                && self.is_ground(read(placer.region, next))
                && is_exposed(placer.region, next)
            {
                at = next;
            }
        }
    }

    /// Veins on the neighbours a new sculk block leaves uncovered.
    fn fringe(&self, placer: &mut Placer<'_, '_>, at: Pos) {
        for way in Direction::ALL {
            let open = side(way, at);
            if placer.random.next_bool()
                && let Some(state) =
                    self.veins.attach(placer.region, &self.plants, open, way.opposite())
                // On sculk itself veins disappear; they edge other blocks.
                && let Some(next) = Direction::ALL
                    .into_iter()
                    .find(|other| {
                        *other != way.opposite()
                            && self.replaceable.contains(read(placer.region, side(*other, open)))
                    })
                && let Some(edge) = self.veins.attach(placer.region, &self.plants, open, next)
                && state != edge
            {
                placer.region.set(open.0, open.1, open.2, edge);
            }
        }
    }

    /// A sensor, or rarely a shrieker, on top of sculk.
    fn grow(&self, placer: &mut Placer<'_, '_>, (x, y, z): Pos) {
        if placer.random.next_int_bounded(SENSOR_ODDS) != 0 {
            return;
        }
        let region = &mut *placer.region;
        if !region.blocks.is_air(region.get(x, y + 1, z)) {
            return;
        }
        let (wide, tall) = GROWTH_RANGE;
        let nearby = (-wide..=wide)
            .flat_map(|dx| (-wide..=wide).map(move |dz| (dx, dz)))
            .flat_map(|(dx, dz)| (0..=tall).map(move |dy| (dx, dy, dz)))
            .filter(|(dx, dy, dz)| self.inhibitors.contains(region.get(x + dx, y + dy, z + dz)))
            .count();
        if nearby <= MAX_GROWTHS_NEARBY {
            let state = if placer.random.next_int_bounded(SHRIEKER_ODDS) == 0 {
                self.shrieker
            } else {
                self.sensor
            };
            region.set(x, y + 1, z, state);
        }
    }
}

fn is_exposed(region: &Region<'_>, at: Pos) -> bool {
    Direction::ALL.into_iter().any(|way| {
        let state = read(region, side(way, at));
        region.blocks.is_air(state)
            || region.blocks.has_water(state)
            || !region.blocks.is_solid(state)
    })
}
