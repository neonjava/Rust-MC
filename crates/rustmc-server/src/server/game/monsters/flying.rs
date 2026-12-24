//! Phantoms: they circle high above a player and dive at them.
//!
//! Why: a phantom has no legs and no way to look for. It steers through the air like
//! a glider, which cannot stop, and so its victims have a chance to strike back.
//! Done: circles that grow and move up and down, looking for the highest player,
//! dives and what ends them, bodies of every size, their files.
//! Cats end a dive.
//! TODO: the wind and web that slow them down.
//!
//! Sources: phantoms followed tick by tick on the official Java 26.3 server, circling
//! and hunting, below roofs and near the ground (docs/provenance/phantoms.md).

use std::collections::BTreeMap;

use super::Monster;
use super::hunt::Prey;
use super::kinds::{Family, MonsterKind};
use crate::chunk_adapter::StateKind;
use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::server::game::blocks::PLAYER_HEIGHT;
use crate::server::game::combat::Difficulty;
use crate::server::game::fluids::FluidKind;
use crate::server::game::mobs::{Feared, turned};
use crate::server::game::movement::WorldBlocks;
use crate::server::game::movement::room::{Room, walls_in};
use crate::storage::nbt::Tag;
use crate::vanilla::random::RandomSource;

type Pos = (i32, i32, i32);

/// Its size in a file, and the block it circles above.
const SIZE: &str = "size";
const ANCHOR: &str = "anchor_pos";
const LARGEST: i32 = 64;
/// How much larger each step of size makes it.
const GROWTH: f64 = 0.15;
/// A new one circles so many blocks above the place it came to.
const ABOVE_START: i32 = 5;

pub(super) const SWOOP_SOUND: &str = "minecraft:entity.phantom.swoop";
pub(super) const SWOOP_VOLUME: f32 = 10.0;
const SWOOP_PITCH: f32 = 0.95;
const SWOOP_PITCH_MORE: f32 = 0.1;
/// World Event: a phantom bites, which clients hear.
const EVENT_BITES: i32 = 1039;

/// The radius of a new circle, the blocks one grows by, and how large it gets.
const NARROWEST: f64 = 5.0;
const WIDER: f64 = 10.0;
const WIDEST: f64 = 15.0;
/// The lowest height of a circle above its anchor, and how much higher it may be.
const LOWEST: f64 = -8.0;
const HIGHER: f64 = 9.0;
/// A circle at least so high keeps away from the ground, one at most so high from a
/// ceiling.
const OFF_THE_GROUND: f64 = -3.0;
const OFF_THE_CEILING: f64 = -5.0;
/// In one of so many turns a circle gets another height, grows, or goes on at another
/// angle.
const NEW_HEIGHT: u32 = 175;
const GROWS: u32 = 125;
const NEW_ANGLE: u32 = 225;
/// Degrees from one point of a circle to the next, and how near it has to get.
const NEXT_POINT: f64 = 15.0;
const REACHED: f64 = 2.0;

/// It thinks in one of so many ticks: its turns.
const THINKS_EVERY: u32 = 2;
/// Turns until a new one looks for players, and between two looks.
const FIRST_LOOK: u32 = 10;
const LOOKS_EVERY: u32 = 30;
/// How far it sees, how far to the sides, and how far up and down.
const SIGHT: f64 = 64.0;
const SIGHT_SIDEWAYS: f64 = 16.0;
/// How many players it looks for at most in one look.
const SIGHT_LINES: usize = 4;
/// Its turns above a player before it dives, with the first.
const DIVES_AFTER: u32 = 5;
/// How high above its victim it gathers, and above the ground after a dive.
const ABOVE_VICTIM: i32 = 20;
const ABOVE_GROUND: i32 = 10;
const ABOVE_MORE: u32 = 20;
/// How near a cat keeps it from diving, to the sides and up and down, and ticks
/// between two looks for one.
const FEARS_CATS: [f64; 2] = [16.0, 16.0];
const MINDS_CATS_EVERY: u64 = 20;
/// The gap between two bodies over which it bites.
const BITES: f64 = 0.2;
const PLAYER_HALF_WIDTH: f64 = 0.3;

/// Degrees it turns in a tick.
const TURN: f32 = 4.0;
/// How much a slope shortens its way to the sides.
const SLOPE: f64 = 0.7;
/// Its speed when it turns and when it flies straight on, how it gets from one to the
/// other, and what a wall leaves of it.
const SLOW: f64 = 0.2;
const FAST: f64 = 1.8;
const BRAKES: f64 = 0.025;
const GAINS: f64 = 0.005;
const STUNNED: f64 = 0.1;
/// The share of the speed it wants that it gets in one tick.
const STEERS: f64 = 0.2;
/// The share of its speed that is left after a tick in the air, on the ground, in
/// water and in lava.
const IN_AIR: f64 = 0.91;
const ON_GROUND: f64 = 0.546;
const IN_WATER: f64 = 0.8;
const IN_LAVA: f64 = 0.5;
/// A shorter way than this is none.
const NOTHING: f64 = 1.0e-5;

/// What only a phantom has.
#[derive(Debug, Clone)]
pub(in crate::server::game) struct Flyer {
    pub size: u8,
    /// The block it circles above.
    anchor: Option<[i32; 3]>,
    /// Where it flies to now.
    goal: [f64; 3],
    speed: f64,
    /// Whether it flew against a wall in the last tick.
    bumped: bool,
    /// Its circle, unless it dives.
    circle: Option<Circle>,
    /// The angle of the last point of a circle, in degrees.
    angle: f64,
    /// Ticks until its next turn, and turns until its next look.
    thinks_in: u32,
    looks_in: u32,
    /// Whether it still sees whom it found.
    follows: bool,
    /// Turns until it dives, while it gathers above somebody.
    dives_in: Option<u32>,
    /// Whether it is time to dive, and whether it does.
    is_diving: bool,
    chases: bool,
    /// The tick from which it looks for cats again.
    minds_cats_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Circle {
    radius: f64,
    /// Above the anchor.
    height: f64,
    /// Which way round: 1 or -1.
    way: f64,
}

impl Circle {
    fn new(random: &mut RandomSource) -> Self {
        Self {
            radius: NARROWEST + random.next_double() * WIDER,
            height: Self::any_height(random),
            way: if random.next_bool() { 1.0 } else { -1.0 },
        }
    }

    fn any_height(random: &mut RandomSource) -> f64 {
        LOWEST + random.next_double() * HIGHER
    }

    /// One block wider, or the smallest again and the other way round.
    fn grow(&mut self) {
        self.radius += 1.0;
        if self.radius > WIDEST {
            (self.radius, self.way) = (NARROWEST, -self.way);
        }
    }
}

/// Whom a phantom is after.
#[derive(Debug, Clone, Copy)]
struct Victim {
    id: ConnectionId,
    feet: [f64; 3],
    is_seen: bool,
}

/// What a phantom did in a tick besides flying.
#[derive(Debug, Default)]
pub(super) struct Flown {
    /// Whom it bit, and how hard.
    pub hit: Option<(ConnectionId, f32)>,
    /// How high the sound of a dive is that began.
    pub swoops: Option<f32>,
}

/// The tag with the anchor of a phantom that comes to `position`.
pub(super) fn first_anchor(position: [f64; 3]) -> (String, Tag) {
    let [x, y, z] = position.map(|part| part.floor() as i32);
    let anchor = [x, y.saturating_add(ABOVE_START), z];
    (ANCHOR.to_owned(), Tag::IntArray(anchor.to_vec()))
}

fn block_of(position: [f64; 3]) -> [i32; 3] {
    position.map(|part| part.floor() as i32)
}

/// `from`, or as much nearer to `to` as `most` allows.
fn nearer(from: f64, to: f64, most: f64) -> f64 {
    from + (to - from).clamp(-most, most)
}

impl Flyer {
    pub fn of(kind: MonsterKind, tags: &BTreeMap<String, Tag>) -> Option<Self> {
        if kind.family() != Family::Phantom {
            return None;
        }
        let size = tags.get(SIZE).and_then(Tag::as_i32).unwrap_or(0);
        let anchor = match tags.get(ANCHOR) {
            Some(Tag::IntArray(at)) => <[i32; 3]>::try_from(at.as_slice()).ok(),
            _ => None,
        };
        Some(Self {
            size: size.clamp(0, LARGEST) as u8,
            anchor,
            goal: [0.0; 3],
            speed: STUNNED,
            bumped: false,
            circle: None,
            angle: 0.0,
            thinks_in: 1,
            looks_in: FIRST_LOOK,
            follows: false,
            dives_in: None,
            is_diving: false,
            chases: false,
            minds_cats_at: 0,
        })
    }

    pub fn write(&self, tags: &mut BTreeMap<String, Tag>) {
        tags.insert(SIZE.to_owned(), Tag::Int(i32::from(self.size)));
        if let Some(anchor) = self.anchor {
            tags.insert(ANCHOR.to_owned(), Tag::IntArray(anchor.to_vec()));
        }
    }

    /// How much larger it is than the smallest.
    pub fn times(&self) -> f64 {
        1.0 + GROWTH * f64::from(self.size)
    }

    fn damage(&self, difficulty: Difficulty) -> f32 {
        // The official server forgets to make the smallest as strong as their size.
        let damage = match self.size {
            0 => 2.0,
            size => 6.0 + f32::from(size),
        };
        match difficulty {
            Difficulty::Peaceful => 0.0,
            Difficulty::Easy => damage.min(damage / 2.0 + 1.0),
            Difficulty::Normal => damage,
            Difficulty::Hard => damage * 1.5,
        }
    }

    /// Flies to the next point of its circle.
    fn go_round(&mut self, position: [f64; 3]) {
        let Some(circle) = self.circle else {
            return;
        };
        let [x, y, z] = self
            .anchor
            .get_or_insert_with(|| block_of(position))
            .map(f64::from);
        self.angle = (self.angle + circle.way * NEXT_POINT) % 360.0;
        let (sin, cos) = self.angle.to_radians().sin_cos();
        self.goal = [
            x + circle.radius * cos,
            y + circle.height,
            z + circle.radius * sin,
        ];
    }

    /// One turn of circling, with `below` and `above` telling whether there is a
    /// block at its feet or its back.
    fn circle(&mut self, position: [f64; 3], below: bool, above: bool, random: &mut RandomSource) {
        let Some(circle) = &mut self.circle else {
            return;
        };
        if random.next_int_bounded(NEW_HEIGHT) == 0 {
            circle.height = Circle::any_height(random);
        }
        if random.next_int_bounded(GROWS) == 0 {
            circle.grow();
        }
        if random.next_int_bounded(NEW_ANGLE) == 0 {
            self.angle = random.next_double() * 360.0;
            self.go_round(position);
        }
        let away: f64 = (0..3)
            .map(|axis| (self.goal[axis] - position[axis]).powi(2))
            .sum();
        if away < REACHED * REACHED {
            self.go_round(position);
        }
        if self.goal[1] < position[1] && below {
            self.keep_height(|height| height.max(OFF_THE_GROUND), position);
        }
        if self.goal[1] > position[1] && above {
            self.keep_height(|height| height.min(OFF_THE_CEILING), position);
        }
    }

    fn keep_height(&mut self, bound: impl Fn(f64) -> f64, position: [f64; 3]) {
        if let Some(circle) = &mut self.circle {
            circle.height = bound(circle.height);
        }
        self.go_round(position);
    }

    /// Steers towards its goal: the new yaw, pitch and speed along the axes.
    fn steer(
        &mut self,
        position: [f64; 3],
        velocity: [f64; 3],
        yaw: f32,
    ) -> Option<(f32, f32, [f64; 3])> {
        let [mut dx, dy, mut dz] = [0, 1, 2].map(|axis| self.goal[axis] - position[axis]);
        let away = dx.hypot(dz);
        if away <= NOTHING {
            return None;
        }
        let shorter = 1.0 - (dy * SLOPE).abs() / away;
        (dx, dz) = (dx * shorter, dz * shorter);
        let sideways = dx.hypot(dz);
        let whole = sideways.hypot(dy);
        let towards = dz.atan2(dx).to_degrees() as f32 - 90.0;
        let next = turned(yaw, towards, TURN);
        // It is fast once it need not turn as hard as it can.
        self.speed = if (turned(yaw, towards, 180.0) - yaw).abs() < TURN {
            nearer(self.speed, FAST, GAINS * FAST / self.speed)
        } else {
            nearer(self.speed, SLOW, BRAKES)
        };
        let climb = dy.atan2(sideways);
        let along = f64::from(next + 90.0).to_radians();
        let wanted = [
            along.cos() * (dx / whole).abs(),
            climb.sin() * (dy / whole).abs(),
            along.sin() * (dz / whole).abs(),
        ];
        let velocity: [f64; 3] = std::array::from_fn(|axis| {
            velocity[axis] + (self.speed * wanted[axis] - velocity[axis]) * STEERS
        });
        Some((next, climb.to_degrees() as f32, velocity))
    }
}

impl Monster {
    /// Whether a phantom touches somebody whose feet are at `feet`.
    fn bites(&self, feet: [f64; 3]) -> bool {
        let (half_width, height) = self.bounds();
        let victim = Room::of_body(feet, PLAYER_HALF_WIDTH, PLAYER_HEIGHT);
        let mut mouth = Room::of_body(self.position, half_width, height);
        for axis in 0..3 {
            mouth.from[axis] -= BITES;
            mouth.to[axis] += BITES;
        }
        mouth.overlaps(&victim)
    }
}

impl Game {
    /// One tick in the life of a phantom among `players` that can be hurt.
    pub(super) fn tick_phantom(
        &mut self,
        mob: &mut Monster,
        players: &[(ConnectionId, [f64; 3])],
        cats: &Feared,
    ) -> Flown {
        let mut flown = Flown::default();
        // A copy, because the size of the monster is asked for meanwhile.
        let Some(mut flyer) = mob.flyer.clone() else {
            return flown;
        };
        flyer.thinks_in = flyer.thinks_in.saturating_sub(1);
        if flyer.thinks_in == 0 {
            flyer.thinks_in = THINKS_EVERY;
            self.think(&mut flyer, mob, players, cats, &mut flown);
        }
        self.fly(&mut flyer, mob);
        mob.flyer = Some(flyer);
        flown
    }

    /// One turn: what it gives up comes first, then what it begins, and then it goes
    /// on. So a turn passes from a bite until it circles, and another until it leaves.
    fn think(
        &mut self,
        flyer: &mut Flyer,
        mob: &mut Monster,
        players: &[(ConnectionId, [f64; 3])],
        cats: &Feared,
        flown: &mut Flown,
    ) {
        let mut victim = self.victim_of(flyer, mob, players);
        if !victim.is_some_and(|victim| victim.is_seen) && flyer.dives_in.take().is_some() {
            self.rise(flyer, mob.position);
        }
        if flyer.chases && self.is_hissed_at(flyer, mob, cats) {
            flyer.is_diving = false;
        }
        if flyer.chases && !(flyer.is_diving && victim.is_some()) {
            (flyer.chases, flyer.is_diving) = (false, false);
            mob.hunt.start(None);
            victim = None;
        }

        if let Some(Victim { feet, .. }) = victim.filter(|victim| victim.is_seen)
            && flyer.dives_in.is_none()
        {
            (flyer.dives_in, flyer.is_diving) = (Some(DIVES_AFTER), false);
            self.hover_above(flyer, feet);
        }
        flyer.chases = flyer.is_diving && victim.is_some();
        if flyer.chases {
            flyer.circle = None;
        } else if flyer.circle.is_none() {
            flyer.circle = Some(Circle::new(&mut self.random));
            flyer.go_round(mob.position);
        }

        if let Some(Victim { feet, .. }) = victim {
            self.gather(flyer, feet, flown);
        }
        match victim.filter(|_| flyer.chases) {
            Some(Victim { id, feet, .. }) => {
                flyer.goal = [feet[0], feet[1] + PLAYER_HEIGHT / 2.0, feet[2]];
                if mob.bites(feet) {
                    flown.hit = Some((id, flyer.damage(self.difficulty)));
                    let [x, y, z] = block_of(mob.position);
                    self.broadcast_level_event(EVENT_BITES, (x, y, z), 0, false);
                }
                // A blow or a wall ends a dive as well.
                if flown.hit.is_some() || flyer.bumped || !mob.protection.is_over() {
                    flyer.is_diving = false;
                }
            }
            None => {
                let [x, y, z] = block_of(mob.position);
                let below = self.is_filled((x, y - 1, z));
                let above = self.is_filled((x, y + 1, z));
                flyer.circle(mob.position, below, above, &mut self.random);
            }
        }
    }

    /// Whether cats near a phantom drive it off, which it asks itself once a second.
    fn is_hissed_at(&mut self, flyer: &mut Flyer, mob: &Monster, cats: &Feared) -> bool {
        if self.tick < flyer.minds_cats_at {
            return false;
        }
        flyer.minds_cats_at = self.tick + MINDS_CATS_EVERY;
        cats.nearest(mob.position, FEARS_CATS).is_some() && self.hiss(mob.position, FEARS_CATS)
    }

    /// Whom it is after now.
    fn victim_of(
        &mut self,
        flyer: &mut Flyer,
        mob: &mut Monster,
        players: &[(ConnectionId, [f64; 3])],
    ) -> Option<Victim> {
        let target = mob.hunt.target;
        let known = players.iter().find(|(id, _)| Some(*id) == target);
        let known = known.map(|&(id, feet)| Victim {
            id,
            feet,
            is_seen: self.is_line_free(mob.eyes(), Prey::eyes_above(feet)),
        });
        if known.is_none() {
            mob.hunt.target = None;
        }
        flyer.follows &= known.is_some_and(|victim| victim.is_seen);
        if flyer.follows {
            return known;
        }
        if flyer.looks_in > 0 {
            flyer.looks_in -= 1;
            return known;
        }
        flyer.looks_in = LOOKS_EVERY;
        let sideways = SIGHT_SIDEWAYS + mob.bounds().0 + PLAYER_HALF_WIDTH;
        let is_near = |(id, feet): &&(ConnectionId, [f64; 3])| {
            let [dx, dz] = [0, 2].map(|axis| (feet[axis] - mob.position[axis]).abs());
            let distance = Prey::of(*id, *feet, mob.position).distance;
            dx < sideways && dz < sideways && distance <= SIGHT
        };
        let mut near: Vec<_> = players.iter().filter(is_near).copied().collect();
        // The highest first.
        near.sort_unstable_by(|(_, a), (_, b)| b[1].total_cmp(&a[1]));
        let found = near
            .into_iter()
            .take(SIGHT_LINES)
            .find(|(_, feet)| self.is_line_free(mob.eyes(), Prey::eyes_above(*feet)));
        let Some((id, feet)) = found else {
            return known;
        };
        mob.hunt.start(Some(id));
        flyer.follows = true;
        Some(Victim {
            id,
            feet,
            is_seen: true,
        })
    }

    /// Lets one that gathers above its victim dive after a while.
    fn gather(&mut self, flyer: &mut Flyer, feet: [f64; 3], flown: &mut Flown) {
        let Some(left) = flyer.dives_in.as_mut().filter(|_| !flyer.is_diving) else {
            return;
        };
        *left = left.saturating_sub(1);
        if *left == 0 {
            flyer.is_diving = true;
            self.hover_above(flyer, feet);
            let more = self.random.next_float() * SWOOP_PITCH_MORE;
            flown.swoops = Some(SWOOP_PITCH + more);
        }
    }

    /// Circles high above a victim from now on.
    fn hover_above(&mut self, flyer: &mut Flyer, feet: [f64; 3]) {
        let [x, y, z] = block_of(feet);
        let above = y + ABOVE_VICTIM + self.random.next_int_bounded(ABOVE_MORE) as i32;
        let above = above.max(self.store.sea_level() + 1);
        flyer.anchor = Some([x, above, z]);
    }

    /// Circles above the ground below its anchor from now on.
    fn rise(&mut self, flyer: &mut Flyer, position: [f64; 3]) {
        let [x, y, z] = flyer.anchor.unwrap_or_else(|| block_of(position));
        let ground = self.store.highest(x, z, |state| self.stops_rain(state));
        let ground = ground.map_or(y, |top| top + 1);
        // The height in a file may be anything.
        let more = self.random.next_int_bounded(ABOVE_MORE) as i32;
        flyer.anchor = Some([x, ground.saturating_add(ABOVE_GROUND + more), z]);
    }

    /// Whether there is anything but air at `pos`.
    fn is_filled(&self, (x, y, z): Pos) -> bool {
        let state = self.store.block(x, y, z);
        state.is_some_and(|state| self.source.tables.kind(state) != Some(StateKind::Air))
    }

    /// Moves it on by one tick, up to the blocks in its way.
    fn fly(&mut self, flyer: &mut Flyer, mob: &mut Monster) {
        if std::mem::take(&mut flyer.bumped) {
            mob.yaw += 180.0;
            flyer.speed = STUNNED;
        }
        if let Some((yaw, pitch, velocity)) = flyer.steer(mob.position, mob.velocity, mob.yaw) {
            (mob.yaw, mob.pitch, mob.velocity) = (yaw, pitch, velocity);
        }
        mob.mind.look.head = mob.yaw;

        let [x, y, z] = block_of(mob.position);
        let kept = match self.fluid_at((x, y, z)).map(|fluid| fluid.kind) {
            Some(FluidKind::Water) => IN_WATER,
            Some(FluidKind::Lava) => IN_LAVA,
            None if mob.on_ground => ON_GROUND,
            None => IN_AIR,
        };
        let (half_width, height) = mob.bounds();
        let mut room = Room::of_body(mob.position, half_width, height);
        let way = mob.velocity;
        let around = (0..3).fold(room, |room, axis| room.swept(axis, way[axis]));
        let mut blocks = WorldBlocks {
            store: &self.store,
            tables: &self.source.tables,
            tags: &self.block_tags,
            shapes: &mut self.mob_walls,
        };
        let walls = walls_in(&around, &room, &mut blocks);
        // Up or down first and then along the longer side, as others do.
        let sides = if way[0].abs() < way[2].abs() {
            [1, 2, 0]
        } else {
            [1, 0, 2]
        };
        for axis in sides {
            let done = room.reach(axis, way[axis], &walls);
            room = room.moved(axis, done);
            mob.position[axis] += done;
            let is_free = (done - way[axis]).abs() <= NOTHING;
            if axis == 1 {
                mob.on_ground = !is_free && way[axis] < 0.0;
            } else {
                flyer.bumped |= !is_free;
            }
            mob.velocity[axis] = if is_free { way[axis] * kept } else { 0.0 };
        }
    }
}

#[cfg(test)]
mod tests;
