//! Heads, which turn by themselves.
//!
//! Why: a mob whose head always points where its body does looks like a statue.
//! Done: looking at a player who is near, around while it stands, and ahead
//! while it walks, by the habits of its kind; how fast a head turns and how far from
//! the body.
//! TODO: nothing known.
//!
//! Sources: 16 mobs of each kind watched for 45 seconds on the official 26.3 server
//! (docs/provenance/mob-behaviour.md).

use super::steer::{turned, wrapped};
use crate::server::connection::ConnectionId;
use crate::vanilla::random::RandomSource;

/// Degrees a head turns in one tick.
const TURN: f32 = 10.0;
/// The same for one that watches its prey.
const WATCHING_TURN: f32 = 30.0;
/// The same for most that watch food in somebody's hand.
const HUNGRY_TURN: f32 = 95.0;
/// How far from the body the head of a walking mob points at most.
pub(in crate::server::game) const WALKING_LIMIT: f32 = 75.0;
/// In one of how many ticks an idle mob wants to look at a player.
const SELDOM: u32 = 100;

/// How a kind looks around when nothing keeps its eyes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::server::game) enum Glances {
    Never,
    /// While it stands, in one of so many ticks, anywhere.
    Seldom(u32),
    /// Also while it walks, as far to one side as its neck goes.
    Aside,
}

/// Ticks from one glance aside to the next, and how long one is.
const ASIDE_EVERY: [u32; 2] = [150, 250];
const ASIDE_TICKS: [u32; 2] = [45, 90];

/// What a kind likes to look at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::server::game) struct Habits {
    /// How far away a player may be; 0 for a kind that looks at nobody.
    pub notices: f64,
    pub glances: Glances,
    /// How far from the body its head points at most while it walks, in degrees.
    pub neck: f32,
    /// Whether its head goes back to where its body points when it has looked at something.
    pub looks_ahead: bool,
}

/// What a mob looks at.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(in crate::server::game) enum Gaze {
    #[default]
    Nothing,
    Player(ConnectionId),
    Place([f64; 3]),
    /// The face of somebody with food in the hand; whether it is quick to turn there.
    Food([f64; 3], bool),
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
    /// Where it goes back to with nothing to look at: the body of one that walks or just
    /// stopped, and then wherever it looked last.
    rest: f32,
    gaze: Gaze,
    left: u32,
    /// Ticks until it glances aside again.
    aside_in: u32,
}

/// A number from the first to the last of `bounds`.
pub(in crate::server::game) fn between([least, most]: [u32; 2], random: &mut RandomSource) -> u32 {
    least + random.next_int_bounded(most - least + 1)
}

/// How long it looks at a player.
pub(super) fn player_ticks(random: &mut RandomSource) -> u32 {
    40 + random.next_int_bounded(40)
}

/// How long one that `glances` looks around.
pub(super) fn glance_ticks(glances: Glances, random: &mut RandomSource) -> u32 {
    match glances {
        Glances::Aside => between(ASIDE_TICKS, random),
        _ => 20 + random.next_int_bounded(20),
    }
}

/// Yaw and pitch from `eyes` to `place`.
pub(super) fn towards(eyes: [f64; 3], place: [f64; 3]) -> (f32, f32) {
    let [dx, dy, dz] = [0, 1, 2].map(|axis| place[axis] - eyes[axis]);
    let yaw = (-dx).atan2(dz).to_degrees() as f32;
    let pitch = (-dy).atan2(dx.hypot(dz)).to_degrees() as f32;
    (yaw, pitch)
}

impl Habits {
    /// Those of a mob that looks at nothing.
    pub const BLIND: Self = Self {
        notices: 0.0,
        glances: Glances::Never,
        neck: WALKING_LIMIT,
        looks_ahead: false,
    };
}

impl Look {
    /// A head that points where the body does.
    pub fn along(yaw: f32) -> Self {
        Self {
            head: yaw,
            rest: yaw,
            ..Self::default()
        }
    }

    /// Whether an idle mob wants to look at something in this tick.
    pub(super) fn wish(&mut self, habits: Habits, random: &mut RandomSource) -> Option<Wish> {
        if habits.glances == Glances::Aside {
            self.aside_in = self.aside_in.saturating_sub(1);
        }
        if !self.is_idle() {
            return None;
        }
        if habits.notices > 0.0 && random.next_int_bounded(SELDOM) == 0 {
            return Some(Wish::Player);
        }
        match habits.glances {
            Glances::Seldom(ticks) if random.next_int_bounded(ticks) == 0 => Some(Wish::Around),
            Glances::Aside if self.aside_in == 0 => {
                self.aside_in = between(ASIDE_EVERY, random);
                Some(Wish::Around)
            }
            _ => None,
        }
    }

    pub(super) fn is_idle(&self) -> bool {
        self.left == 0
    }

    /// Whether it looks at somebody because it wants to.
    pub fn is_at_player(&self) -> bool {
        matches!(self.gaze, Gaze::Player(_))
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
    /// to look at it goes to where it rests: ahead, or to where it looked last.
    pub(super) fn turn(&mut self, body: f32, pitch: &mut f32, at: Option<(f32, f32)>, ahead: bool) {
        match at {
            Some((yaw, up)) => {
                let most = match self.gaze {
                    Gaze::Place(_) => WATCHING_TURN,
                    Gaze::Food(_, true) => HUNGRY_TURN,
                    _ => TURN,
                };
                self.head = turned(self.head, yaw, most);
                self.rest = self.head;
                *pitch = up;
            }
            None => {
                *pitch = 0.0;
                if ahead {
                    self.rest = body;
                }
                self.head = turned(self.head, self.rest, TURN);
            }
        }
        self.left = self.left.saturating_sub(1);
        if self.left == 0 || at.is_none() {
            (self.gaze, self.left) = (Gaze::Nothing, 0);
        }
    }

    /// Takes the head of a mob that walks along with its body, no farther than `neck` from
    /// `body`, where that points now.
    pub fn keeps_near(&mut self, body: f32, neck: f32) {
        self.head = wrapped(body + wrapped(self.head - body).clamp(-neck, neck));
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
        let mut walks = |look: &mut Look, at| {
            look.turn(0.0, &mut pitch, at, true);
            look.keeps_near(0.0, WALKING_LIMIT);
            look.head
        };
        assert_eq!(walks(&mut look, None), 75.0, "at once to the side");
        assert_eq!(walks(&mut look, None), 65.0, "then ten degrees a tick");
        for _ in 0..7 {
            walks(&mut look, None);
        }
        assert_eq!(look.head, 0.0);
        for _ in 0..20 {
            walks(&mut look, Some((-170.0, 0.0)));
        }
        assert_eq!(look.head, -75.0);
        // Its body turns away, and takes the head along.
        look.keeps_near(120.0, WALKING_LIMIT);
        assert_eq!(look.head, -165.0);
    }

    #[test]
    fn a_head_turns_to_food_at_once_unless_the_mob_is_at_ease() {
        // Each stood with its back to a player with food in the hand.
        for (is_quick, expected) in [(true, [95.0, 170.0]), (false, [10.0, 20.0])] {
            let mut look = Look::along(0.0);
            for turned in expected {
                look.start(Gaze::Food([0.0; 3], is_quick), 1);
                look.turn(0.0, &mut 0.0, Some((170.0, 0.0)), false);
                assert_eq!(wrapped(look.head), turned);
            }
        }
    }

    #[test]
    fn who_stops_looks_ahead_and_who_looked_around_does_not() {
        let mut look = Look::along(0.0);
        let mut pitch = 0.0;
        look.turn(0.0, &mut pitch, Some((30.0, 0.0)), true);
        look.turn(40.0, &mut pitch, None, true);
        // Now it stands, and its head comes round to where it went.
        for _ in 0..5 {
            look.turn(40.0, &mut pitch, None, false);
        }
        assert_eq!(look.head, 40.0);
        for _ in 0..3 {
            look.turn(40.0, &mut pitch, Some((10.0, 0.0)), false);
        }
        for _ in 0..5 {
            look.turn(40.0, &mut pitch, None, false);
        }
        assert_eq!(look.head, 10.0, "it stays there");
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
