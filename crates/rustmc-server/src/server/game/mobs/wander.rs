//! Where idle and frightened mobs go.
//!
//! Why: mobs that all set off after the same time look like clockwork.
//! Done: when an idle mob sets off and how far; where one that flees runs.
//! TODO: mobs far from any player stay where they are on the official server.
//!
//! Sources: the pauses and walks of 80 mobs, and 24 animals that were hit, on
//! the official 26.3 server (docs/provenance/mob-behaviour.md).

use crate::vanilla::random::RandomSource;

/// In one of how many ticks a mob that stands sets off.
const SELDOM: u32 = 100;
/// How far it goes at most along each axis.
const FAR: f64 = 8.5;
/// The same for one that flees and changes its direction often.
const FLIGHT: f64 = 5.0;

/// The middle of a block no farther than `far` along each axis. Ways end in the
/// middle of blocks, so a mob does not turn once more at the end.
fn around([x, _, z]: [f64; 3], far: f64, random: &mut RandomSource) -> [f64; 2] {
    let mut near = |at: f64| (at + (random.next_double() * 2.0 - 1.0) * far).floor() + 0.5;
    [near(x), near(z)]
}

/// Where a mob that stands at `position` goes, if it sets off now.
pub(in crate::server::game) fn wander_off(
    position: [f64; 3],
    random: &mut RandomSource,
) -> Option<[f64; 2]> {
    (random.next_int_bounded(SELDOM) == 0).then(|| around(position, FAR, random))
}

/// Where a frightened mob at `position` runs next.
pub(in crate::server::game) fn flight_from(
    position: [f64; 3],
    random: &mut RandomSource,
) -> [f64; 2] {
    around(position, FLIGHT, random)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_and_walks_are_as_uneven_as_measured() {
        let mut random = RandomSource::from_world_seed(7);
        let (mut pauses, mut ways) = (Vec::new(), Vec::new());
        let mut pause = 0;
        while ways.len() < 2_000 {
            match wander_off([3.0, 0.0, -4.0], &mut random) {
                Some([x, z]) => {
                    ways.push((x - 3.0).hypot(z + 4.0));
                    pauses.push(std::mem::take(&mut pause));
                }
                None => pause += 1,
            }
        }
        pauses.sort_unstable();
        ways.sort_unstable_by(f64::total_cmp);
        assert!((55..=80).contains(&pauses[1_000]), "{}", pauses[1_000]);
        assert!((200..=260).contains(&pauses[1_800]), "{}", pauses[1_800]);
        assert!((6.0..7.2).contains(&ways[1_000]), "{}", ways[1_000]);
        let [x, z] = flight_from([0.0; 3], &mut random);
        assert!(x.abs() <= FLIGHT + 0.5 && z.abs() <= FLIGHT + 0.5);
    }
}
