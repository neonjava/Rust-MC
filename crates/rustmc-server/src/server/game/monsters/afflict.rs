//! What hits of some monsters do besides hurting.
//!
//! Why: hunger from husks and poison from cave spiders are what makes them worse
//! than their relatives.
//! Done: both effects, and how dangerous a place is, on which hunger depends.
//! TODO: the time players spent in a chunk (`InhabitedTime`), which RustMC does
//! not count, so places never get more dangerous by it.
//!
//! Sources: hits at three difficulties on the official Java 26.3 server
//! (docs/provenance/animals-and-monsters.md); minecraft.wiki `Difficulty`
//! (revision 3943436) and `Husk` (revision 3949627).

use super::super::TICKS_PER_DAY;
use super::super::combat::Difficulty;
use super::super::effects::{Effect, EffectKind};
use super::MonsterKind;

/// Ticks of hunger for each whole step of danger.
const HUNGER_TICKS: u32 = 140;
/// Days until a world begins to get more dangerous.
const EASY_DAYS: u64 = 3;
/// Ticks after them until it gets no worse.
const WORST_AFTER: f64 = 5_760_000.0;
/// How much age and the moon add at most.
const WORST: f64 = 0.25;
/// How full the moon is on each of its days.
const MOON: [f64; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];

/// How full the moon is, from 0 to 1.
pub(in crate::server::game) fn fullness_of_moon(day_time: u64) -> f64 {
    let phase = (day_time / TICKS_PER_DAY) % MOON.len() as u64;
    MOON[phase as usize]
}

/// How dangerous a world is after `day_time` ticks, from 0 to 6.75: the
/// regional difficulty of a place where no player has been for long.
pub(super) fn danger(difficulty: Difficulty, day_time: u64) -> f64 {
    let since = day_time.saturating_sub(EASY_DAYS * TICKS_PER_DAY);
    let age = (since as f64 / WORST_AFTER).min(WORST);
    let moon = (fullness_of_moon(day_time) * WORST).min(age);
    let step = f64::from(difficulty.id());
    let place = if difficulty == Difficulty::Easy {
        moon / 2.0
    } else {
        moon
    };
    step * (0.75 + age + place)
}

/// What a hit of `kind` gives a player.
pub(super) fn effect_of_hit(
    kind: MonsterKind,
    difficulty: Difficulty,
    day_time: u64,
) -> Option<(EffectKind, Effect)> {
    let (effect, ticks) = match kind {
        MonsterKind::Husk => {
            let steps = danger(difficulty, day_time) as u32;
            (EffectKind::Hunger, steps * HUNGER_TICKS)
        }
        MonsterKind::CaveSpider => {
            let ticks = match difficulty {
                Difficulty::Peaceful | Difficulty::Easy => 0,
                Difficulty::Normal => 140,
                Difficulty::Hard => 300,
            };
            (EffectKind::Poison, ticks)
        }
        _ => return None,
    };
    (ticks > 0).then(|| (effect, Effect::plain(ticks)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticks(kind: MonsterKind, difficulty: Difficulty, day_time: u64) -> Option<u32> {
        effect_of_hit(kind, difficulty, day_time)?.1.left
    }

    #[test]
    fn hits_last_as_long_as_on_the_official_server() {
        use Difficulty::{Easy, Hard, Normal};
        let husk = [Easy, Normal, Hard].map(|step| ticks(MonsterKind::Husk, step, 0));
        assert_eq!(husk, [None, Some(140), Some(280)]);
        let spider = [Easy, Normal, Hard].map(|step| ticks(MonsterKind::CaveSpider, step, 0));
        assert_eq!(spider, [None, Some(140), Some(300)]);
        assert_eq!(ticks(MonsterKind::Zombie, Hard, 0), None);
    }

    #[test]
    fn old_worlds_are_more_dangerous() {
        assert_eq!(danger(Difficulty::Normal, 3 * TICKS_PER_DAY), 1.5);
        // Day 64 has a full moon: the most without anybody living there.
        let old = 64 * TICKS_PER_DAY;
        assert_eq!(danger(Difficulty::Normal, old), 2.5);
        assert_eq!(danger(Difficulty::Hard, old), 3.75);
        assert_eq!(danger(Difficulty::Easy, old), 1.125);
        assert_eq!(danger(Difficulty::Peaceful, old), 0.0);
        assert_eq!(danger(Difficulty::Hard, old + 4 * TICKS_PER_DAY), 3.0);
        assert_eq!(ticks(MonsterKind::Husk, Difficulty::Hard, old), Some(420));
    }
}
