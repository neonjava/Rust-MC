//! How an arrow flies.
//!
//! Why: clients draw the flight themselves from the first speed they are told, so
//! the server has to come to the same place.
//! Done: gravity, the drag of air and water, where the tip stops in a block, how
//! far beside a body it still hits, and which way it points.
//!
//! Sources: arrows followed tick by tick on the official Java 26.3 server
//! (docs/provenance/bows.md).

use crate::server::game::explosion::shapes::line_enters;
use crate::server::game::movement::room::Room;

type Vector = [f64; 3];

/// What an arrow loses of its height each tick.
const GRAVITY: f64 = 0.05;
/// What it keeps of its speed each tick. The official server counts these in
/// numbers of half the length, and so does the client.
const IN_AIR: f32 = 0.99;
const IN_WATER: f32 = 0.6;
/// How much of its speed is left when it bounces off, the other way.
const BOUNCE: f64 = -0.1;
/// How far from the side of the block it stays.
const TIP: f64 = 0.05;
/// It hits bodies this far beside its way: more each tick after the second, up
/// to the most.
const WIDER_EACH_TICK: f64 = 0.05;
const NARROW_TICKS: u32 = 2;
const WIDEST: f64 = 0.3;

/// Its speed after a tick.
pub(super) fn slowed(velocity: Vector, in_water: bool) -> Vector {
    let kept = f64::from(if in_water { IN_WATER } else { IN_AIR });
    let [x, y, z] = velocity.map(|part| part * kept);
    [x, y - GRAVITY, z]
}

/// Its speed after it hit something it cannot hurt.
pub(super) fn bounced(velocity: Vector) -> Vector {
    velocity.map(|part| part * BOUNCE)
}

pub(in crate::server::game) fn point_on(start: Vector, end: Vector, behind: f64) -> Vector {
    std::array::from_fn(|axis| start[axis] + (end[axis] - start[axis]) * behind)
}

/// Where it stays when it hits a block at `point`.
pub(super) fn stuck_at(point: Vector, velocity: Vector) -> Vector {
    std::array::from_fn(|axis| {
        let back = if velocity[axis] == 0.0 {
            0.0
        } else {
            TIP.copysign(velocity[axis])
        };
        point[axis] - back
    })
}

/// How far beside its way something hits that flies for the `tick`th tick.
pub(in crate::server::game) fn wider_by(tick: u32) -> f64 {
    (f64::from(tick.saturating_sub(NARROW_TICKS)) * WIDER_EACH_TICK).min(WIDEST)
}

/// How much of its way in the `tick`th tick is behind when it hits `body`, from
/// 0 to 1. One that is there already, as it just bounced off, does not hit again.
pub(in crate::server::game) fn hits(
    body: &Room,
    start: Vector,
    end: Vector,
    tick: u32,
) -> Option<f64> {
    let wider = wider_by(tick);
    let from = body.from.map(|part| part - wider);
    let to = body.to.map(|part| part + wider);
    if (0..3).all(|axis| (from[axis]..=to[axis]).contains(&start[axis])) {
        return None;
    }
    // It touches the body itself, if it does not only pass near it.
    line_enters((body.from, body.to), start, end).or_else(|| line_enters((from, to), start, end))
}

/// Yaw and pitch of something that flies along `velocity`.
pub(in crate::server::game) fn angles([x, y, z]: Vector) -> (f32, f32) {
    let yaw = x.atan2(z).to_degrees() as f32;
    let pitch = y.atan2(x.hypot(z)).to_degrees() as f32;
    (yaw, pitch)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_near(a: Vector, b: Vector) -> bool {
        (0..3).all(|axis| (a[axis] - b[axis]).abs() < 1.0e-9)
    }

    #[test]
    fn an_arrow_flies_as_on_the_official_server() {
        let (mut place, mut speed) = ([-29.5, -52.0, 12.5], [0.3, 0.5, 0.7]);
        for _ in 0..6 {
            place = point_on(place, std::array::from_fn(|a| place[a] + speed[a]), 1.0);
            speed = slowed(speed, false);
        }
        let there = [-27.744404440246257, -49.81408211030498, 16.596389639425396];
        assert!(is_near(place, there), "{place:?}");
        let kept = [0.2824440611451265, 0.1781408419495873, 0.6590361426719619];
        assert!(is_near(speed, kept), "{speed:?}");
        let slower = slowed(
            [0.14256001270294225, -0.16928000897407552, 0.570240050811769],
            true,
        );
        let official = [
            0.08553601102066091,
            -0.15156800942039522,
            0.34214404408264365,
        ];
        assert!(is_near(slower, official), "{slower:?}");
    }

    #[test]
    fn the_tip_stays_just_outside_the_block() {
        let start = [-28.703999996185303, -54.85099999904632, 15.684000015258789];
        let speed = [
            0.39204000755310064,
            -0.001489998588561997,
            1.5681600302124026,
        ];
        let end = std::array::from_fn(|axis| start[axis] + speed[axis]);
        let wall = ([-30.0, -60.0, 16.0], [-20.0, -50.0, 17.0]);
        let behind = line_enters(wall, start, end).expect("it hits the wall");
        let there = stuck_at(point_on(start, end, behind), speed);
        let official = [-28.675000000745058, -54.80130024797106, 15.949999999254942];
        assert!(
            (0..3).all(|axis| (there[axis] - official[axis]).abs() < 1.0e-6),
            "{there:?}"
        );
    }

    #[test]
    fn an_arrow_that_bounced_off_flies_away() {
        let cow = Room::of_body([0.0, 0.0, 5.0], 0.45, 1.4);
        let (start, speed) = ([0.0, 0.7, 2.0], [0.0, 0.0, 3.0]);
        let end = [0.0, 0.7, 5.0];
        let behind = hits(&cow, start, end, 9).expect("it hits the cow");
        let at = point_on(start, end, behind);
        assert!((at[2] - 4.55).abs() < 1.0e-9, "{at:?}");
        let back = slowed(bounced(speed), false);
        let next = std::array::from_fn(|axis| at[axis] + back[axis]);
        assert!(next[2] < at[2]);
        assert_eq!(hits(&cow, at, next, 10), None);
    }

    #[test]
    fn it_hits_wider_the_longer_it_flies() {
        let cow = Room::of_body([0.0, 0.0, 5.0], 0.45, 1.4);
        // How far beside the cow it still hits, as measured.
        for (tick, edge) in [
            (1, 0.45),
            (2, 0.45),
            (3, 0.5),
            (5, 0.6),
            (7, 0.7),
            (9, 0.75),
        ] {
            let passes = |x: f64| hits(&cow, [x, 0.7, 4.0], [x, 0.7, 5.0], tick).is_some();
            assert!(passes(edge - 0.001) && !passes(edge + 0.001), "{tick}");
        }
    }
}
