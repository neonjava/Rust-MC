//! What parts of a command mean: coordinates and target selectors.
//!
//! Why: these are the same in every command. How they are read is in
//! `server/game/commands/reading.rs`, what commands do with them in `command_run.rs`.
//! Done: `~` and `^` coordinates, `@a`, `@p`, `@r`, `@s` and names.
//! TODO: selector arguments such as `@a[distance=..5]`.
//!
//! Sources: minecraft.wiki `Coordinates` and `Target selectors`.

/// Ticks in a Minecraft day.
pub const TICKS_PER_DAY: u64 = 24_000;

/// One of the three numbers of a place, or an angle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Coordinate {
    Absolute(f64),
    /// `~`: from where the sender is.
    Relative(f64),
    /// `^`: along where the sender looks.
    Local(f64),
}

impl Coordinate {
    /// The number from `origin` on. `^` needs all three; see
    /// [`Coordinates3::resolve_with_rotation`].
    pub fn resolve(&self, origin: f64) -> f64 {
        match *self {
            Self::Absolute(at) => at,
            Self::Relative(offset) | Self::Local(offset) => origin + offset,
        }
    }

    pub fn is_local(&self) -> bool {
        matches!(self, Self::Local(_))
    }

    pub fn is_absolute(&self) -> bool {
        matches!(self, Self::Absolute(_))
    }
}

/// A place. Either all three are `^` or none.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coordinates3 {
    pub x: Coordinate,
    pub y: Coordinate,
    pub z: Coordinate,
}

impl Coordinates3 {
    /// The place for somebody at `origin` who looks along `yaw` and `pitch`, in degrees.
    pub fn resolve_with_rotation(&self, origin: [f64; 3], [yaw, pitch]: [f32; 2]) -> [f64; 3] {
        let [x, y, z] = origin;
        let (Coordinate::Local(left), Coordinate::Local(up), Coordinate::Local(ahead)) =
            (self.x, self.y, self.z)
        else {
            return [self.x.resolve(x), self.y.resolve(y), self.z.resolve(z)];
        };
        let (sin_yaw, cos_yaw) = f64::from(yaw).to_radians().sin_cos();
        let (sin_pitch, cos_pitch) = f64::from(pitch).to_radians().sin_cos();
        [
            x + left * cos_yaw - up * sin_pitch * sin_yaw - ahead * sin_yaw * cos_pitch,
            y + up * cos_pitch - ahead * sin_pitch,
            z + left * sin_yaw + up * sin_pitch * cos_yaw + ahead * cos_yaw * cos_pitch,
        ]
    }

    /// Whether it means the same place for everybody.
    pub fn is_absolute(&self) -> bool {
        [self.x, self.y, self.z].iter().all(Coordinate::is_absolute)
    }
}

/// Whom a command is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetSelector {
    /// `@a`
    AllPlayers,
    /// `@p`
    NearestPlayer,
    /// `@s`
    Self_,
    /// `@r`
    RandomPlayer,
    /// The player of this name.
    Named(String),
}

#[cfg(test)]
mod tests;
