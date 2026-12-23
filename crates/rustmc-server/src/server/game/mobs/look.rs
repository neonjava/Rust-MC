//! Heads, which turn by themselves.
//!
//! Why: a mob whose head always points where its body does looks like a statue.
//! Done: looking at a player who is near, around while it stands, and ahead
//! while it walks; how fast a head turns and how far from the body.
//!
//! Sources: 144 mobs watched for 40 seconds on the official 26.3 server
//! (docs/provenance/mob-behaviour.md).

use super::steer::{turned, wrapped};
use crate::server::connection::ConnectionId;
use crate::vanilla::random::RandomSource;

/// Degrees a head turns in one tick.
const TURN: f32 = 10.0;
/// The same for one that watches its prey or its food.
const WATCHING_TURN: f32 = 30.0;
/// How far from the body the head of a walking mob points at most.
const WALKING_LIMIT: f32 = 75.0;
/// In one of how many ticks an idle mob wants to look at something.
const SELDOM: u32 = 50;

/// What a mob looks at.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(in crate::server::game) enum Gaze {
    #[default]
    Nothing,
    Player(ConnectionId),
    Place([f64; 3]),
    Direction(f32),
}

/// What an idle mob would like to look at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Wish {
    Player,
    Around,
}

/// The head of a mob.
#[derive(Debug, Clone, Default)]
pub(in crate::server::game) struct Look {
    /// Where it points to, in degrees as the body does.
    pub head: f32,
    gaze: Gaze,
    left: u32,
}

/// Whether an idle mob wants to look at something in this tick.
pub(super) fn wish(random: &mut RandomSource) -> Option<Wish> {
    match random.next_int_bounded(2 * SELDOM) {
        0 => Some(Wish::Player),
        1 => Some(Wish::Around),
        _ => None,
    }
}

/// How long it looks at a player.
pub(super) fn player_ticks(random: &mut RandomSource) -> u32 {
    40 + random.next_int_bounded(40)
}

/// How long it looks around.
pub(super) fn around_ticks(random: &mut RandomSource) -> u32 {
    20 + random.next_int_bounded(20)
}

/// Yaw and pitch from `eyes` to `place`.
pub(super) fn towards(eyes: [f64; 3], place: [f64; 3]) -> (f32, f32) {
    let [dx, dy, dz] = [0, 1, 2].map(|axis| place[axis] - eyes[axis]);
    let yaw = (-dx).atan2(dz).to_degrees() as f32;
    let pitch = (-dy).atan2(dx.hypot(dz)).to_degrees() as f32;
    (yaw, pitch)
}

impl Look {
    /// A head that points where the body does.
    pub fn along(yaw: f32) -> Self {
        Self {
            head: yaw,
            ..Self::default()
        }
    }

    pub(super) fn is_idle(&self) -> bool {
        self.left == 0
    }

    pub(super) fn gaze(&self) -> Gaze {
        self.gaze
    }

    /// Looks at something for some ticks.
    pub fn start(&mut self, gaze: Gaze, ticks: u32) {
        self.gaze = gaze;
        self.left = ticks;
    }

    /// Turns the head for one tick towards `at`, a yaw and a pitch. With nothing
    /// to look at it stays as it is, but goes back to the body of one that walks.
    pub(super) fn turn(&mut self, body: f32, pitch: &mut f32, at: Option<(f32, f32)>, walks: bool) {
        let near_body = |head: f32| {
            let off = wrapped(head - body).clamp(-WALKING_LIMIT, WALKING_LIMIT);
            if walks { wrapped(body + off) } else { head }
        };
        self.head = near_body(self.head);
        match at {
            Some((yaw, up)) => {
                let most = match self.gaze {
                    Gaze::Place(_) => WATCHING_TURN,
                    _ => TURN,
                };
                self.head = turned(self.head, yaw, most);
                *pitch = up;
            }
            None => {
                *pitch = 0.0;
                if walks {
                    self.head = turned(self.head, body, TURN);
                }
            }
        }
        self.head = near_body(self.head);
        self.left = self.left.saturating_sub(1);
        if self.left == 0 || at.is_none() {
            (self.gaze, self.left) = (Gaze::Nothing, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_head_turns_ten_degrees_a_tick_and_stays() {
        let mut look = Look::along(0.0);
        let mut pitch = 0.0;
        for expected in [10.0, 20.0, 25.0, 25.0] {
            look.turn(0.0, &mut pitch, Some((25.0, -6.0)), false);
            assert_eq!((look.head, pitch), (expected, -6.0));
        }
        look.turn(0.0, &mut pitch, None, false);
        assert_eq!((look.head, pitch), (25.0, 0.0), "it stays there");
    }

    #[test]
    fn a_walking_mob_looks_ahead_and_never_over_its_back() {
        let mut look = Look::along(170.0);
        let mut pitch = 0.0;
        look.turn(0.0, &mut pitch, None, true);
        assert_eq!(look.head, 65.0, "at once to the side, then ten degrees");
        for _ in 0..7 {
            look.turn(0.0, &mut pitch, None, true);
        }
        assert_eq!(look.head, 0.0);
        for _ in 0..20 {
            look.turn(0.0, &mut pitch, Some((-170.0, 0.0)), true);
        }
        assert_eq!(look.head, -75.0);
    }

    #[test]
    fn a_gaze_ends() {
        let mut look = Look::default();
        look.start(Gaze::Direction(5.0), 2);
        let mut pitch = 0.0;
        look.turn(0.0, &mut pitch, Some((5.0, 0.0)), false);
        assert!(!look.is_idle());
        look.turn(0.0, &mut pitch, Some((5.0, 0.0)), false);
        assert!(look.is_idle() && look.gaze() == Gaze::Nothing);
        // Someone who left is not looked at any more.
        look.start(Gaze::Direction(5.0), 50);
        look.turn(0.0, &mut pitch, None, false);
        assert!(look.is_idle());
    }

    #[test]
    fn the_way_to_a_place() {
        let (yaw, pitch) = towards([0.0, 1.0, 0.0], [-3.0, 1.0, 0.0]);
        assert_eq!((yaw, pitch.abs()), (90.0, 0.0));
        let (_, pitch) = towards([0.0; 3], [0.0, 1.0, 1.0]);
        assert_eq!(pitch, -45.0);
    }
}
