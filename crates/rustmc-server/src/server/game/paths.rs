//! How mobs find their way: around walls, over bridges, up steps and past danger.
//!
//! Why: a mob that walks straight at a player stands behind the first fence for
//! good, and one that takes no detour walks into lava.
//!
//! Done: a search (A*) among the places a body of that size fits into, by the
//! real shapes of the blocks; steps and jumps of one block up, drops as deep as
//! the mob dares; detours around water, fire and other dangers, which cost as
//! much as on the official server; the nearest place if the goal cannot be
//! reached; the ground of the water for those that sink. How far a search goes
//! is limited.
//! TODO: doors that zombies break and villagers open; rails, which mobs do not
//! walk onto; fish and flying mobs.
//!
//! Sources: minecraft.wiki `Mob AI`, revision 3929102 (what each block costs);
//! the ways of mobs on the same courses on the official Java 26.3 server
//! (docs/provenance/mob-paths.md). How the search works is our own choice.

mod ground;
mod route;

use ground::Ground;
pub(super) use ground::Grounds;
pub(super) use route::{Aim, Planner, Route, Traveller};

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

use super::movement::STEP;
use super::movement::room::{Blocks, Room, walls_in};

type Cell = [i32; 3];

/// How high a mob gets with a jump.
const JUMP: f64 = 1.0;
/// How far below a cell its floor may be: a block that is too high to be walked
/// up in its own cell, as farmland, is the floor of the cell above.
const LOW: f64 = 1.0 - STEP;
/// Differences in height smaller than this are none.
const LEVEL: f64 = 1.0e-3;
/// How much more the guess of what is left counts than the way so far. This makes the
/// search hurry towards the goal, and gives the order of slanted and straight steps in
/// which official mobs walk.
const HASTE: f64 = 1.5;

/// How many cells of water a body sinks through count as one place looked at.
const SUNK_PER_PLACE: usize = 8;

/// The body that looks for a way, and what it dares.
#[derive(Debug, Clone, Copy)]
pub(super) struct Walker {
    pub half_width: f64,
    pub height: f64,
    /// Blocks it jumps down.
    pub deepest: i32,
    /// Whether it swims at the top of the water; others walk on its ground.
    pub floats: bool,
    pub dares: Dares,
}

impl Walker {
    /// How many cells the body is wide.
    fn width(&self) -> i32 {
        ((self.half_width * 2.0).ceil() as i32).max(1)
    }

    fn slack(&self) -> f64 {
        slack(self.half_width)
    }

    /// How far the middle of its first cell is from its own middle, along each axis. It is
    /// at a place when it is near the middle of that cell, though it goes for the middle of
    /// all of them.
    fn lead(&self) -> f64 {
        f64::from(self.width() - 1) / 2.0
    }

    /// The first cell of its body when it is at `place`.
    fn first_cell(&self, [x, y, z]: [f64; 3]) -> Cell {
        let less = self.lead();
        [x - less, y + LOW - LEVEL, z - less].map(|place| place.floor() as i32)
    }
}

/// How near the middle of a cell, along each axis, a body that reaches `half_width` to
/// each side turns to the next one.
fn slack(half_width: f64) -> f64 {
    /// Wider bodies turn when their side gets there, others when this is left.
    const WIDE: f64 = 0.75;
    if half_width * 2.0 > WIDE {
        half_width
    } else {
        WIDE - half_width
    }
}

/// What a kind of mob thinks of dangers, where kinds differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Dares {
    /// Goes through fire and over magma if it must.
    pub fire: bool,
    /// Does not mind water.
    pub water: bool,
}

/// Blocks and what each of them means to who walks there.
pub(super) trait Terrain: Blocks {
    fn ground(&mut self, cell: Cell) -> Ground;
}

/// What a body finds in a cell.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    /// No room, or nothing to be risked.
    Blocked,
    /// Room, but no floor.
    Air,
    Stand(Stand),
}

/// Room with a floor.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Stand {
    /// How high the floor is.
    floor: f64,
    /// What it costs on top of the way.
    cost: f64,
    /// Whether its cells are empty and the floor is right below them, so that
    /// nothing is in the way between two such places side by side.
    is_clear: bool,
}

/// The way that was found: where to go, one after the other.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Found {
    pub places: Vec<[f64; 3]>,
    /// Whether it ends at the goal and not only near it.
    pub complete: bool,
    /// How many places were looked at.
    pub looked_at: usize,
}

/// A cell that waits to be looked at; the most promising comes first.
struct Waiting {
    guess: f64,
    cell: Cell,
}

impl Ord for Waiting {
    fn cmp(&self, other: &Self) -> Ordering {
        // The heap gives the greatest, so the smallest guess has to be it.
        other
            .guess
            .total_cmp(&self.guess)
            .then_with(|| other.cell.cmp(&self.cell))
    }
}

impl PartialOrd for Waiting {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Waiting {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Waiting {}

/// How a cell was reached.
struct Reached {
    from: Option<Cell>,
    cost: f64,
    floor: f64,
    /// Whether a mob may stay there if it gets no farther.
    is_rest: bool,
    done: bool,
}

/// The directions of a step.
const WAYS: [(i32, i32); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (1, -1),
    (-1, 1),
    (-1, -1),
];

struct Search<'a, T> {
    walker: Walker,
    terrain: &'a mut T,
    places: HashMap<Cell, Place>,
    /// How many cells of water were looked through for their ground.
    sunk: usize,
}

/// How many steps along the axes lie between two cells.
fn steps_between(a: Cell, b: Cell) -> u32 {
    a.iter().zip(b).map(|(a, b)| a.abs_diff(b)).sum()
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3)
        .map(|axis| (a[axis] - b[axis]).powi(2))
        .sum::<f64>()
        .sqrt()
}

impl<T: Terrain> Search<'_, T> {
    /// Where a body stands whose cells begin with this one: in the middle of
    /// the cell, or of all its cells if it is wider than one.
    fn middle(&self, [x, _, z]: Cell, floor: f64) -> [f64; 3] {
        let half = f64::from(self.walker.width()) / 2.0;
        [f64::from(x) + half, floor, f64::from(z) + half]
    }

    /// The first cell of a body at `place`.
    fn cell_at(&self, place: [f64; 3]) -> Cell {
        self.walker.first_cell(place)
    }

    fn body_at(&self, place: [f64; 3]) -> Room {
        Room::of_body(place, self.walker.half_width, self.walker.height)
    }

    /// Whether nothing is in the way of `room`.
    fn is_free(&mut self, room: &Room) -> bool {
        // An empty start: every box counts.
        let nowhere = Room {
            from: [0.0; 3],
            to: [0.0; 3],
        };
        !walls_in(room, &nowhere, self.terrain)
            .iter()
            .any(|wall| wall.overlaps(room))
    }

    fn place(&mut self, cell: Cell) -> Place {
        if let Some(known) = self.places.get(&cell) {
            return *known;
        }
        let place = self.look_at(cell);
        self.places.insert(cell, place);
        place
    }

    fn look_at(&mut self, cell: Cell) -> Place {
        let bottom = f64::from(cell[1]);
        let nowhere = Room {
            from: [0.0; 3],
            to: [0.0; 3],
        };
        // All its cells, from the lowest floor up to the head of who stands on
        // a slab.
        let wide = f64::from(self.walker.width());
        let [x, z] = [cell[0], cell[2]].map(f64::from);
        let around = Room {
            from: [x + LEVEL, bottom - LOW + LEVEL, z + LEVEL],
            to: [
                x + wide - LEVEL,
                bottom + STEP + self.walker.height,
                z + wide - LEVEL,
            ],
        };
        let mut is_clear = true;
        let mut floor: Option<f64> = None;
        let body = self.body_at(self.middle(cell, bottom));
        let reach = Room {
            from: [body.from[0], around.from[1], body.from[2]],
            to: [body.to[0], around.to[1], body.to[2]],
        };
        let walls = walls_in(&around, &nowhere, self.terrain);
        for wall in &walls {
            let top = wall.to[1];
            is_clear &= top <= bottom + LEVEL;
            if !wall.overlaps(&reach) {
                continue;
            }
            if wall.from[1] < bottom - LEVEL && top > bottom + LEVEL {
                // A fence below: too high to get onto.
                return Place::Blocked;
            }
            if top <= bottom + STEP {
                floor = Some(floor.map_or(top, |floor| floor.max(top)));
            }
        }
        let body = self.body_at(self.middle(cell, floor.unwrap_or(bottom)));
        if !is_clear && walls.iter().any(|wall| wall.overlaps(&body)) {
            return Place::Blocked;
        }
        let Some(cost) = self.cost(cell, floor.is_some()) else {
            return Place::Blocked;
        };
        let floats = self.walker.floats && self.terrain.ground(cell) == Ground::Water;
        match floor.or(floats.then_some(bottom)) {
            Some(floor) => Place::Stand(Stand {
                floor,
                cost,
                is_clear,
            }),
            None => Place::Air,
        }
    }

    /// What it costs to be in `cell`, or `None` if no mob goes there.
    fn cost(&mut self, [x, y, z]: Cell, has_floor: bool) -> Option<f64> {
        let dares = self.walker.dares;
        let wide = self.walker.width();
        let high = (self.walker.height.ceil() as i32).max(1);
        let mut cost: f64 = 0.0;
        for dx in 0..wide {
            for dz in 0..wide {
                for dy in 0..high {
                    let ground = self.terrain.ground([x + dx, y + dy, z + dz]);
                    cost = cost.max(ground.inside(dares)?);
                }
                if has_floor {
                    let ground = self.terrain.ground([x + dx, y - 1, z + dz]);
                    cost = cost.max(ground.below(dares)?);
                }
            }
        }
        // What is beside it matters only on the ground: nobody stays in the air.
        if has_floor && cost < Ground::BESIDE {
            let beside = (-1..=wide).any(|dx| {
                (-1..=wide).any(|dz| {
                    (-1..=1).any(|dy| {
                        self.terrain
                            .ground([x + dx, y + dy, z + dz])
                            .is_feared_beside(dares)
                    })
                })
            });
            if beside {
                cost = Ground::BESIDE;
            }
        }
        Some(cost)
    }

    /// Where a body that goes to `cell`, which has no floor, comes down.
    fn drop_from(&mut self, [x, y, z]: Cell) -> Option<(Cell, Stand)> {
        let mut left = self.walker.deepest;
        let mut below = [x, y, z];
        while left > 0 {
            // It sinks as deep as the water is.
            if self.terrain.ground(below) == Ground::Water {
                self.sunk += 1;
            } else {
                left -= 1;
            }
            below[1] -= 1;
            match self.place(below) {
                Place::Stand(there) => return Some((below, there)),
                Place::Blocked => return None,
                Place::Air => {}
            }
        }
        None
    }

    /// Where a step from `cell` in the direction `(dx, dz)` ends.
    fn step(&mut self, cell: Cell, floor: f64, (dx, dz): (i32, i32)) -> Option<(Cell, Stand)> {
        let slanted = dx != 0 && dz != 0;
        let [x, y, z] = cell;
        let beside = [x + dx, y, z + dz];
        let (end, there) = match self.place(beside) {
            Place::Stand(there) => (beside, there),
            Place::Blocked => {
                let above = [x + dx, y + 1, z + dz];
                let Place::Stand(there) = self.place(above) else {
                    return None;
                };
                (above, there)
            }
            Place::Air => self.drop_from(beside)?,
        };
        let rise = there.floor - floor;
        if rise > JUMP + LEVEL {
            return None;
        }
        let is_clear = |place: Place| matches!(place, Place::Stand(stand) if stand.is_clear);
        let mut all_clear = rise.abs() < LEVEL && there.is_clear && is_clear(self.place(cell));
        if slanted {
            // Around a corner only if one could also walk along both sides.
            for side in [[x + dx, y, z], [x, y, z + dz]] {
                let side = self.place(side);
                if rise.abs() > STEP || !matches!(side, Place::Stand(_)) {
                    return None;
                }
                all_clear &= is_clear(side);
            }
        }
        if !all_clear {
            // The way between the two, at the height of the higher one.
            let height = floor.max(there.floor);
            let here = self.body_at(self.middle(cell, height));
            let way = here.swept(0, f64::from(dx)).swept(2, f64::from(dz));
            if !self.is_free(&way) {
                return None;
            }
        }
        Some((end, there))
    }

    /// The cells within `range` of `first` to which there is a way.
    fn walked(&mut self, first: Cell, floor: f64, range: i32) -> HashSet<Cell> {
        let mut walked = HashSet::from([first]);
        let mut waiting = vec![(first, floor)];
        while let Some((cell, floor)) = waiting.pop() {
            for way in WAYS {
                let Some((there, stand)) = self.step(cell, floor, way) else {
                    continue;
                };
                let is_near = (0..3).all(|axis| (there[axis] - first[axis]).abs() <= range);
                if is_near && walked.insert(there) {
                    waiting.push((there, stand.floor));
                }
            }
        }
        walked
    }

    /// Whether a body can stand in `cell` about as high as `height`.
    fn is_level(&mut self, cell: Cell, height: f64) -> bool {
        matches!(self.place(cell), Place::Stand(stand) if (stand.floor - height).abs() < LEVEL)
    }

    fn run(&mut self, start: [f64; 3], goal: [f64; 3], reach: Reach) -> Found {
        let Reach {
            range,
            limit,
            stops,
        } = reach;
        let first = self.cell_at(start);
        let last = self.cell_at(goal);
        // How far it still is counts to the middle of the block that the goal is in.
        let [middle_x, _, middle_z] = self.middle(last, goal[1]);
        let goal = [middle_x, goal[1], middle_z];
        let mut reached = HashMap::from([(
            first,
            Reached {
                from: None,
                cost: 0.0,
                floor: start[1],
                is_rest: true,
                done: false,
            },
        )]);
        let mut waiting = BinaryHeap::from([Waiting {
            guess: distance(start, goal),
            cell: first,
        }]);
        let mut nearest = (distance(start, goal), 0.0, first);
        let mut complete = false;
        let mut looked_at = 0;
        while let Some(Waiting { cell, .. }) = waiting.pop() {
            let Some(at) = reached.get_mut(&cell) else {
                continue;
            };
            if std::mem::replace(&mut at.done, true) {
                continue;
            }
            let (cost, floor, is_rest) = (at.cost, at.floor, at.is_rest);
            if steps_between(cell, last) <= stops {
                (nearest.2, complete) = (cell, true);
                break;
            }
            let away = distance(self.middle(cell, floor), goal);
            if is_rest && (away, cost) < (nearest.0, nearest.1) {
                nearest = (away, cost, cell);
            }
            if looked_at + self.sunk / SUNK_PER_PLACE >= limit {
                break;
            }
            looked_at += 1;
            for way in WAYS {
                let Some((there, stand)) = self.step(cell, floor, way) else {
                    continue;
                };
                let place = self.middle(there, stand.floor);
                if distance(place, start) > range {
                    continue;
                }
                let cost = cost + distance(self.middle(cell, floor), place) + stand.cost;
                if reached.get(&there).is_some_and(|known| known.cost <= cost) {
                    continue;
                }
                reached.insert(
                    there,
                    Reached {
                        from: Some(cell),
                        cost,
                        floor: stand.floor,
                        is_rest: stand.cost <= Ground::BESIDE,
                        done: false,
                    },
                );
                waiting.push(Waiting {
                    guess: cost + HASTE * distance(place, goal),
                    cell: there,
                });
            }
        }

        let mut places = Vec::new();
        let mut cell = nearest.2;
        while let Some(Reached {
            from: Some(from),
            floor,
            ..
        }) = reached.get(&cell)
        {
            places.push(self.middle(cell, *floor));
            cell = *from;
        }
        // One that stands at the edge of its own block goes for the middle of that first, unless
        // it is behind it.
        let middle = self.middle(first, start[1]);
        let is_off = |axis: usize| (start[axis] - middle[axis]).abs() > self.walker.slack();
        if !places.is_empty() && (is_off(0) || is_off(2)) && self.is_level(first, start[1]) {
            places.push(middle);
        }
        places.reverse();
        Found {
            places,
            complete,
            looked_at: looked_at + self.sunk / SUNK_PER_PLACE,
        }
    }
}

/// How far a search goes.
#[derive(Debug, Clone, Copy)]
pub(super) struct Reach {
    /// How far from the start, in blocks.
    pub range: f64,
    /// Among how many places at most.
    pub limit: usize,
    /// How many steps before the goal the way may end.
    pub stops: u32,
}

/// Looks for a way from `start` to `goal`.
pub(super) fn find(
    start: [f64; 3],
    goal: [f64; 3],
    walker: Walker,
    reach: Reach,
    terrain: &mut impl Terrain,
) -> Found {
    Search {
        walker,
        terrain,
        places: HashMap::new(),
        sunk: 0,
    }
    .run(start, goal, reach)
}

/// The first `most` places in the `columns` around `start` where a body can stand but not
/// walk to, and how many cells were looked at. It looks `range` blocks up and down.
pub(super) fn beyond_reach(
    start: [f64; 3],
    walker: Walker,
    (range, most): (i32, usize),
    columns: &[[i32; 2]],
    terrain: &mut impl Terrain,
) -> (Vec<[f64; 3]>, usize) {
    let mut search = Search {
        walker,
        terrain,
        places: HashMap::new(),
        sunk: 0,
    };
    let first = search.cell_at(start);
    let walked = search.walked(first, start[1], range);
    let mut found = Vec::new();
    for [dx, dz] in columns {
        let highest = (-range..=range).rev().find_map(|dy| {
            let cell = [first[0] + dx, first[1] + dy, first[2] + dz];
            match search.place(cell) {
                Place::Stand(stand) if stand.cost < Ground::BESIDE => Some((cell, stand.floor)),
                _ => None,
            }
        });
        if let Some((cell, floor)) = highest.filter(|(cell, _)| !walked.contains(cell)) {
            found.push(search.middle(cell, floor));
            if found.len() == most {
                break;
            }
        }
    }
    (found, search.places.len())
}

/// Whether `place`, which was on a way, is still one to walk to.
pub(super) fn still_stands(place: [f64; 3], walker: Walker, terrain: &mut impl Terrain) -> bool {
    let mut search = Search {
        walker,
        terrain,
        places: HashMap::new(),
        sunk: 0,
    };
    let cell = search.cell_at(place);
    matches!(search.look_at(cell), Place::Stand(stand) if (stand.floor - place[1]).abs() < LEVEL)
}

#[cfg(test)]
mod tests;
