//! Creepers that keep away from cats and ocelots, skeletons from wolves, and spiders from
//! armadillos.
//!
//! Why: a cat beside a player is a guard: a creeper that comes for the player turns
//! round before it is near enough to hiss. A wolf keeps the archers busy.
//! Done: running from the nearest of them, faster when it is close.
//!
//! Sources: creepers beside a cat, and on their way to a player with one, skeletons
//! beside a wolf and spiders beside an armadillo on the official 26.3 server
//! (docs/provenance/cats.md, docs/provenance/wolves.md, docs/provenance/armadillos.md).

use super::kinds::Family;
use super::{Monster, REACHED};
use crate::server::game::Game;
use crate::server::game::mobs::{CLOSE, Feared, away_from, speed};

/// From how far a monster sees whom it fears: to the sides, and up and down.
const WARY: [f64; 2] = [6.0, 3.0];
/// The speed attributes, and how much faster they run from somebody who is close.
const ATTRIBUTE: f64 = 0.25;
const SPIDER_ATTRIBUTE: f64 = 0.3;
const HURRY: f64 = 1.2;

impl Monster {
    /// Lets a creeper that lost its target stop to hiss.
    pub(super) fn calm_down(&mut self) {
        if self.is_lit {
            return;
        }
        if self.swelling {
            self.swelling = false;
            self.swell_changed = true;
            self.meta_dirty = true;
        }
        self.fuse_ticks = self.fuse_ticks.saturating_sub(1);
    }
}

impl Game {
    /// Where a creeper runs from one of the `cats`, a skeleton from one of the `wolves`,
    /// or a spider from one of the `armadillos`, and how fast. It goes on until it is
    /// there.
    pub(super) fn flee_from(
        &mut self,
        mob: &mut Monster,
        [cats, wolves, armadillos]: [&Feared; 3],
    ) -> Option<([f64; 2], f64)> {
        let (feared, attribute) = match mob.kind.family() {
            Family::Creeper => (cats, ATTRIBUTE),
            Family::Skeleton => (wolves, ATTRIBUTE),
            Family::Spider => (armadillos, SPIDER_ATTRIBUTE),
            _ => return None,
        };
        let [x, _, z] = mob.position;
        let is_there = |place: [f64; 2]| (place[0] - x).hypot(place[1] - z) < REACHED;
        let near = feared.nearest(mob.position, [CLOSE, WARY[1]]);
        if mob.flees && mob.wander_target.is_none_or(is_there) {
            mob.flees = false;
        }
        if !mob.flees {
            let pet = near.filter(|pet| {
                let [dx, dz] = [pet[0] - x, pet[2] - z].map(f64::abs);
                dx <= WARY[0] && dz <= WARY[0]
            })?;
            mob.wander_target = Some(away_from(mob.position, pet, &mut self.random)?);
            mob.route = None;
            mob.flees = true;
        }
        let is_close = near.is_some_and(|pet| (pet[0] - x).hypot(pet[2] - z) < CLOSE);
        let factor = if is_close { HURRY } else { 1.0 };
        Some((mob.wander_target?, speed(attribute, factor)))
    }
}
