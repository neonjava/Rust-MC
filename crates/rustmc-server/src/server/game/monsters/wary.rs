//! Creepers that keep away from cats and ocelots.
//!
//! Why: a cat beside a player is a guard: a creeper that comes for the player turns
//! round before it is near enough to hiss.
//! Done: running from the nearest cat, faster when it is close.
//! TODO: skeletons that run from wolves, spiders that run from armadillos.
//!
//! Sources: creepers beside a cat, and on their way to a player with one, on the
//! official 26.3 server (docs/provenance/cats.md).

use super::kinds::Family;
use super::{Monster, REACHED};
use crate::server::game::Game;
use crate::server::game::mobs::{CLOSE, Feared, away_from, speed};

/// From how far a creeper sees a cat: to the sides, and up and down.
const WARY: [f64; 2] = [6.0, 3.0];
/// The speed attribute of a creeper, and how much faster it runs from a cat that is
/// close.
const ATTRIBUTE: f64 = 0.25;
const HURRY: f64 = 1.2;

impl Monster {
    /// Lets a creeper that lost its target stop to hiss.
    pub(super) fn calm_down(&mut self) {
        if self.swelling {
            self.swelling = false;
            self.swell_changed = true;
            self.meta_dirty = true;
        }
        self.fuse_ticks = self.fuse_ticks.saturating_sub(1);
    }
}

impl Game {
    /// Where a creeper runs from one of the `cats`, and how fast. It goes on until
    /// it is there.
    pub(super) fn flee_cats(
        &mut self,
        mob: &mut Monster,
        cats: &Feared,
    ) -> Option<([f64; 2], f64)> {
        if mob.kind.family() != Family::Creeper {
            return None;
        }
        let [x, _, z] = mob.position;
        let is_there = |place: [f64; 2]| (place[0] - x).hypot(place[1] - z) < REACHED;
        let near = cats.nearest(mob.position, [CLOSE, WARY[1]]);
        if mob.flees && mob.wander_target.is_none_or(is_there) {
            mob.flees = false;
        }
        if !mob.flees {
            let cat = near.filter(|cat| {
                let [dx, dz] = [cat[0] - x, cat[2] - z].map(f64::abs);
                dx <= WARY[0] && dz <= WARY[0]
            })?;
            mob.wander_target = Some(away_from(mob.position, cat, &mut self.random)?);
            mob.route = None;
            mob.flees = true;
        }
        let is_close = near.is_some_and(|cat| (cat[0] - x).hypot(cat[2] - z) < CLOSE);
        let factor = if is_close { HURRY } else { 1.0 };
        Some((mob.wander_target?, speed(ATTRIBUTE, factor)))
    }
}
