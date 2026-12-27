//! When mobs call, how high, and when their feet are heard.
//!
//! Why: calls at even times and always at the same pitch sound like a machine,
//! and without steps players do not hear what comes up behind them.
//! Done: calls after a silence that get likelier with each tick, their pitch,
//! the higher one of young mobs, and a step for each stretch of way.
//! The steps of kinds that sound like the block below them: `block_sounds`.
//! TODO: nothing known.
//!
//! Sources: 429 calls and the steps of 144 mobs, and 32 young animals, on the
//! official 26.3 server (docs/provenance/mob-behaviour.md).

use crate::vanilla::random::RandomSource;

/// How loud a step is.
pub(in crate::server::game) const STEP_VOLUME: f32 = 0.15;
/// Blocks between two steps that are heard.
const STRIDE: f64 = 5.0 / 3.0;
/// How far a pitch is off at most.
const SPREAD: f32 = 0.2;
/// How much higher young mobs call.
const YOUNG: f32 = 0.5;
/// After its silence, a mob calls in one of so many ticks, times the ticks
/// that have passed since.
const LIKELY: u32 = 1_000;

/// The voice and the feet of a mob.
#[derive(Debug, Clone, Default)]
pub(in crate::server::game) struct Voice {
    /// Ticks for which it stays silent, and those it has been ready to call.
    silent: u32,
    ready: u32,
    /// Blocks since its last step.
    walked: f64,
}

impl Voice {
    /// One tick; whether it calls now. After that it is silent for `silence`
    /// ticks.
    pub fn calls(&mut self, silence: u32, random: &mut RandomSource) -> bool {
        if self.silent > 0 {
            self.silent -= 1;
            return false;
        }
        self.ready = self.ready.saturating_add(1);
        if random.next_int_bounded(LIKELY) >= self.ready {
            return false;
        }
        (self.silent, self.ready) = (silence, 0);
        true
    }

    /// It is silent for `silence` ticks from now on, since a blow took its breath away.
    pub fn hushes(&mut self, silence: u32) {
        (self.silent, self.ready) = (silence, 0);
    }

    /// Whether a step or a stroke is heard after a way of `by` blocks. The way through the air
    /// counts, but only one that is `heard`, on the ground or in water, sounds.
    pub fn steps(&mut self, by: f64, heard: bool) -> bool {
        self.walked += by;
        if self.walked < STRIDE || !heard {
            return false;
        }
        self.walked %= STRIDE;
        true
    }
}

/// How high a mob calls this time.
pub(in crate::server::game) fn pitch(young: bool, random: &mut RandomSource) -> f32 {
    let usual = if young { 1.0 + YOUNG } else { 1.0 };
    usual + (random.next_float() - random.next_float()) * SPREAD
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pauses_between_calls_are_as_measured() {
        let mut random = RandomSource::from_world_seed(11);
        for (silence, median) in [(120, 157), (80, 118)] {
            let mut voice = Voice::default();
            let mut pauses = Vec::new();
            let mut pause = 0;
            while pauses.len() < 2_000 {
                pause += 1;
                if voice.calls(silence, &mut random) {
                    pauses.push(std::mem::take(&mut pause));
                }
            }
            pauses.sort_unstable();
            pauses.retain(|pause| *pause > silence);
            assert!(pauses.len() >= 1_999, "only the first comes sooner");
            assert!(pauses[1_000].abs_diff(median) < 5, "{}", pauses[1_000]);
        }
    }

    #[test]
    fn a_blow_silences() {
        let mut random = RandomSource::from_world_seed(11);
        // One that would call in the next tick.
        let mut voice = Voice {
            ready: LIKELY,
            ..Voice::default()
        };
        voice.hushes(120);
        assert!((0..120).all(|_| !voice.calls(120, &mut random)));
        assert_eq!(voice.ready, 0, "and it is no likelier after that");
    }

    #[test]
    fn pitches_vary_and_the_young_call_higher() {
        let mut random = RandomSource::from_world_seed(11);
        for _ in 0..1_000 {
            assert!((0.8..=1.2).contains(&pitch(false, &mut random)));
            assert!((1.3..=1.7).contains(&pitch(true, &mut random)));
        }
    }

    #[test]
    fn a_walk_is_heard_every_few_ticks() {
        let mut voice = Voice::default();
        let heard = (0..1_000).filter(|_| voice.steps(0.0881, true)).count();
        assert_eq!(heard, 52, "once in 19 ticks");
        assert!((0..1_000).all(|_| !voice.steps(0.0, true)));
    }

    #[test]
    fn a_leap_ends_with_one_step() {
        let mut voice = Voice::default();
        assert!((0..10).all(|_| !voice.steps(0.4, false)));
        assert!(voice.steps(0.0, true));
        // Of the 4 blocks, 0.67 are left over.
        assert!(!voice.steps(0.9, true) && voice.steps(0.2, true));
    }
}
