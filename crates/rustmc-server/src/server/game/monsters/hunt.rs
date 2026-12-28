//! Monsters after a player: whom they notice, how they come near, and when they
//! can hit.
//!
//! Why: a monster that knows of a player at once, runs into them in a straight
//! line and stops there is no opponent.
//! Done: noticing a player in sight after a moment, reach measured between the
//! bodies, skeletons that circle, leaps of spiders, going for a mob that bit it,
//! endermen after endermites, and pushing on against a raised shield.
//! When it sets off after whom it noticed: `mobs::pursuit`.
//! Who hides from it: `notice`. It gives up a player it has not seen for a while.
//! TODO: nothing known.
//!
//! Sources: ten hunts of each kind on the official 26.3 server
//! (docs/provenance/mob-behaviour.md).

use super::kinds::Family;
use super::{MELEE_COOLDOWN_TICKS, MeleeHit, Monster, MonsterKind, PROVOKED_TICKS};
use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::server::game::hunger::Difficulty;
use crate::server::game::mobs::{Foe, LEAP_UP, Manner, leap_towards, speed};
use crate::server::game::reach::EYE_HEIGHT;
use crate::vanilla::random::RandomSource;

/// In one of how many ticks a monster notices a player in sight.
const NOTICE_SELDOM: u32 = 10;
/// Ticks after which it gives up a player whom it does not see.
const FORGETS_AFTER: u32 = 60;
/// Ticks before a new slime notices anybody.
const FIRST_LOOK: u32 = 22;
/// Ticks from when a zombie sets off until it raises its arms, and before its next bite
/// at most so many.
const ARMS_UP: u32 = 4;
const BITES_SOON: u32 = 10;
/// Ticks between two checks whether it still sees its target.
pub(super) const SIGHT_EVERY: u64 = 5;
/// The gap between two bodies over which a monster hits.
const REACH: f64 = 0.83;
/// How high the eyes of an endermite are.
const MITE_EYES: f64 = 0.13;
/// How far from the middle of a player one that a shield holds off comes.
const HELD_OFF: f64 = 0.5;
/// Half the width of a player.
const PLAYER_HALF_WIDTH: f64 = 0.3;

/// Skeletons circle this near, once they saw their target for so many ticks.
const CIRCLE_WITHIN: f64 = 15.0;
const CIRCLE_AFTER: u32 = 20;
/// Ticks after which one may turn round, and in how many of ten cases it does.
const CIRCLE_TICKS: u32 = 20;
const CIRCLE_TURNS: u32 = 3;
/// Nearer than this it always backs off, and farther away it comes closer.
const TOO_NEAR: f64 = 7.5;
const TOO_FAR: f64 = 13.0;
/// The share of its pace towards the target, and the same sideways.
const CIRCLE_PART: f64 = std::f64::consts::FRAC_1_SQRT_2;
/// The speed attribute with which it does so.
const CIRCLE_ATTRIBUTE: f64 = 0.25;

/// What a monster knows of its target.
#[derive(Debug, Clone, Default)]
pub(in crate::server::game) struct Hunt {
    pub target: Option<ConnectionId>,
    /// The mob that bit it or that its kind hunts, which it goes for before anybody else.
    foe: Option<Foe>,
    /// Ticks until it may notice somebody, and whether it would by then.
    look_in: u32,
    is_alert: bool,
    /// How long it has hunted this target.
    ticks: u32,
    pub sees: bool,
    /// How long it has seen its target.
    seen_ticks: u32,
    /// How long it has not seen it.
    unseen_ticks: u32,
    /// Whether it swims at its target with all its might.
    pub hurries: bool,
    /// Whether a shield stopped its last blow, after which it keeps on pushing.
    pub presses: bool,
    /// How it circles: towards the target or away, and which way round.
    inward: bool,
    leftward: bool,
}

impl Hunt {
    pub fn new(kind: MonsterKind) -> Self {
        let look_in = if kind.family() == Family::Slime {
            FIRST_LOOK
        } else {
            0
        };
        Self {
            look_in,
            ..Self::default()
        }
    }
}

impl Hunt {
    /// Hunts another target from now on, or none.
    pub fn start(&mut self, target: Option<ConnectionId>) {
        self.target = target;
        self.sees = target.is_some();
        (self.seen_ticks, self.unseen_ticks) = (0, 0);
        (self.ticks, self.presses) = (0, false);
    }

    /// Goes for another mob from now on.
    fn go_for(&mut self, foe: Foe) {
        if self.foe != Some(foe) {
            self.start(None);
            (self.foe, self.sees) = (Some(foe), true);
        }
    }

    /// One more tick after the same target. `looks` says whether its sight is
    /// free, if somebody looked.
    pub fn follow(&mut self, looks: Option<bool>) {
        self.sees = looks.unwrap_or(self.sees);
        (self.seen_ticks, self.unseen_ticks) = if self.sees {
            (self.seen_ticks.saturating_add(1), 0)
        } else {
            (0, self.unseen_ticks.saturating_add(1))
        };
        self.ticks = self.ticks.saturating_add(1);
    }

    /// Whether it found its target in this tick.
    pub fn is_new(&self) -> bool {
        self.ticks == 0
    }

    /// Whether it has looked for its target in vain for long enough.
    fn gives_up(&self) -> bool {
        self.unseen_ticks > FORGETS_AFTER
    }

    /// Whether it has seen its target for so many ticks.
    pub fn has_seen_for(&self, ticks: u32) -> bool {
        self.sees && self.seen_ticks >= ticks
    }
}

/// Another body as a monster finds it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::server::game) struct Prey {
    pub id: Foe,
    pub feet: [f64; 3],
    pub distance: f64,
}

impl Prey {
    pub fn of(id: ConnectionId, feet: [f64; 3], from: [f64; 3]) -> Self {
        let square = |axis: usize| (feet[axis] - from[axis]).powi(2);
        let distance = (square(0) + square(1) + square(2)).sqrt();
        Self {
            id: Foe::Player(id),
            feet,
            distance,
        }
    }

    /// The player it is, if it is no animal.
    pub fn player(&self) -> Option<ConnectionId> {
        match self.id {
            Foe::Player(id) => Some(id),
            _ => None,
        }
    }

    /// Where its eyes are, which the monster looks at.
    pub fn eyes(&self) -> [f64; 3] {
        Self::eyes_above(self.feet)
    }

    /// The eyes of a player whose feet are there.
    pub fn eyes_above([x, y, z]: [f64; 3]) -> [f64; 3] {
        [x, y + EYE_HEIGHT, z]
    }
}

impl Monster {
    /// Lets it go for the mob that bit it, if its kind does that.
    pub(in crate::server::game) fn turn_on(&mut self, biter: Foe) {
        let turns = matches!(
            self.kind.family(),
            Family::Zombie | Family::Creeper | Family::Enderman | Family::Vermin
        );
        if turns {
            self.hunt.go_for(biter);
        }
    }

    /// Lets it forget the mob it goes for, because a player struck it.
    pub(super) fn turn_from_mobs(&mut self) {
        self.hunt.foe = None;
    }

    /// Notes whether a shield `stopped` its blow. Zombies and spiders then push on against
    /// their prey and strike whenever their arm is ready, without new rounds. Cave spiders
    /// and vermin do not mind.
    pub(super) fn is_held_off(&mut self, stopped: bool) {
        let minds = self.kind.family() == Family::Zombie || self.kind == MonsterKind::Spider;
        self.hunt.presses = stopped && minds;
    }

    /// Its step straight at prey at `feet` whose shield holds it off.
    pub(super) fn pushes_on(&self, feet: [f64; 3]) -> Option<[f64; 2]> {
        let presses = self.hunt.presses && self.reaches(feet);
        let [dx, dz] = [0, 2].map(|axis| feet[axis] - self.position[axis]);
        let far = dx.hypot(dz);
        let part = if far > HELD_OFF {
            self.pace(true) / far
        } else {
            0.0
        };
        presses.then_some([dx * part, dz * part])
    }

    /// Whether its arm is ready, and it sees prey at `feet` and gets there with it.
    pub(super) fn can_strike(&self, feet: [f64; 3]) -> bool {
        let is_ready = self.attack_cooldown == 0 && !self.mind.leaps;
        is_ready && self.hunt.sees && self.reaches(feet)
    }

    /// Its blow at `prey`, after which its arm needs a while.
    pub(super) fn strikes(&mut self, prey: Foe, difficulty: Difficulty) -> MeleeHit {
        self.attack_cooldown = MELEE_COOLDOWN_TICKS;
        let damage = self.kind.melee_damage(difficulty);
        (prey, self.entity_id, self.position, self.kind, damage)
    }

    /// Whether it can hit a player whose feet are at `feet`.
    pub(super) fn reaches(&self, feet: [f64; 3]) -> bool {
        let (half_width, height) = self.bounds();
        let sideways = half_width + PLAYER_HALF_WIDTH + REACH;
        let [dx, dy, dz] = [0, 1, 2].map(|axis| feet[axis] - self.position[axis]);
        let level = -crate::server::game::blocks::PLAYER_HEIGHT..=height;
        dx.abs() <= sideways && dz.abs() <= sideways && level.contains(&dy)
    }

    /// How its kind comes after its prey, if that hits with its body.
    pub(super) fn manner(&self) -> Option<Manner> {
        match self.kind.family() {
            Family::Zombie | Family::Vermin | Family::Enderman | Family::Creeper => {
                Some(Manner::Rounds)
            }
            Family::Spider => Some(Manner::Clings),
            _ => None,
        }
    }

    /// The way of a skeleton around a target that it has seen for a while.
    pub(super) fn circle(&mut self, prey: &Prey, random: &mut RandomSource) -> Option<[f64; 2]> {
        let hunt = &mut self.hunt;
        if prey.distance > CIRCLE_WITHIN || !hunt.sees || hunt.seen_ticks < CIRCLE_AFTER {
            return None;
        }
        let since = hunt.seen_ticks - CIRCLE_AFTER;
        if since == 0 {
            (hunt.inward, hunt.leftward) = (true, random.next_bool());
        } else if since.is_multiple_of(CIRCLE_TICKS) {
            let mut turns = || random.next_int_bounded(10) < CIRCLE_TURNS;
            hunt.inward ^= turns();
            hunt.leftward ^= turns();
        }
        if prey.distance > TOO_FAR {
            hunt.inward = true;
        } else if prey.distance < TOO_NEAR {
            hunt.inward = false;
        }
        let [dx, dz] = [0, 2].map(|axis| prey.feet[axis] - self.position[axis]);
        let away = dx.hypot(dz);
        if away < f64::EPSILON {
            return Some([0.0; 2]);
        }
        let part = speed(CIRCLE_ATTRIBUTE, 1.0) * CIRCLE_PART * CIRCLE_PART / away;
        let near = if hunt.inward { part } else { -part };
        let side = if hunt.leftward { part } else { -part };
        Some([dx * near + dz * side, dz * near - dx * side])
    }

    /// Whether those who see it see that it is angry now.
    pub(super) fn show_anger(&mut self) {
        let runs_for = self.mind.pursuit.runs_for();
        let is_angry = (self.hunt.target.is_some() || self.hunt.foe.is_some())
            && match self.kind.family() {
                Family::Zombie => {
                    let is_up = runs_for.is_some_and(|ticks| ticks >= ARMS_UP);
                    is_up && self.attack_cooldown <= BITES_SOON
                }
                Family::Skeleton => true,
                Family::Spider => self.mind.pursuit.is_on(),
                Family::Creeper | Family::Enderman => runs_for.is_some(),
                Family::Slime => !self.is_tiny_slime(),
                Family::Witch | Family::Vermin | Family::Phantom => false,
            };
        self.meta_dirty |= is_angry != self.is_angry;
        self.is_angry = is_angry;
    }

    /// Turns round, for example at a wall.
    pub(super) fn turn_round(&mut self) {
        self.hunt.leftward = !self.hunt.leftward;
        self.hunt.inward = !self.hunt.inward;
    }

    /// Lets a spider leap at its target. Returns whether it did.
    pub(super) fn leap(&mut self, prey: &Prey, random: &mut RandomSource) -> bool {
        let is_spider = self.kind.family() == Family::Spider;
        if !is_spider || !self.on_ground || self.mind.lands {
            return false;
        }
        let Some(leap) = leap_towards(self.position, self.velocity, (prey.feet, LEAP_UP), random)
        else {
            return false;
        };
        self.velocity = leap;
        self.mind.jolted = true;
        self.mind.leaps = true;
        if let Some(route) = &mut self.route {
            // From here on it only runs on, as at the end of its way.
            route.ends_here();
        }
        self.mind.pursuit.leaps();
        true
    }
}

impl Game {
    /// The mob that a monster fights, while it lives and is not too far away.
    pub(in crate::server::game) fn biter_of(&mut self, mob: &mut Monster) -> Option<Prey> {
        let id = mob.hunt.foe?;
        let body = self.body_of(id);
        let square = |feet: [f64; 3], axis: usize| (feet[axis] - mob.position[axis]).powi(2);
        let prey = body.map(|body| Prey {
            id,
            feet: body.feet,
            distance: (0..3)
                .map(|axis| square(body.feet, axis))
                .sum::<f64>()
                .sqrt(),
        });
        let prey = prey.filter(|prey| prey.distance <= mob.kind.chase_range());
        let Some(prey) = prey else {
            mob.hunt.foe = None;
            return None;
        };
        let turn = self.tick.wrapping_add(mob.entity_id as u64);
        let looks = turn.is_multiple_of(SIGHT_EVERY);
        let looks = looks.then(|| self.is_line_free(mob.eyes(), prey.eyes()));
        mob.hunt.follow(looks);
        mob.looks_angry();
        Some(prey)
    }

    /// Where the endermites are.
    pub(super) fn endermites(&self) -> Vec<(i32, [f64; 3])> {
        let mobs = self.monsters.iter().filter(|(_, mob)| mob.is_alive());
        let mites = mobs.filter(|(_, mob)| mob.kind == MonsterKind::Endermite);
        mites.map(|(id, mob)| (*id, mob.position)).collect()
    }

    /// Lets an enderman that hunts nobody notice the nearest of these `mites`.
    pub(super) fn notice_mites(&mut self, mob: &mut Monster, mites: &[(i32, [f64; 3])]) {
        let is_free = mob.ender.is_some() && mob.hunt.foe.is_none() && mob.hunt.target.is_none();
        if mites.is_empty() || !is_free || self.random.next_int_bounded(NOTICE_SELDOM) != 0 {
            return;
        }
        let range = mob.kind.chase_range();
        let square = |[x, y, z]: [f64; 3]| {
            let [a, b, c] = mob.position;
            (x - a).powi(2) + (y - b).powi(2) + (z - c).powi(2)
        };
        let far = mites.iter().map(|(id, feet)| (square(*feet), *id, *feet));
        let mut near: Vec<_> = far.filter(|(far, ..)| *far <= range * range).collect();
        near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let seen = near.into_iter().take(SIGHT_LINES).find(|(_, _, feet)| {
            let eyes = [feet[0], feet[1] + MITE_EYES, feet[2]];
            self.is_line_free(mob.eyes(), eyes)
        });
        if let Some((_, id, _)) = seen {
            mob.hunt.go_for(Foe::Monster(id));
        }
    }

    /// Whom a monster hunts in this tick, among the `players` that can be hurt.
    /// It keeps its target while that is in range.
    pub(super) fn prey_of(
        &mut self,
        mob: &mut Monster,
        players: &[(ConnectionId, [f64; 3])],
        night: bool,
    ) -> Option<Prey> {
        let range = mob.kind.chase_range();
        // Spiders leave players alone by day unless one hurt them.
        let hunts = mob.kind.family() != Family::Spider || night || mob.provoked_ticks > 0;
        // Drowned leave them alone by day unless they are in water.
        let only_wet = mob.kind == MonsterKind::Drowned && !night && mob.provoked_ticks == 0;
        let mut wet = Vec::new();
        let players = if only_wet {
            wet.extend(players.iter().filter(|(_, feet)| self.is_wet_at(*feet)));
            &wet
        } else {
            players
        };
        let near = |(id, feet): &(ConnectionId, [f64; 3])| {
            Some(Prey::of(*id, *feet, mob.position)).filter(|prey| prey.distance <= range)
        };
        let kept = mob.hunt.target.filter(|_| hunts).and_then(|target| {
            let player = players.iter().find(|(id, _)| *id == target)?;
            near(player)
        });
        if let Some(prey) = kept {
            let turn = self.tick.wrapping_add(mob.entity_id as u64);
            if turn.is_multiple_of(SIGHT_EVERY) {
                mob.hunt.sees = self.is_line_free(mob.eyes(), prey.eyes());
            }
            mob.hunt.follow(None);
            if !mob.hunt.gives_up() {
                return Some(prey);
            }
        }
        mob.hunt.target = None;
        mob.hunt.look_in = mob.hunt.look_in.saturating_sub(1);
        // One that was just hit looks at once.
        let was_hit = mob.provoked_ticks == PROVOKED_TICKS - 1;
        mob.hunt.is_alert |= self.random.next_int_bounded(NOTICE_SELDOM) == 0;
        let looks = mob.hunt.look_in == 0 && std::mem::take(&mut mob.hunt.is_alert);
        if !hunts || !(was_hit || looks) {
            return None;
        }
        let mut in_range: Vec<Prey> = players.iter().filter_map(near).collect();
        in_range.retain(|prey| {
            let far = |id| self.noticed_within(id, mob.kind, range);
            // Who hit it cannot hide.
            let is_near = |id| was_hit || prey.distance <= far(id);
            !mob.overlooks(prey.feet) && prey.player().is_none_or(is_near)
        });
        in_range.sort_unstable_by(|a, b| a.distance.total_cmp(&b.distance));
        let prey = in_range
            .into_iter()
            .take(SIGHT_LINES)
            .find(|prey| self.is_line_free(mob.eyes(), prey.eyes()))?;
        mob.hunt.start(prey.player());
        Some(prey)
    }
}

/// How many players a monster looks for at most in one look around.
const SIGHT_LINES: usize = 4;

impl Game {
    /// The way of a skeleton that would go `round`: straight at its prey if that
    /// led into water or lava, or if it is in there.
    /// TODO: what it does at the edge of a cliff was not measured.
    pub(super) fn round_or_on(&self, mob: &mut Monster, prey: &Prey, round: [f64; 2]) -> [f64; 2] {
        let [x, y, z] = mob.position;
        let next = [x + round[0], y, z + round[1]];
        let below = [next[0], y - 1.0, next[2]];
        mob.hunt.hurries = self.is_fluid_at(next) || self.is_fluid_at(below);
        if !mob.hunt.hurries {
            return round;
        }
        let [dx, dz] = [0, 2].map(|axis| prey.feet[axis] - mob.position[axis]);
        let away = dx.hypot(dz).max(f64::EPSILON);
        let pace = speed(CIRCLE_ATTRIBUTE, 1.0);
        [dx / away * pace, dz / away * pace]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prey(feet: [f64; 3], from: [f64; 3]) -> Prey {
        Prey::of(1, feet, from)
    }

    #[test]
    fn a_monster_gives_up_who_was_out_of_sight_for_three_seconds() {
        let mut hunt = Hunt::new(MonsterKind::Zombie);
        hunt.start(Some(1));
        let mut hidden_for = |ticks: u32| {
            hunt.follow(Some(true));
            (0..ticks).for_each(|_| hunt.follow(Some(false)));
            hunt.gives_up()
        };
        assert!(!hidden_for(60));
        assert!(!hidden_for(60), "a look in between starts it anew");
        assert!(hidden_for(61));
    }

    #[test]
    fn a_monster_hits_who_is_near_its_body() {
        let zombie = Monster::new_for_test(MonsterKind::Zombie, 1, [0.0; 3]);
        assert!(zombie.reaches([1.42, 0.0, 0.0]) && !zombie.reaches([1.44, 0.0, 0.0]));
        assert!(zombie.reaches([1.0, 1.9, 0.0]) && !zombie.reaches([1.0, 2.0, 0.0]));
        assert!(!zombie.reaches([0.0, -1.9, 0.0]));
        let spider = Monster::new_for_test(MonsterKind::Spider, 1, [0.0; 3]);
        assert!(spider.reaches([1.82, 0.0, 0.0]) && !spider.reaches([1.84, 0.0, 0.0]));
    }

    #[test]
    fn a_skeleton_circles_at_the_measured_pace_and_distance() {
        let mut random = RandomSource::from_world_seed(3);
        let mut mob = Monster::new_for_test(MonsterKind::Skeleton, 1, [0.0, 0.0, 12.0]);
        assert_eq!(mob.circle(&prey([0.0; 3], mob.position), &mut random), None);
        mob.hunt.sees = true;
        mob.hunt.seen_ticks = CIRCLE_AFTER;
        let (mut nearest, mut farthest, mut turns) = (f64::MAX, 0.0_f64, 0);
        for _ in 0..4_000 {
            let was = mob.hunt.leftward;
            let target = prey([0.0; 3], mob.position);
            let [x, z] = mob.circle(&target, &mut random).unwrap();
            assert!((x.hypot(z) - 0.0973).abs() < 0.0005);
            mob.position[0] += x;
            mob.position[2] += z;
            mob.hunt.seen_ticks += 1;
            turns += u32::from(was != mob.hunt.leftward);
            nearest = nearest.min(target.distance);
            farthest = farthest.max(target.distance);
        }
        assert!(nearest > 7.3 && farthest < 13.3, "{nearest} {farthest}");
        assert!((40..=80).contains(&turns), "{turns}");
    }

    #[test]
    fn only_a_spider_on_the_ground_leaps() {
        let mut random = RandomSource::from_world_seed(3);
        let mut spider = Monster::new_for_test(MonsterKind::Spider, 1, [0.0; 3]);
        let far = prey([5.0, 0.0, 0.0], [0.0; 3]);
        assert!((0..100).all(|_| !spider.leap(&far, &mut random)));
        let near = prey([3.0, 0.0, 0.0], [0.0; 3]);
        assert!((0..100).any(|_| spider.leap(&near, &mut random)));
        assert_eq!(spider.velocity, [0.4, 0.4, 0.0]);
        spider.on_ground = false;
        assert!(
            (0..100).all(|_| !spider.leap(&near, &mut random)),
            "in the air"
        );
        let mut zombie = Monster::new_for_test(MonsterKind::Zombie, 1, [0.0; 3]);
        assert!((0..100).all(|_| !zombie.leap(&near, &mut random)));
    }

    #[test]
    fn who_strikes_a_shield_pushes_on_until_a_blow_lands() {
        let feet = [0.0, 0.0, 1.2];
        for (kind, minds) in [
            (MonsterKind::Zombie, true),
            (MonsterKind::Spider, true),
            (MonsterKind::CaveSpider, false),
            (MonsterKind::Silverfish, false),
        ] {
            let mut mob = Monster::new_for_test(kind, 1, [0.0; 3]);
            assert_eq!(mob.pushes_on(feet), None);
            mob.is_held_off(true);
            assert_eq!(mob.pushes_on(feet).is_some(), minds, "{kind:?}");
            mob.is_held_off(false);
            assert_eq!(mob.pushes_on(feet), None);
        }
        let mut zombie = Monster::new_for_test(MonsterKind::Zombie, 1, [0.0; 3]);
        zombie.is_held_off(true);
        let [x, z] = zombie.pushes_on(feet).expect("a step");
        assert!(x == 0.0 && (z - zombie.pace(true)).abs() < 1e-9);
        assert_eq!(zombie.pushes_on([0.0, 0.0, 0.4]), Some([0.0; 2]));
        assert_eq!(zombie.pushes_on([0.0, 0.0, 9.0]), None);
    }
}
