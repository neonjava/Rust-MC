//! Terrain formulas compiled to a flat list of column operations.
//!
//! Why: the data pack describes terrain as a deep tree of functions. Walking
//! that tree for every block is what makes generation slow. Here the tree is
//! flattened once, equal parts are shared, parts that do not depend on y are
//! worked out once per column, and everything else runs over a whole column
//! of samples at a time.
//! Done: every function the Overworld uses, column evaluation limited to the
//! rows that matter, bounds of a formula over a cell so that fully solid and
//! fully empty cells need no per-block work.
//! Not done: functions only other dimensions use are refused when loading.
//!
//! Sources: `crate::vanilla::density` (RustMC's reference evaluator).

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use super::noise::{BlendedNoise, ColumnNoise, MAX_COLUMN, Rows};
use crate::vanilla::density::{
    Axis, BinaryKind, Density, Node, ShiftKind, Spline, Tiling, UnaryKind,
};
use crate::vanilla::noise::NoiseStack;

/// Index of an operation.
pub type Id = u16;

/// A cubic spline over another operation's value.
#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    Constant(f32),
    Points {
        coordinate: Id,
        locations: Vec<f32>,
        derivatives: Vec<f32>,
        values: Vec<Curve>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Constant(f32),
    Noise {
        noise: u16,
        xz: f64,
        y: f64,
        shift_x: Option<Id>,
        shift_z: Option<Id>,
    },
    /// The horizontal offset noises, sampled at a quarter of the position.
    Shift {
        noise: u16,
        swapped: bool,
    },
    /// A straight ramp in y, clamped at both ends.
    Ramp {
        from: i32,
        to: i32,
        start: f32,
        slope: f32,
    },
    Unary(UnaryKind, Id),
    Binary(BinaryKind, Id, Id),
    Clamp {
        input: Id,
        min: f32,
        max: f32,
    },
    Lerp {
        alpha: Id,
        first: Id,
        second: Id,
    },
    /// One of two operations by whether `input` lies in a half-open range.
    Choose {
        input: Id,
        min: f32,
        max: f32,
        inside: Id,
        outside: Id,
    },
    /// One of several operations by thresholds on `input`.
    Select {
        input: Id,
        thresholds: Vec<f32>,
        options: Vec<Id>,
    },
    Curve(Curve),
    /// Trilinear interpolation of `input` between cell corners.
    Interpolated {
        input: Id,
        slot: u16,
    },
    Blended(u16),
    /// The highest multiple of `cell` below `upper` where `density` is
    /// positive, or `lower`.
    TopSurface {
        density: Id,
        upper: Id,
        lower: i32,
        cell: i32,
    },
}

/// A set of compiled formulas sharing their common parts.
#[derive(Debug, Default)]
pub struct Program {
    pub ops: Vec<Op>,
    /// Whether an operation's value is the same for every y.
    flat: Vec<bool>,
    noises: Vec<ColumnNoise>,
    blended: Vec<BlendedNoise>,
    /// Inputs of the interpolated operations, by slot.
    pub interpolated: Vec<Id>,
    /// Flat operations worth keeping between chunks: those a y-dependent
    /// operation or a root reads, in a fixed order.
    pub kept: Vec<Id>,
}

/// Interpolation cell size the engine supports: 4 blocks wide, 8 high.
pub const CELL_WIDTH: i32 = 4;
pub const CELL_HEIGHT: i32 = 8;

/// Flattens [`Density`] graphs into one [`Program`].
#[derive(Default)]
pub struct Compiler {
    program: Program,
    by_text: HashMap<String, Id>,
    by_node: HashMap<*const Node, Id>,
    by_stack: HashMap<*const NoiseStack, u16>,
    /// Keeps every compiled graph alive so node addresses stay unique.
    alive: Vec<Density>,
}

impl Compiler {
    fn push(&mut self, op: Op, flat: bool) -> Id {
        // Equal operations over equal inputs are the same operation.
        let text = format!("{op:?}");
        if let Some(id) = self.by_text.get(&text) {
            return *id;
        }
        let id = self.program.ops.len() as Id;
        self.program.ops.push(op);
        self.program.flat.push(flat);
        self.by_text.insert(text, id);
        id
    }

    fn flat(&self, id: Id) -> bool {
        self.program.flat[usize::from(id)]
    }

    fn noise(&mut self, stack: &Rc<NoiseStack>) -> u16 {
        let next = self.program.noises.len() as u16;
        *self.by_stack.entry(Rc::as_ptr(stack)).or_insert_with(|| {
            self.program.noises.push(ColumnNoise::new(stack));
            next
        })
    }

    /// Compiles one formula and returns the operation holding its value.
    pub fn add(&mut self, density: &Density) -> Result<Id, String> {
        self.alive.push(density.clone());
        let id = self.compile(density)?;
        self.keep(id);
        Ok(id)
    }

    fn compile(&mut self, density: &Density) -> Result<Id, String> {
        let key = Rc::as_ptr(&density.0);
        if let Some(id) = self.by_node.get(&key) {
            return Ok(*id);
        }
        let id = self.compile_node(&density.0)?;
        self.by_node.insert(key, id);
        Ok(id)
    }

    fn compile_node(&mut self, node: &Node) -> Result<Id, String> {
        Ok(match node {
            Node::Constant(value) => self.push(Op::Constant(*value), true),
            Node::BlendAlpha => self.push(Op::Constant(1.0), true),
            Node::BlendOffset | Node::Beardifier => self.push(Op::Constant(0.0), true),
            Node::Cache { input, .. } | Node::BlendDensity(input) => self.compile(input)?,
            Node::Noise {
                stack,
                xz_scale,
                y_scale,
                shift_x,
                shift_y,
                shift_z,
            } => {
                if self.constant(shift_y)? != Some(0.0) {
                    return Err("noise with a vertical shift".to_owned());
                }
                let shift = |this: &mut Self, shift: &Density| -> Result<Option<Id>, String> {
                    if this.constant(shift)? == Some(0.0) {
                        return Ok(None);
                    }
                    let id = this.compile(shift)?;
                    if this.flat(id) {
                        Ok(Some(id))
                    } else {
                        Err("noise shifted by a y-dependent function".to_owned())
                    }
                };
                let (shift_x, shift_z) = (shift(self, shift_x)?, shift(self, shift_z)?);
                let noise = self.noise(stack);
                let op = Op::Noise {
                    noise,
                    xz: *xz_scale,
                    y: *y_scale,
                    shift_x,
                    shift_z,
                };
                self.push(op, *y_scale == 0.0)
            }
            Node::ShiftNoise { kind, stack, .. } => {
                let swapped = match kind {
                    ShiftKind::Xy => false,
                    ShiftKind::Z => true,
                    ShiftKind::X => return Err("three-dimensional shift noise".to_owned()),
                };
                let noise = self.noise(stack);
                self.push(Op::Shift { noise, swapped }, true)
            }
            Node::Axial {
                axis,
                tiling,
                from_coordinate,
                coordinate_range,
                from_value,
                coordinate_factor,
            } => {
                if *axis != Axis::Y || *tiling != Tiling::ClampToEdge || *coordinate_range < 0 {
                    return Err("a ramp other than a rising clamped y ramp".to_owned());
                }
                let op = Op::Ramp {
                    from: *from_coordinate,
                    to: from_coordinate.saturating_add(*coordinate_range),
                    start: *from_value,
                    slope: *coordinate_factor,
                };
                self.push(op, false)
            }
            Node::Unary(kind, input) => {
                let input = self.compile(input)?;
                self.push(Op::Unary(*kind, input), self.flat(input))
            }
            Node::Binary(kind, left, right) => {
                let (left, right) = (self.compile(left)?, self.compile(right)?);
                let constant = |this: &Self, id: Id| match this.program.ops[usize::from(id)] {
                    Op::Constant(value) => Some(value),
                    _ => None,
                };
                match (kind, constant(self, left), constant(self, right)) {
                    (BinaryKind::Add, _, Some(0.0)) => left,
                    (BinaryKind::Add, Some(0.0), _) => right,
                    (_, Some(a), Some(b)) => self.push(Op::Constant(kind.apply(a, b)), true),
                    _ => {
                        let flat = self.flat(left) && self.flat(right);
                        self.push(Op::Binary(*kind, left, right), flat)
                    }
                }
            }
            Node::Clamp { input, min, max } => {
                let input = self.compile(input)?;
                self.push(
                    Op::Clamp {
                        input,
                        min: *min,
                        max: *max,
                    },
                    self.flat(input),
                )
            }
            Node::Lerp {
                alpha,
                first,
                second,
            } => {
                let alpha = self.compile(alpha)?;
                let (first, second) = (self.compile(first)?, self.compile(second)?);
                match self.program.ops[usize::from(alpha)] {
                    Op::Constant(0.0) => first,
                    Op::Constant(1.0) => second,
                    _ => {
                        let flat = self.flat(alpha) && self.flat(first) && self.flat(second);
                        self.push(
                            Op::Lerp {
                                alpha,
                                first,
                                second,
                            },
                            flat,
                        )
                    }
                }
            }
            Node::RangeChoice {
                input,
                min_inclusive,
                max_exclusive,
                when_in_range,
                when_out_of_range,
            } => {
                let input = self.compile(input)?;
                let inside = self.compile(when_in_range)?;
                let outside = self.compile(when_out_of_range)?;
                let flat = self.flat(input) && self.flat(inside) && self.flat(outside);
                let op = Op::Choose {
                    input,
                    min: *min_inclusive,
                    max: *max_exclusive,
                    inside,
                    outside,
                };
                self.push(op, flat)
            }
            Node::IntervalSelect {
                input,
                thresholds,
                functions,
            } => {
                let input = self.compile(input)?;
                let options = functions
                    .iter()
                    .map(|f| self.compile(f))
                    .collect::<Result<Vec<_>, _>>()?;
                let flat = self.flat(input) && options.iter().all(|id| self.flat(*id));
                self.push(
                    Op::Select {
                        input,
                        thresholds: thresholds.to_vec(),
                        options,
                    },
                    flat,
                )
            }
            Node::Spline(spline) => {
                let mut flat = true;
                let curve = self.curve(spline, &mut flat)?;
                self.push(Op::Curve(curve), flat)
            }
            Node::Interpolated {
                input,
                cell_size_xz,
                cell_size_y,
                ..
            } => {
                if (*cell_size_xz, *cell_size_y) != (CELL_WIDTH, CELL_HEIGHT) {
                    return Err(format!(
                        "interpolation cells of {cell_size_xz}x{cell_size_y}"
                    ));
                }
                let input = self.compile(input)?;
                let slot = match self.program.interpolated.iter().position(|id| *id == input) {
                    Some(slot) => slot,
                    None => {
                        self.keep(input);
                        self.program.interpolated.push(input);
                        self.program.interpolated.len() - 1
                    }
                };
                self.push(
                    Op::Interpolated {
                        input,
                        slot: slot as u16,
                    },
                    false,
                )
            }
            Node::Blended(set) => {
                self.program.blended.push(BlendedNoise::new(set));
                let index = self.program.blended.len() as u16 - 1;
                self.push(Op::Blended(index), false)
            }
            Node::FindTopSurface {
                density,
                upper_bound,
                lower_bound,
                cell_height,
            } => {
                let (density, upper) = (self.compile(density)?, self.compile(upper_bound)?);
                let op = Op::TopSurface {
                    density,
                    upper,
                    lower: *lower_bound,
                    cell: *cell_height,
                };
                self.push(op, true)
            }
            _ => return Err("a function the Overworld does not use".to_owned()),
        })
    }

    fn constant(&mut self, density: &Density) -> Result<Option<f32>, String> {
        let id = self.compile(density)?;
        Ok(match self.program.ops[usize::from(id)] {
            Op::Constant(value) => Some(value),
            _ => None,
        })
    }

    fn curve(&mut self, spline: &Spline, flat: &mut bool) -> Result<Curve, String> {
        Ok(match spline {
            Spline::Constant(value) => Curve::Constant(*value),
            Spline::Multipoint {
                coordinate,
                locations,
                derivatives,
                values,
            } => {
                let coordinate = self.compile(coordinate)?;
                *flat &= self.flat(coordinate);
                Curve::Points {
                    coordinate,
                    locations: locations.to_vec(),
                    derivatives: derivatives.to_vec(),
                    values: values
                        .iter()
                        .map(|v| self.curve(v, flat))
                        .collect::<Result<_, _>>()?,
                }
            }
        })
    }

    /// Marks the flat operations `id` needs as worth keeping.
    fn keep(&mut self, id: Id) {
        let index = usize::from(id);
        if self.program.flat[index] {
            if !matches!(self.program.ops[index], Op::Constant(_))
                && !self.program.kept.contains(&id)
            {
                self.program.kept.push(id);
            }
            return;
        }
        for input in self.program.inputs(id) {
            self.keep(input);
        }
    }

    pub fn finish(self) -> Result<Program, String> {
        if self.program.ops.len() > usize::from(Id::MAX) {
            return Err("too many operations".to_owned());
        }
        Ok(self.program)
    }
}

impl Curve {
    fn inputs(&self, out: &mut Vec<Id>) {
        if let Self::Points {
            coordinate, values, ..
        } = self
        {
            out.push(*coordinate);
            for value in values {
                value.inputs(out);
            }
        }
    }

    fn sample(&self, value_of: &mut impl FnMut(Id) -> f32) -> f32 {
        let (coordinate, locations, derivatives, values) = match self {
            Self::Constant(value) => return *value,
            Self::Points {
                coordinate,
                locations,
                derivatives,
                values,
            } => (value_of(*coordinate), locations, derivatives, values),
        };
        let after = locations.partition_point(|location| *location <= coordinate);
        let last = locations.len() - 1;
        let edge = |index: usize, value: f32| {
            let derivative = derivatives[index];
            if derivative == 0.0 {
                value
            } else {
                value + derivative * (coordinate - locations[index])
            }
        };
        if after == 0 {
            return edge(0, values[0].sample(value_of));
        }
        if after > last {
            return edge(last, values[last].sample(value_of));
        }
        let (from, to) = (after - 1, after);
        let width = locations[to] - locations[from];
        let t = (coordinate - locations[from]) / width;
        let (a, b) = (values[from].sample(value_of), values[to].sample(value_of));
        let rise = b - a;
        let first = derivatives[from] * width - rise;
        let second = -derivatives[to] * width + rise;
        a + t * rise + t * (1.0 - t) * (first + t * (second - first))
    }
}

impl Program {
    /// The operations `id` reads directly.
    fn inputs(&self, id: Id) -> Vec<Id> {
        match &self.ops[usize::from(id)] {
            Op::Constant(_) | Op::Shift { .. } | Op::Ramp { .. } | Op::Blended(_) => Vec::new(),
            Op::Noise {
                shift_x, shift_z, ..
            } => shift_x.iter().chain(shift_z).copied().collect(),
            Op::Unary(_, input) | Op::Clamp { input, .. } | Op::Interpolated { input, .. } => {
                vec![*input]
            }
            Op::Binary(_, left, right) => vec![*left, *right],
            Op::Lerp {
                alpha,
                first,
                second,
            } => vec![*alpha, *first, *second],
            Op::Choose {
                input,
                inside,
                outside,
                ..
            } => vec![*input, *inside, *outside],
            Op::Select { input, options, .. } => {
                let mut inputs = vec![*input];
                inputs.extend(options);
                inputs
            }
            Op::Curve(curve) => {
                let mut inputs = Vec::new();
                curve.inputs(&mut inputs);
                inputs
            }
            Op::TopSurface { density, upper, .. } => vec![*density, *upper],
        }
    }

    pub fn is_flat(&self, id: Id) -> bool {
        self.flat[usize::from(id)]
    }
}

/// Evaluates a [`Program`] over one column at a time.
pub struct Column<'a> {
    program: &'a Program,
    x: i32,
    z: i32,
    rows: Rows,
    /// Values of flat operations, valid when `flat_age` equals `age`.
    flat: Vec<f32>,
    flat_age: Vec<u32>,
    /// Values per operation and row with the range that is filled.
    values: Vec<Vec<f32>>,
    filled: Vec<(u32, u16, u16)>,
    age: u32,
    /// Rows from here up are known to lie in open air, where only the sign
    /// of a formula matters.
    pub sky: usize,
    /// First row whose value was cut short because only its sign matters.
    pub signs_from: usize,
}

impl<'a> Column<'a> {
    pub fn new(program: &'a Program) -> Self {
        let count = program.ops.len();
        Self {
            program,
            x: 0,
            z: 0,
            rows: Rows {
                start: 0.0,
                step: 1.0,
            },
            flat: vec![0.0; count],
            flat_age: vec![0; count],
            values: vec![Vec::new(); count],
            filled: vec![(0, 0, 0); count],
            age: 0,
            sky: usize::MAX,
            signs_from: usize::MAX,
        }
    }

    /// Moves to another column; `rows` gives its sample heights.
    pub fn move_to(&mut self, x: i32, z: i32, rows: Rows) {
        (self.x, self.z, self.rows) = (x, z, rows);
        self.sky = usize::MAX;
        self.signs_from = usize::MAX;
        self.age = self.age.wrapping_add(1);
        if self.age == 0 {
            self.flat_age.fill(0);
            self.filled.fill((0, 0, 0));
            self.age = 1;
        }
    }

    /// Supplies a flat value worked out earlier.
    #[inline]
    pub fn preset(&mut self, id: Id, value: f32) {
        self.flat[usize::from(id)] = value;
        self.flat_age[usize::from(id)] = self.age;
    }

    /// The value of a flat operation in this column.
    pub fn flat(&mut self, id: Id) -> f32 {
        let index = usize::from(id);
        if self.flat_age[index] == self.age {
            return self.flat[index];
        }
        let program = self.program;
        let (x, z) = (f64::from(self.x), f64::from(self.z));
        let value = match &program.ops[index] {
            Op::Constant(value) => *value,
            Op::Noise {
                noise,
                xz,
                shift_x,
                shift_z,
                ..
            } => {
                let shift_x = shift_x.map_or(0.0, |id| f64::from(self.flat(id)));
                let shift_z = shift_z.map_or(0.0, |id| f64::from(self.flat(id)));
                program.noises[usize::from(*noise)].get(x * xz + shift_x, 0.0, z * xz + shift_z)
            }
            Op::Shift { noise, swapped } => {
                // Offset noise is sampled per quarter block and scaled up.
                const SCALE: f64 = 0.25;
                let noise = &program.noises[usize::from(*noise)];
                let (x, z) = (x * SCALE, z * SCALE);
                let raw = if *swapped {
                    noise.get(z, x, 0.0)
                } else {
                    noise.get(x, 0.0, z)
                };
                raw * 4.0
            }
            Op::Unary(kind, input) => kind.apply(self.flat(*input)),
            Op::Binary(kind, left, right) => {
                let (left, right) = (self.flat(*left), self.flat(*right));
                binary(*kind, left, right)
            }
            Op::Clamp { input, min, max } => self.flat(*input).clamp(*min, *max),
            Op::Lerp {
                alpha,
                first,
                second,
            } => {
                let (alpha, first) = (self.flat(*alpha), self.flat(*first));
                first + alpha * (self.flat(*second) - first)
            }
            Op::Choose {
                input,
                min,
                max,
                inside,
                outside,
            } => {
                let value = self.flat(*input);
                self.flat(if value >= *min && value < *max {
                    *inside
                } else {
                    *outside
                })
            }
            Op::Select {
                input,
                thresholds,
                options,
            } => {
                let value = self.flat(*input);
                self.flat(options[select(thresholds, value)])
            }
            Op::Curve(curve) => curve.sample(&mut |id| self.flat(id)),
            Op::TopSurface {
                density,
                upper,
                lower,
                cell,
            } => {
                let upper = self.flat(*upper);
                self.top_surface(*density, upper, *lower, *cell)
            }
            // Not flat by construction.
            Op::Ramp { .. } | Op::Interpolated { .. } | Op::Blended(_) => 0.0,
        };
        self.flat[index] = value;
        self.flat_age[index] = self.age;
        value
    }

    fn top_surface(&mut self, density: Id, upper: f32, lower: i32, cell: i32) -> f32 {
        let mut y = (upper / cell as f32).floor() as i32 * cell;
        while y > lower {
            if self.at(density, y) > 0.0 {
                return y as f32;
            }
            y -= cell;
        }
        lower as f32
    }

    /// One value at block height `y`, not limited to the column's rows.
    pub fn at(&mut self, id: Id, y: i32) -> f32 {
        if self.program.is_flat(id) {
            return self.flat(id);
        }
        let program = self.program;
        match &program.ops[usize::from(id)] {
            Op::Noise {
                noise,
                xz,
                y: scale,
                shift_x,
                shift_z,
            } => {
                let shift_x = shift_x.map_or(0.0, |id| f64::from(self.flat(id)));
                let shift_z = shift_z.map_or(0.0, |id| f64::from(self.flat(id)));
                program.noises[usize::from(*noise)].get(
                    f64::from(self.x) * xz + shift_x,
                    f64::from(y) * scale,
                    f64::from(self.z) * xz + shift_z,
                )
            }
            Op::Ramp {
                from,
                to,
                start,
                slope,
            } => start + (y.clamp(*from, *to) - from) as f32 * slope,
            Op::Unary(kind, input) => kind.apply(self.at(*input, y)),
            Op::Binary(kind, left, right) => {
                let (left, right) = (self.at(*left, y), self.at(*right, y));
                binary(*kind, left, right)
            }
            Op::Clamp { input, min, max } => self.at(*input, y).clamp(*min, *max),
            Op::Lerp {
                alpha,
                first,
                second,
            } => {
                let alpha = self.at(*alpha, y);
                if alpha == 0.0 {
                    self.at(*first, y)
                } else if alpha == 1.0 {
                    self.at(*second, y)
                } else {
                    let first = self.at(*first, y);
                    first + alpha * (self.at(*second, y) - first)
                }
            }
            Op::Choose {
                input,
                min,
                max,
                inside,
                outside,
            } => {
                let value = self.at(*input, y);
                self.at(
                    if value >= *min && value < *max {
                        *inside
                    } else {
                        *outside
                    },
                    y,
                )
            }
            Op::Select {
                input,
                thresholds,
                options,
            } => {
                let value = self.at(*input, y);
                self.at(options[select(thresholds, value)], y)
            }
            Op::Curve(curve) => curve.sample(&mut |id| self.at(id, y)),
            Op::Blended(index) => {
                let mut out = [0.0];
                let rows = Rows {
                    start: f64::from(y),
                    step: 1.0,
                };
                let (x, z) = (f64::from(self.x), f64::from(self.z));
                program.blended[usize::from(*index)].column(x, rows, z, &mut out);
                out[0]
            }
            Op::Interpolated { input, .. } => self.at(*input, y),
            Op::Constant(_) | Op::Shift { .. } | Op::TopSurface { .. } => self.flat(id),
        }
    }

    /// The values of an operation over `range` of the column's rows. Values
    /// outside the range are unspecified.
    pub fn rows(&mut self, id: Id, range: Range<usize>) -> &[f32] {
        self.fill(id, range);
        &self.values[usize::from(id)]
    }

    fn fill(&mut self, id: Id, mut range: Range<usize>) {
        let index = usize::from(id);
        if range.is_empty() {
            return;
        }
        let (age, start, end) = self.filled[index];
        if age == self.age {
            let (start, end) = (usize::from(start), usize::from(end));
            if start <= range.start && range.end <= end {
                return;
            }
            range = start.min(range.start)..end.max(range.end);
        }
        // Taken out while its inputs are filled; an operation never reads
        // itself.
        let mut out = std::mem::take(&mut self.values[index]);
        if out.is_empty() {
            out = vec![0.0; MAX_COLUMN];
        }
        self.compute(id, range.clone(), &mut out);
        self.values[index] = out;
        self.filled[index] = (self.age, range.start as u16, range.end as u16);
    }

    fn compute(&mut self, id: Id, range: Range<usize>, out: &mut [f32]) {
        if self.program.is_flat(id) {
            let value = self.flat(id);
            out[range].fill(value);
            return;
        }
        let program = self.program;
        let rows = Rows {
            start: self.rows.start + range.start as f64 * self.rows.step,
            step: self.rows.step,
        };
        let (x, z) = (f64::from(self.x), f64::from(self.z));
        match &program.ops[usize::from(id)] {
            Op::Noise {
                noise,
                xz,
                y,
                shift_x,
                shift_z,
            } => {
                let shift_x = shift_x.map_or(0.0, |id| f64::from(self.flat(id)));
                let shift_z = shift_z.map_or(0.0, |id| f64::from(self.flat(id)));
                let rows = Rows {
                    start: rows.start * y,
                    step: rows.step * y,
                };
                program.noises[usize::from(*noise)].column(
                    x * xz + shift_x,
                    rows,
                    z * xz + shift_z,
                    &mut out[range],
                );
            }
            Op::Blended(index) => {
                program.blended[usize::from(*index)].column(x, rows, z, &mut out[range]);
            }
            Op::Ramp {
                from,
                to,
                start,
                slope,
            } => {
                for (i, out) in out[range].iter_mut().enumerate() {
                    let y = (rows.start + i as f64 * rows.step) as i32;
                    *out = start + (y.clamp(*from, *to) - from) as f32 * slope;
                }
            }
            Op::Unary(kind, input) => {
                self.fill(*input, range.clone());
                let input = &self.values[usize::from(*input)][range.clone()];
                unary(*kind, input, &mut out[range]);
            }
            Op::Binary(kind, left, right) => self.compute_binary(*kind, *left, *right, range, out),
            Op::Clamp { input, min, max } => {
                self.fill(*input, range.clone());
                let input = &self.values[usize::from(*input)][range.clone()];
                for (out, value) in out[range].iter_mut().zip(input) {
                    *out = value.clamp(*min, *max);
                }
            }
            Op::Lerp {
                alpha,
                first,
                second,
            } => {
                self.fill(*alpha, range.clone());
                let alphas = &self.values[usize::from(*alpha)];
                let wanted = |skip: f32| hull(range.clone(), |i| alphas[i] != skip);
                let (from_first, from_second) = (wanted(1.0), wanted(0.0));
                self.fill(*first, from_first);
                self.fill(*second, from_second);
                let [alpha, first, second] =
                    [alpha, first, second].map(|id| &self.values[usize::from(*id)]);
                for i in range {
                    let alpha = alpha[i];
                    out[i] = if alpha == 0.0 {
                        first.get(i).copied().unwrap_or_default()
                    } else if alpha == 1.0 {
                        second.get(i).copied().unwrap_or_default()
                    } else {
                        first[i] + alpha * (second[i] - first[i])
                    };
                }
            }
            Op::Choose {
                input,
                min,
                max,
                inside,
                outside,
            } => {
                self.fill(*input, range.clone());
                let values = &self.values[usize::from(*input)];
                let within = |i: usize| values[i] >= *min && values[i] < *max;
                let inside_rows = hull(range.clone(), within);
                let outside_rows = hull(range.clone(), |i| !within(i));
                self.fill(*inside, inside_rows.clone());
                self.fill(*outside, outside_rows.clone());
                let values = &self.values[usize::from(*input)];
                if outside_rows.is_empty() {
                    out[range.clone()].copy_from_slice(&self.values[usize::from(*inside)][range]);
                } else if inside_rows.is_empty() {
                    out[range.clone()].copy_from_slice(&self.values[usize::from(*outside)][range]);
                } else {
                    let (inside, outside) = (
                        &self.values[usize::from(*inside)],
                        &self.values[usize::from(*outside)],
                    );
                    for i in range {
                        let within = values[i] >= *min && values[i] < *max;
                        out[i] = if within { inside[i] } else { outside[i] };
                    }
                }
            }
            Op::Select {
                input,
                thresholds,
                options,
            } => {
                self.fill(*input, range.clone());
                let mut values = [0.0f32; MAX_COLUMN];
                values[range.clone()]
                    .copy_from_slice(&self.values[usize::from(*input)][range.clone()]);
                for (option, id) in options.iter().enumerate() {
                    let wanted = hull(range.clone(), |i| select(thresholds, values[i]) == option);
                    if wanted.is_empty() {
                        continue;
                    }
                    self.fill(*id, wanted.clone());
                    let source = &self.values[usize::from(*id)];
                    for i in wanted {
                        if select(thresholds, values[i]) == option {
                            out[i] = source[i];
                        }
                    }
                }
            }
            Op::Curve(_)
            | Op::Interpolated { .. }
            | Op::TopSurface { .. }
            | Op::Constant(_)
            | Op::Shift { .. } => {
                for i in range {
                    out[i] = self.at(id, (self.rows.start + i as f64 * self.rows.step) as i32);
                }
            }
        }
    }

    fn compute_binary(
        &mut self,
        kind: BinaryKind,
        left: Id,
        right: Id,
        range: Range<usize>,
        out: &mut [f32],
    ) {
        self.fill(left, range.clone());
        let mut needed = range.clone();
        if self.sky < range.end {
            // In open air only the sign matters: the minimum of a negative
            // value and anything is negative, and so is a value lower than
            // the base noise can ever make up for.
            let program = self.program;
            let enough = match (kind, &program.ops[usize::from(right)]) {
                (BinaryKind::Min, _) => Some(0.0),
                (BinaryKind::Add, Op::Blended(noise)) => {
                    Some(-program.blended[usize::from(*noise)].bound())
                }
                _ => None,
            };
            if let Some(enough) = enough {
                let (sky, values) = (self.sky, &self.values[usize::from(left)]);
                needed = hull(range.clone(), |i| i < sky || values[i] >= enough);
                if needed != range {
                    out[range.clone()].copy_from_slice(&values[range.clone()]);
                    self.signs_from = self.signs_from.min(sky);
                }
            }
        }
        self.fill(right, needed.clone());
        let left = &self.values[usize::from(left)][needed.clone()];
        let right = &self.values[usize::from(right)][needed.clone()];
        let out = &mut out[needed];
        // One loop per kind, so each is vectorised on its own.
        match kind {
            BinaryKind::Add => zip(out, left, right, |a, b| a + b),
            BinaryKind::Sub => zip(out, left, right, |a, b| a - b),
            BinaryKind::Mul => zip(out, left, right, |a, b| a * b),
            BinaryKind::Div => zip(out, left, right, |a, b| if a == 0.0 { 0.0 } else { a / b }),
            BinaryKind::Min => zip(out, left, right, |a, b| if a < b { a } else { b }),
            BinaryKind::Max => zip(out, left, right, |a, b| if a > b { a } else { b }),
        }
    }
}

#[inline(always)]
fn zip(out: &mut [f32], left: &[f32], right: &[f32], f: impl Fn(f32, f32) -> f32) {
    for ((out, a), b) in out.iter_mut().zip(left).zip(right) {
        *out = f(*a, *b);
    }
}

#[inline(always)]
fn each(out: &mut [f32], input: &[f32], f: impl Fn(f32) -> f32) {
    for (out, value) in out.iter_mut().zip(input) {
        *out = f(*value);
    }
}

fn unary(kind: UnaryKind, input: &[f32], out: &mut [f32]) {
    match kind {
        UnaryKind::Abs => each(out, input, f32::abs),
        UnaryKind::Square => each(out, input, |v| v * v),
        UnaryKind::Cube => each(out, input, |v| v * v * v),
        UnaryKind::HalfNegative => each(out, input, |v| if v > 0.0 { v } else { v * 0.5 }),
        UnaryKind::QuarterNegative => each(out, input, |v| if v > 0.0 { v } else { v * 0.25 }),
        UnaryKind::Negate => each(out, input, |v| -v),
        other => each(out, input, |v| other.apply(v)),
    }
}

fn binary(kind: BinaryKind, left: f32, right: f32) -> f32 {
    match kind {
        BinaryKind::Add => left + right,
        BinaryKind::Sub => left - right,
        BinaryKind::Mul => left * right,
        BinaryKind::Div if left == 0.0 => 0.0,
        BinaryKind::Div => left / right,
        BinaryKind::Min => left.min(right),
        BinaryKind::Max => left.max(right),
    }
}

fn select(thresholds: &[f32], value: f32) -> usize {
    thresholds
        .iter()
        .position(|t| value < *t)
        .unwrap_or(thresholds.len())
}

/// The smallest range holding every index of `range` that is `wanted`.
fn hull(range: Range<usize>, wanted: impl Fn(usize) -> bool) -> Range<usize> {
    let Some(start) = range.clone().find(|i| wanted(*i)) else {
        return range.start..range.start;
    };
    let end = range
        .rev()
        .find(|i| wanted(*i))
        .map_or(start, |last| last + 1);
    start..end
}

#[cfg(test)]
mod tests;
