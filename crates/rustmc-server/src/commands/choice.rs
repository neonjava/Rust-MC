//! Whom a selector with arguments, such as `@a[distance=..5]`, chooses among the players.
//!
//! Why: what the arguments mean is the same in every command, and can be tested without one.
//! Done: `name`, `distance`, `x` to `dz`, `level`, `gamemode`, both rotations, `sort` and
//! `limit`; `type`, `tag`, `team` and `predicate` as far as players without tags, teams and
//! predicates go.
//! TODO: mobs; scores, advancements, NBT and predicates.
//!
//! Sources: 200 lines typed on the official 26.3 server (docs/provenance/commands.md).

use crate::server::join::GameMode;

/// How wide and high a player is; the arguments `dx`, `dy` and `dz` look at the whole body.
const HALF_WIDTH: f64 = 0.3;
const HEIGHT: f64 = 1.8;

/// Numbers from one to another, both included; without one there is no end.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Span {
    pub low: Option<f64>,
    pub high: Option<f64>,
}

impl Span {
    fn holds(&self, number: f64) -> bool {
        self.low.is_none_or(|low| number >= low) && self.high.is_none_or(|high| number <= high)
    }

    /// For angles, which may go on over 180 degrees: `170..-170`.
    fn holds_angle(&self, angle: f32) -> bool {
        const FULL: f64 = 360.0;
        let angle = (f64::from(angle) + FULL / 2.0).rem_euclid(FULL) - FULL / 2.0;
        match (self.low, self.high) {
            (Some(low), Some(high)) if low > high => angle >= low || angle <= high,
            _ => self.holds(angle),
        }
    }
}

/// Who comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// Who joined first.
    Arbitrary,
    Nearest,
    Furthest,
    Random,
}

/// The arguments of a selector.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    /// `@s`: only the sender.
    pub is_self: bool,
    pub order: Order,
    pub limit: usize,
    /// `x`, `y` and `z`: another place than the sender's to look from.
    pub from: [Option<f64>; 3],
    /// `dx`, `dy` and `dz`: a box from there on.
    pub size: [Option<f64>; 3],
    pub distance: Option<Span>,
    pub level: Option<Span>,
    /// Which way they look: up and down, and around.
    pub pitch: Option<Span>,
    pub yaw: Option<Span>,
    /// Each with whether it is wanted or, after a `!`, not.
    pub names: Vec<(String, bool)>,
    pub modes: Vec<(GameMode, bool)>,
    /// Something is asked for that no player has, such as a tag.
    pub is_nobody: bool,
}

/// A player as a selector sees them.
#[derive(Debug, Clone, Copy)]
pub struct Candidate<'a> {
    pub name: &'a str,
    pub position: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub level: u32,
    pub mode: GameMode,
}

impl Choice {
    /// What `@` and this letter mean without arguments.
    pub fn of(letter: char) -> Self {
        let (order, limit) = match letter {
            'p' | 'n' => (Order::Nearest, 1),
            'r' => (Order::Random, 1),
            's' => (Order::Arbitrary, 1),
            _ => (Order::Arbitrary, usize::MAX),
        };
        Self {
            is_self: letter == 's',
            order,
            limit,
            from: [None; 3],
            size: [None; 3],
            distance: None,
            level: None,
            pitch: None,
            yaw: None,
            names: Vec::new(),
            modes: Vec::new(),
            is_nobody: false,
        }
    }

    /// Where it looks from, for a sender at `position`.
    pub fn origin(&self, position: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|axis| self.from[axis].unwrap_or(position[axis]))
    }

    /// Whether everything but order and limit fits a player.
    pub fn fits(&self, player: &Candidate<'_>, origin: [f64; 3]) -> bool {
        let in_span = |span: Option<Span>, number| span.is_none_or(|span| span.holds(number));
        let in_angles = |span: Option<Span>, angle| span.is_none_or(|span| span.holds_angle(angle));
        !self.is_nobody
            && self
                .names
                .iter()
                .all(|(name, is)| (name == player.name) == *is)
            && self
                .modes
                .iter()
                .all(|(mode, is)| (*mode == player.mode) == *is)
            && in_span(self.distance, distance(origin, player.position))
            && in_span(self.level, f64::from(player.level))
            && in_angles(self.pitch, player.pitch)
            && in_angles(self.yaw, player.yaw)
            && self.is_in_box(origin, player.position)
    }

    /// Whether any part of a body is in the box. The box is one block larger than its size,
    /// and a size that is not given is 0.
    fn is_in_box(&self, origin: [f64; 3], feet: [f64; 3]) -> bool {
        if self.size.iter().all(Option::is_none) {
            return true;
        }
        let body = [
            [-HALF_WIDTH, HALF_WIDTH],
            [0.0, HEIGHT],
            [-HALF_WIDTH, HALF_WIDTH],
        ];
        (0..3).all(|axis| {
            let size = self.size[axis].unwrap_or(0.0);
            let (low, high) = (
                origin[axis] + size.min(0.0),
                origin[axis] + size.max(0.0) + 1.0,
            );
            feet[axis] + body[axis][0] < high && feet[axis] + body[axis][1] > low
        })
    }
}

/// How far two places are from each other.
pub fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let squares = (0..3).map(|axis| (a[axis] - b[axis]).powi(2));
    squares.sum::<f64>().sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(position: [f64; 3]) -> Candidate<'static> {
        Candidate {
            name: "Steve",
            position,
            yaw: 0.0,
            pitch: 0.0,
            level: 3,
            mode: GameMode::Survival,
        }
    }

    #[test]
    fn a_box_holds_every_body_that_reaches_into_it() {
        // Where a player was and was not found by dx=0 on the official server.
        let mut choice = Choice::of('a');
        choice.size[0] = Some(0.0);
        let found = |choice: &Choice, position| choice.fits(&at(position), [0.0, -60.0, 0.0]);
        assert!(found(&choice, [1.29, -60.0, 0.5]));
        assert!(!found(&choice, [1.31, -60.0, 0.5]));
        assert!(!found(&choice, [0.5, -58.99, 0.5]));
        assert!(!found(&choice, [0.5, -61.81, 0.5]));
        choice.size[0] = Some(-2.0);
        assert!(found(&choice, [-1.5, -60.0, 0.5]) && found(&choice, [0.5, -60.0, 0.5]));
    }

    #[test]
    fn angles_go_on_over_the_end() {
        let over = Span {
            low: Some(170.0),
            high: Some(-170.0),
        };
        assert!(over.holds_angle(175.0) && over.holds_angle(-175.0) && over.holds_angle(180.0));
        assert!(!over.holds_angle(0.0));
        // Clients count on after a full turn.
        assert!(over.holds_angle(535.0));
    }

    #[test]
    fn names_modes_levels_and_distances_have_to_fit_all() {
        let origin = [0.0, -60.0, 0.0];
        let steve = at([3.0, -60.0, 4.0]);
        let fits = |change: &dyn Fn(&mut Choice)| {
            let mut choice = Choice::of('a');
            change(&mut choice);
            choice.fits(&steve, origin)
        };
        let five = Span {
            low: Some(5.0),
            high: Some(5.0),
        };
        assert!(fits(&|_| {}));
        assert!(fits(&|c| c.distance = Some(five)));
        assert!(!fits(&|c| c.level = Some(five)));
        assert!(fits(&|c| c.names = vec![("Steve".into(), true)]));
        assert!(!fits(&|c| c.names = vec![("steve".into(), true)]));
        assert!(!fits(
            &|c| c.names = vec![("Alex".into(), false), ("Steve".into(), false)]
        ));
        assert!(!fits(&|c| c.modes = vec![(GameMode::Survival, false)]));
        assert!(!fits(&|c| c.is_nobody = true));
    }
}
