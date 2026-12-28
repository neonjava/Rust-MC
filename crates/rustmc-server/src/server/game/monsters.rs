//! Hostile monsters: zombies, skeletons, spiders with their relatives (`kinds`)
//! and creepers, with chasing AI, melee & ranged bow attacks, spider wall climbing & daylight
//! neutrality, undead sunlight burning, creeper fuse & block-breaking explosions,
//! appearing by themselves (`spawning`) and going away (`despawn`), and vanilla loot
//! + XP drops.
//!
//! Why: Survival gameplay needs genuine nighttime danger and combat loops with
//! distinct mob behaviors, armor/shield counterplay, and loot rewards.
//! Done: `MonsterKind`, `MonsterTypeIds`, `Monster`; zombie melee chase;
//! skeleton bow equipment + shooting (`archer`) + retreat; spider daylight
//! neutrality + provocation + vertical wall
//! climbing; creeper silent approach + 30-tick swell/cancel fuse + `EXPLODE`
//! (`36`) packet (what it does: `explosion`); appearing in
//! the dark by biome, despawning far from players or on Peaceful;
//! player melee attacks with knockback, hurt frames, death animation, vanilla
//! loot, and `5 XP` orb drops.
//! Kept in the world's entity files (`entity_files`). What the world does to
//! them, sunlight among it: `harm::mobs`.
//! Whom they hunt and how they come near: `hunt`. Creepers and cats: `wary`.
//! Slimes: `hopping`. Endermen: `enderman`, and the blocks they take: `carrying`.
//! Witches: `witch`.
//! Silverfish and endermites: `infesting`. Phantoms: `flying`, and when they come:
//! `sleepless`.
//! TODO: mob heads that charged creepers leave, and monsters that ride others.
//!
//! Sources: entity type IDs (`zombie=154`, `skeleton=118`, `spider=127`,
//! `creeper=32`, `arrow=6`), metadata indices (index `0` on-fire, index `9`
//! health, creeper index `16` swell), `Set Equipment` (`104`), `Explode` (`36`),
//! and `entity.*` sound IDs measured live on Official Java 26.3
//! (`docs/PROVENANCE.md`); minecraft.wiki `Zombie`, `Skeleton`, `Spider`, `Creeper`.

mod afflict;
mod archer;
mod carrying;
mod despawn;
mod enderman;
mod flying;
mod fuse;
mod gear;
mod hopping;
mod hunt;
mod infesting;
mod kinds;
mod notice;
mod packets;
mod persist;
mod shearing;
pub(super) mod sleepless;
pub mod spawning;
mod species;
mod toughness;
mod turning;
mod villager;
mod wary;
mod witch;

use super::game_rules::GameRule;
use std::collections::BTreeMap;
use std::sync::Arc;

use afflict::effect_of_hit;
pub(super) use afflict::fullness_of_moon;
use enderman::Ender;
use flying::{Flyer, SWOOP_SOUND, SWOOP_VOLUME};
use fuse::Fuse;
use gear::Gear;
use hopping::Hopper;
use hunt::Hunt;
use infesting::{ENTITY_EVENT_POOF, Vermin};
pub use kinds::MonsterKind;
pub(super) use kinds::MonsterTypeIds;
use kinds::{Family, Step};
use packets::{
    ExplodeIds, drink_packet, explode_packet, monster_event, monster_metadata_packet,
    monster_spawn_packets, remove_entity,
};
pub(super) use species::Monster;
use toughness::{new_toughness, toughness};
use turning::Turning;
use villager::Villager;
use witch::Witch;

use super::animals::{
    BODY_TURN, DEATH_REMOVE_TICKS, ENTITY_EVENT_DEATH, ENTITY_EVENT_SMOKE, PUNCH, is_passable_block,
};
use super::appearance::set_equipment_packet;
use super::arrows::Shot;
use super::attributes::Attribute;
use super::block_sounds::Faller;
use super::climbing::hops_on;
use super::combat::{Difficulty, Push, SoundSource, damage_after_armor};
use super::dying::{Beast, Cause, How, Who};
use super::entity_files::{ChunkPos, Kept};
use super::explosion::blast::Blast;
use super::harm::{EASY_DROP, Exposure, Protection, Source, Striker, drop_dared};
use super::health::takes_damage;
use super::mobs::{
    Foe, Gaze, Hurry, Look, Manner, Mind, Pass, Pursuit, STEP_VOLUME, Told, Turn, ahead, knocked,
    pitch, put_before_head, show, turned, yaw_along,
};
use super::paths::Aim;
use super::potions::bottle_of;
use super::stride::{Legs, Stance, made_no_way};
use super::tracking::range_of_monster;
use super::{Game, TICKS_PER_DAY};
use crate::chunk_adapter::StateKind;
use crate::item::ItemStack;
use crate::loot::{Context, Death, Loot};
use crate::net::crypto::random_bytes;
use crate::recipes::FurnaceKind;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::world::column::MAX_Y;
use crate::server::world::view::chunk_of;
use crate::storage::mobs::SavedMob;
use crate::storage::nbt::Tag;

/// The item that a witch drinks from.
const DRINK: &str = "minecraft:potion";
/// Players closer than this are told of an explosion.
const EXPLOSION_SEEN_WITHIN: f64 = 64.0;

/// Ticks a monster stays angry at players after one hurt it.
const PROVOKED_TICKS: u32 = 600;
/// Ticks after a blow by a player in which its death counts as theirs.
const REMEMBERED_TICKS: u32 = 100;
/// How near a place a monster is there.
const REACHED: f64 = 0.4;
const MELEE_COOLDOWN_TICKS: u32 = 20;
/// The part of its usual push that the legs of a spider give it in a leap.
const LEGS_IN_AIR: f64 = 0.3;

/// Who is struck, by which mob, from where, of which kind, and how hard.
type MeleeHit = (Foe, i32, [f64; 3], MonsterKind, f32);
const HISS_PITCH: f32 = 0.5;
/// Ticks a monster is silent at least between two calls.
const SILENCE: u32 = 80;
const CREEPER_EXPLOSION_RADIUS: f32 = 3.0;
/// How much farther the explosion of a charged creeper reaches.
const CHARGED_FACTOR: f32 = 2.0;
/// How far a monster without a target looks for a way.
const WANDER_RANGE: f64 = 16.0;
/// The chance that a new zombie is a young one.
const YOUNG_CHANCE: f32 = 0.05;

/// The part of a day in which the sun does not burn monsters.
const SUNLESS: std::ops::Range<u64> = 12_542..23_460;
/// Spiders leave players alone in more light than this.
const SPIDER_LIGHT: u8 = 11;

impl Monster {
    /// How messages name it.
    pub(super) fn beast(&self) -> Beast {
        Beast {
            kind: self.kind.entity_id_name(),
            uuid: self.uuid,
        }
    }

    /// Whose sounds it makes when it falls or swims.
    pub(super) fn sounds_like(&self) -> Faller {
        if self.hopper.is_some() {
            Faller::Slime
        } else {
            Faller::Monster
        }
    }
}

impl Game {
    /// Spawns a hostile monster at `position`. Blocked on `Difficulty::Peaceful`.
    pub(super) fn spawn_monster(&mut self, kind: MonsterKind, position: [f64; 3]) -> Option<i32> {
        let yaw = (self.random.next_double() * 360.0 - 180.0) as f32;
        self.spawn_monster_facing(kind, position, yaw)
    }

    /// The same for one whose body points to `yaw`.
    pub(super) fn spawn_monster_facing(
        &mut self,
        kind: MonsterKind,
        position: [f64; 3],
        yaw: f32,
    ) -> Option<i32> {
        if self.difficulty == Difficulty::Peaceful {
            return None;
        }
        self.monster_types.get(kind)?;
        let mut uuid = [0u8; 16];
        random_bytes(&mut uuid).ok()?;
        let name = kind.entity_id_name();
        let mut mob = SavedMob::new(name, uuid, position, yaw, kind.max_health());
        if kind.has_young() && self.random.next_float() < YOUNG_CHANCE {
            mob.other.insert(persist::YOUNG.to_owned(), Tag::Byte(1));
        }
        mob.other.extend(new_toughness(kind, &mut self.random));
        mob.other.extend(self.gear_for(kind));
        if kind == MonsterKind::ZombieVillager {
            self.new_villager(position).write(&mut mob.other);
        }
        if kind.family() == Family::Slime {
            let (name, size) = hopping::new_size(&mut self.random);
            mob.other.insert(name, size);
            mob.health = Hopper::of(kind, &mob.other, yaw)?.health();
        }
        if kind.family() == Family::Phantom {
            let (name, anchor) = flying::first_anchor(position);
            mob.other.insert(name, anchor);
        }
        let entity_id = self.add_monster(kind, mob, None)?;
        self.entity_work
            .note(entity_id, chunk_of(position[0], position[2]));
        Some(entity_id)
    }

    /// Puts a monster into the world, new or as it was saved. There are none
    /// on Peaceful.
    pub(super) fn add_monster(
        &mut self,
        kind: MonsterKind,
        mut mob: SavedMob,
        saved_in: Option<ChunkPos>,
    ) -> Option<i32> {
        if self.difficulty == Difficulty::Peaceful {
            return None;
        }
        let entity_id = self.take_entity_id();
        let exposure = Exposure::of_mob(&mob.other, mob.placed.position[1]);
        let mut ender = Ender::of(kind);
        if let Some(ender) = &mut ender {
            ender.load = self.read_load(&mut mob.other);
        }
        let is_set = |name| {
            let tag = mob.other.get(name).and_then(Tag::as_i32);
            tag.is_some_and(|set| set != 0)
        };
        let monster = Monster {
            kind,
            entity_id,
            uuid: mob.placed.uuid,
            position: mob.placed.position,
            velocity: mob.placed.velocity,
            yaw: mob.yaw,
            pitch: mob.pitch,
            on_ground: mob.placed.on_ground,
            health: mob.health,
            protection: Protection::default(),
            attack_cooldown: 0,
            dying_ticks: None,
            exposure,
            shown: exposure,
            swelling: false,
            swell_changed: false,
            bow_ticks: None,
            bow_changed: false,
            fuse_ticks: 0,
            is_lit: kind == MonsterKind::Creeper && is_set(persist::LIT),
            is_charged: is_set(persist::POWERED),
            is_sheared: kind == MonsterKind::Bogged && is_set(persist::SHEARED),
            is_young: kind.has_young() && is_set(persist::YOUNG),
            villager: (kind == MonsterKind::ZombieVillager).then(|| Villager::read(&mob.other)),
            hopper: Hopper::of(kind, &mob.other, mob.yaw),
            ender,
            witch: Witch::of(kind),
            vermin: Vermin::of(kind, &mob.other),
            flyer: Flyer::of(kind, &mob.other),
            flees: false,
            turning: Turning::of(kind, &mob.other),
            toughness: toughness(&mob.other),
            gear: Gear::of(kind, &mob.other, &self.items),
            provoked_ticks: 0,
            hunt: Hunt::default(),
            is_angry: false,
            looked_angry: false,
            wander_target: None,
            route: None,
            mind: Mind {
                look: Look::along(mob.yaw),
                pursuit: Pursuit::waiting(),
                ..Mind::default()
            },
            meta_dirty: false,
            other: mob.other,
            saved_in,
        };
        self.monsters.insert(entity_id, monster);
        Some(entity_id)
    }

    /// Removes every hostile monster immediately (used when switching to Peaceful).
    pub(super) fn despawn_all_monsters(&mut self) {
        for (eid, mut monster) in std::mem::take(&mut self.monsters) {
            self.entity_work.note_gone(eid, &mut monster);
            self.remove_monster_for_viewers(eid);
        }
    }

    /// Hurts a monster by a blow of `striker`, which pushes it with `force`.
    /// Returns whether it hurt; a player makes it angry and gets experience.
    pub(super) fn strike_monster(
        &mut self,
        entity_id: i32,
        damage: f32,
        striker: Striker,
        force: f64,
        by_player: bool,
    ) -> bool {
        let Some(mob) = self.monsters.get_mut(&entity_id) else {
            return false;
        };
        if !mob.is_alive() || !mob.protection.lets_through(damage) {
            return false;
        }
        let pos = mob.position;
        if by_player {
            mob.provoked_ticks = PROVOKED_TICKS;
            mob.turn_from_mobs();
        }
        if mob.protection.is_over() {
            let force = force * (1.0 - mob.toughness);
            mob.velocity = knocked(mob.velocity, striker.from, (pos, mob.on_ground), force);
        }
        if striker.id != entity_id {
            self.note_blow(striker.id, entity_id);
        }
        let source = Source::Creature(striker);
        self.hurt_monster(entity_id, damage, source);
        true
    }

    /// Takes health from a living monster, with its sound, look and drops.
    /// Returns whether it died, or `None` if an earlier hit still protected it.
    pub(super) fn hurt_monster(
        &mut self,
        entity_id: i32,
        damage: f32,
        source: Source,
    ) -> Option<bool> {
        let mob = self
            .monsters
            .get_mut(&entity_id)
            .filter(|mob| mob.is_alive())?;
        if matches!(source, Source::World(_)) {
            mob.startle(&mut self.random);
        }
        if let (Some(witch), Source::World(hazard)) = (&mob.witch, source)
            && witch.resists(damage, hazard) <= 0.0
        {
            return None;
        }
        let (mut damage, fresh) = mob.protection.take(damage, &source)?;
        if fresh {
            mob.mind.voice.hushes(SILENCE);
        }
        let armor_helps = match source {
            Source::Creature(striker) => !striker.is_magic(),
            Source::World(hazard) => hazard.armor_helps(),
        };
        // A witch that splashes herself is only pushed.
        let is_own = matches!(source, Source::Creature(striker) if striker.id == entity_id);
        if let Some(witch) = &mob.witch {
            damage = match source {
                Source::World(hazard) => witch.resists(damage, hazard),
                Source::Creature(striker) if striker.is_magic() => {
                    witch.resists(damage, super::harm::Hazard::Spell)
                }
                Source::Creature(_) => damage,
            };
        }
        if armor_helps {
            let armor = mob.kind.armor() + mob.gear.adds(Attribute::Armor, &self.items);
            let toughness = mob.gear.adds(Attribute::ArmorToughness, &self.items);
            damage = damage_after_armor(damage, armor, toughness);
        }
        if let Some(vermin) = &mut mob.vermin {
            vermin.is_hurt_by(&source);
        }
        mob.health = (mob.health - damage).max(0.0);
        mob.mind.idle.is_disturbed();
        if fresh && matches!(source, Source::Creature(_)) {
            mob.mind.jolted = true;
        }
        mob.meta_dirty = true;

        let killed = mob.health <= 0.0;
        let pos = mob.position;
        let (kind, is_young) = (mob.kind, mob.is_young);
        let voices = [true, false].map(|wet| (mob.hurt_sound(wet), mob.death_sound(wet)));
        let eyes = mob.eyes();
        let death = Death {
            by_player: mob.provoked_ticks > PROVOKED_TICKS - REMEMBERED_TICKS,
            burns: mob.exposure.is_burning(),
            size: mob.hopper.as_ref().map(|hopper| hopper.size),
        };
        let (volume, reward) = (mob.volume(), mob.reward());
        let load = mob.ender.as_ref().and_then(|ender| ender.load.clone());
        let gear = if killed {
            mob.gear.clone()
        } else {
            Gear::default()
        };
        if killed {
            mob.dying_ticks = Some(DEATH_REMOVE_TICKS);
            mob.swelling = false;
        }
        if killed {
            self.entity_work.note_gone(entity_id, mob);
        } else {
            self.entity_work.note(entity_id, mob.chunk());
        }
        match source {
            Source::Creature(striker) if fresh => self.broadcast_blow(entity_id, &striker),
            Source::World(hazard) if fresh => {
                self.broadcast_world_damage(None, entity_id, hazard);
            }
            _ => {}
        }
        let (hurt, death_cry) = voices[usize::from(!self.is_wet_at(eyes))];
        let high = pitch(is_young, &mut self.random);
        if killed {
            self.play_monster_sound(pos, death_cry, volume, high);
            self.broadcast_monster_event(entity_id, ENTITY_EVENT_DEATH);
            self.drop_monster_loot(kind, reward, death, pos);
            self.drop_gear(&gear, death.by_player, pos);
            if let Some(load) = load.filter(|_| self.game_rules.is_on(GameRule::MobDrops)) {
                self.drop_load(&load, pos);
            }
        } else if fresh && !is_own {
            self.play_monster_sound(pos, hurt, volume, high);
        }
        Some(killed)
    }

    /// Gives a living monster health back.
    pub(super) fn heal_monster(&mut self, id: i32, amount: f32) {
        let mob = self.monsters.get_mut(&id);
        if let Some(mob) = mob.filter(|mob| mob.is_alive()) {
            mob.health = (mob.health + amount).min(mob.max_health());
            mob.meta_dirty = true;
            self.entity_work.note(id, mob.chunk());
        }
    }

    /// Hurts and pushes a monster in an explosion. It leaves no experience.
    pub(super) fn blast_monster(&mut self, id: i32, damage: f32, push: [f64; 3], blast: &Blast) {
        let Some(mob) = self.monsters.get_mut(&id).filter(|mob| mob.is_alive()) else {
            return;
        };
        for (speed, push) in mob.velocity.iter_mut().zip(push) {
            *speed += push;
        }
        mob.mind.jolted = true;
        let source = Source::Creature(Striker::explosion(blast.source, blast.center));
        self.hurt_monster(id, damage, source);
    }

    /// Ticks every hostile monster, natural night spawning, and viewer sync.
    pub(super) fn tick_monsters(&mut self) {
        if self.difficulty == Difficulty::Peaceful {
            if !self.monsters.is_empty() {
                self.despawn_all_monsters();
            }
            return;
        }
        if !self.monster_types.any_registered() {
            return;
        }
        self.despawn_far_monsters();
        self.spawn_natural_monsters();
        self.spawn_phantoms();

        let cats = self.feared_cats();
        let mites = self.endermites();
        let wolves = self.feared_wolves();
        let armadillos = self.feared_armadillos();
        let targets: Vec<(ConnectionId, [f64; 3])> = self
            .players
            .iter()
            .filter(|(_, p)| !p.health.dead && takes_damage(p.game_mode))
            .map(|(id, p)| (*id, p.position))
            .collect();
        let night = self.sky_light() <= SPIDER_LIGHT;
        let difficulty = self.difficulty;

        let ids: Vec<i32> = self.monsters.keys().copied().collect();
        let mut to_remove = Vec::new();
        let mut melee_hits: Vec<MeleeHit> = Vec::new();
        let mut shots: Vec<Shot> = Vec::new();
        let mut explosions: Vec<Monster> = Vec::new();
        let mut sounds: Vec<([f64; 3], &'static str, f32, f32)> = Vec::new();
        // Those that moved, and from where.
        let mut stepped = Vec::new();

        let mut watched = BTreeMap::new();
        for eid in ids {
            let Some(mut mob) = self.monsters.remove(&eid) else {
                continue;
            };
            let chunk = mob.chunk();
            if !self.is_watched(chunk, &mut watched) {
                self.monsters.insert(eid, mob);
                continue;
            }
            self.entity_work.note_age(chunk);
            if let Some(left) = mob.dying_ticks {
                if left <= 1 {
                    self.split_slime(&mob);
                    self.broadcast_monster_event(eid, ENTITY_EVENT_SMOKE);
                    to_remove.push(eid);
                    continue;
                }
                mob.dying_ticks = Some(left - 1);
                self.throw_dead_monster(&mut mob);
                self.monsters.insert(eid, mob);
                continue;
            }

            mob.protection.tick();
            mob.attack_cooldown = mob.attack_cooldown.saturating_sub(1);
            mob.provoked_ticks = mob.provoked_ticks.saturating_sub(1);
            if mob.kind.ambient_sound(false).is_some()
                && mob.mind.voice.calls(SILENCE, &mut self.random)
                && let Some(call) = mob.call(self.is_wet_at(mob.eyes()))
            {
                let high = pitch(mob.is_young, &mut self.random);
                sounds.push((mob.position, call, 1.0, high));
            }

            if mob.flyer.is_some() {
                let before = mob.position;
                let flown = self.tick_phantom(&mut mob, &targets, &cats);
                if let Some((player, damage)) = flown.hit {
                    melee_hits.push((Foe::Player(player), eid, mob.position, mob.kind, damage));
                }
                if let Some(high) = flown.swoops {
                    sounds.push((before, SWOOP_SOUND, SWOOP_VOLUME, high));
                }
                self.put_back(mob, before);
                stepped.push((eid, before));
                continue;
            }

            self.notice_mites(&mut mob, &mites);
            let biter = self.biter_of(&mut mob);
            let prey = if biter.is_some() {
                biter
            } else if mob.ender.is_some() {
                self.flee_enderman(&mut mob);
                self.carry(&mut mob);
                self.mood_of(&mut mob, &targets)
            } else {
                self.prey_of(&mut mob, &targets, night)
            };
            if let Some(hopper) = &mob.hopper {
                let damage = hopper.damage(difficulty);
                let volume = hopper.volume();
                let before = mob.position;
                let hopped = self.tick_slime(&mut mob, prey.as_ref(), &targets);
                for player in hopped.hit {
                    melee_hits.push((Foe::Player(player), eid, mob.position, mob.kind, damage));
                }
                for (sound, high) in hopped.sounds {
                    sounds.push((mob.position, sound, volume, high));
                }
                self.let_step(&mut mob, before);
                self.put_back(mob, before);
                stepped.push((eid, before));
                continue;
            }
            if mob.witch.is_some() {
                self.sip(&mut mob);
            }
            if mob.vermin.is_some() {
                self.call_others(&mut mob);
                if self.age_endermite(&mut mob) {
                    to_remove.push(eid);
                    continue;
                }
            }
            let deepest = if prey.is_some() {
                drop_dared(mob.health, mob.max_health())
            } else {
                EASY_DROP
            };
            let hunts = prey.is_some();
            let flight = self
                .flee_from(&mut mob, [&cats, &wolves, &armadillos])
                .filter(|_| !mob.is_lit);
            if mob.kind.family() == Family::Creeper && flight.is_none() {
                let fuse = mob.swell(prey.as_ref().map(|prey| prey.distance));
                if fuse == Fuse::Over {
                    self.entity_work.note_gone(eid, &mut mob);
                    explosions.push(mob);
                    continue; // creeper consumed by explosion
                }
                if fuse == Fuse::Starts {
                    let hiss = "minecraft:entity.creeper.primed";
                    sounds.push((mob.position, hiss, 1.0, HISS_PITCH));
                }
            }
            let manner = mob.manner();
            let clings = manner == Some(Manner::Clings);
            let mut turn = Turn::Goes;
            let mut leaps = false;
            if let Some(prey) = &prey
                && let Some(how) = manner
                && !mob.is_frozen()
                && !mob.is_about_to_explode()
            {
                let cannot_go = !mob.plans_ways() && !self.is_fluid_at(mob.position);
                mob.hunt.presses &= mob.reaches(prey.feet);
                // A spider that is near enough can leap, and does not set off then.
                leaps = flight.is_none() && mob.leap(prey, &mut self.random);
                if !mob.hunt.presses {
                    let goes = (prey.feet, cannot_go || leaps || mob.mind.lands);
                    turn = mob.mind.pursuit.turn(how, goes, &mut self.random);
                }
            } else {
                mob.mind.pursuit.idles();
            }
            // Between two rounds, and before the first, it is like one without prey.
            let is_new = mob.mind.pursuit.is_new();
            let prey = prey.filter(|_| {
                let waits = turn == Turn::Rests && (is_new || !clings);
                !waits && !mob.is_about_to_explode()
            });
            let mut way = [0.0; 2];
            // Whom it strikes if it reaches them after its step, and where they are.
            let mut strikes = None;
            // Whether the way it goes was already checked for dangers.
            let mut is_checked = false;
            // Whether it goes sideways or back, with its face to the target.
            let mut faces = None;
            mob.hunt.hurries = false;
            if let Some((place, pace)) = flight {
                mob.wander_target = Some(place);
                mob.calm_down();
                let goal = [place[0], mob.position[1], place[1]];
                let who = mob.traveller(pace, EASY_DROP, (WANDER_RANGE, Aim::Exactly));
                let step = self.step_towards(&mut mob.route, &who, goal);
                (way, is_checked) = (step.by, step.is_checked);
                if step.is_stuck {
                    mob.wander_target = None;
                }
            } else if let Some(prey) = prey {
                mob.wander_target = None;
                // With a new round it only strikes, and walks from the next tick on.
                let strikes_first = turn == Turn::SetsOff && !clings;
                if clings && !mob.mind.pursuit.is_on() {
                    // In a leap its head goes back to where its body points.
                    mob.mind.look.start(Gaze::Nothing, 0);
                } else if !strikes_first {
                    mob.mind.look.start(Gaze::Place(prey.eyes()), 1);
                }
                let mut comes = true;
                match mob.kind.family() {
                    Family::Enderman if mob.is_frozen() => comes = false,
                    Family::Zombie | Family::Spider | Family::Enderman | Family::Vermin => {
                        if turn == Turn::SetsOff {
                            if !clings {
                                (mob.attack_cooldown, mob.route) = (0, None);
                            } else if let Some(route) = &mut mob.route {
                                route.is_wanted_anew();
                            }
                        }
                        if !clings {
                            strikes = Some((prey.id, prey.feet));
                        } else if mob.can_strike(prey.feet) {
                            let weapon = mob.gear.adds(Attribute::AttackDamage, &self.items);
                            melee_hits.push(mob.strikes(prey.id, difficulty, weapon));
                        }
                        comes = turn != Turn::Rests && !leaps;
                        if comes && let Some(on) = mob.pushes_on(prey.feet) {
                            (way, comes) = (on, false);
                        }
                    }
                    Family::Skeleton => {
                        if let Some(round) = mob.circle(&prey, &mut self.random) {
                            way = self.round_or_on(&mut mob, &prey, round);
                            faces = yaw_along([
                                prey.feet[0] - mob.position[0],
                                prey.feet[2] - mob.position[2],
                            ]);
                            comes = false;
                        }
                        if let Some(player) = prey.player() {
                            shots.extend(self.aim_bow(&mut mob, player, prey.distance));
                        }
                    }
                    Family::Witch => comes = self.throw_at(&mut mob, &prey),
                    // They never come here: `hopping` and `flying`.
                    Family::Slime | Family::Phantom => comes = false,
                    Family::Creeper if turn == Turn::SetsOff => mob.route = None,
                    Family::Creeper => {}
                }
                if strikes_first {
                    // It stands for one more tick.
                } else if comes {
                    let aim = match manner {
                        Some(_) => Aim::WHOLE_WAY,
                        // Skeletons and witches stop a block before it.
                        None => Aim::STROLL,
                    };
                    let who = mob.traveller(mob.pace(true), deepest, (mob.kind.chase_range(), aim));
                    let step = self.step_towards(&mut mob.route, &who, prey.feet);
                    (way, is_checked) = (step.by, step.is_checked);
                    if let Some(how) = manner
                        && step.is_stuck
                        && mob.route.is_some()
                    {
                        if clings && turn == Turn::SetsOff {
                            mob.mind.pursuit.finds_no_way(&mut self.random);
                        }
                        mob.mind.pursuit.ends(how, prey.feet, &mut self.random);
                    }
                } else if clings {
                    way = mob.runs_on();
                } else if faces.is_none() {
                    let [dx, dz] = [0, 2].map(|axis| prey.feet[axis] - mob.position[axis]);
                    faces = yaw_along([dx, dz]);
                }
            } else {
                mob.lower_bow();
                if !mob.swelling {
                    mob.calm_down();
                }
                if let Some(target) = mob.wander_target {
                    let dx = target[0] - mob.position[0];
                    let dz = target[1] - mob.position[2];
                    if dx.hypot(dz) < REACHED && !mob.kind.climbs() {
                        mob.wander_target = None;
                    } else {
                        let goal = [target[0], mob.position[1], target[1]];
                        let how_far = (WANDER_RANGE, Aim::STROLL);
                        let who = mob.traveller(mob.pace(false), deepest, how_far);
                        let step = self.step_towards(&mut mob.route, &who, goal);
                        (way, is_checked) = (step.by, step.is_checked);
                        if step.is_stuck {
                            mob.wander_target = None;
                        }
                    }
                } else if mob.is_about_to_explode() || hunts && mob.kind == MonsterKind::Silverfish
                {
                    // It stays where it is.
                } else if !hunts && self.hide(&mut mob) {
                    to_remove.push(eid);
                    continue;
                } else {
                    way = mob.runs_on();
                    let rhythm = mob.kind.rhythm();
                    let idle = &mut mob.mind.idle;
                    mob.wander_target = idle.wander_off(mob.position, rhythm, &mut self.random);
                }
            }

            if mob.on_ground
                && !is_checked
                && self.is_risky_way(mob.position, way, mob.body().shape, deepest)
            {
                way = [0.0; 2];
                mob.wander_target = None;
                mob.turn_round();
            }
            if let Some(on) = hops_on(&mut mob.mind.hop, mob.on_ground) {
                way = on;
            }
            if !mob.mind.steers() {
                // In a leap a spider runs on, but in the air its legs do little.
                let part = match (mob.kind.climbs(), mob.on_ground) {
                    (false, _) => 0.0,
                    (true, true) => 1.0,
                    (true, false) => LEGS_IN_AIR,
                };
                way = way.map(|by| by * part);
            }
            let heading = faces.or_else(|| yaw_along(way));
            // A head follows where the body was.
            let body = mob.yaw;
            mob.show_anger();
            if let Some(yaw) = heading {
                mob.yaw = turned(mob.yaw, yaw, BODY_TURN);
                if faces.is_none() {
                    way = ahead(way, mob.yaw);
                    if mob.on_ground {
                        let body = (mob.position, &mut mob.velocity);
                        self.may_hop(&mut mob.mind.hop, body, way);
                    }
                }
            }
            let (eyes, walks) = (mob.eyes(), heading.is_some() || mob.mind.leaps);
            let head = (body, &mut mob.pitch);
            let habits = mob.kind.habits();
            self.look_around(&mut mob.mind, eyes, head, (habits, walks));
            if walks {
                mob.mind.look.keeps_near(mob.yaw, habits.neck);
            }

            let before = mob.position;
            self.step_monster_physics(&mut mob, way);
            self.let_step(&mut mob, before);
            if let Some((prey, _)) = strikes.filter(|(_, feet)| mob.can_strike(*feet)) {
                let weapon = mob.gear.adds(Attribute::AttackDamage, &self.items);
                melee_hits.push(mob.strikes(prey, difficulty, weapon));
            }
            self.put_back(mob, before);
            stepped.push((eid, before));
        }
        self.harm_mobs(&stepped);

        for (victim, eid, pos, kind, damage) in melee_hits {
            let Some(who) = self.monsters.get(&eid).map(Monster::beast) else {
                continue;
            };
            let striker = Striker::mob(eid, pos);
            // Slimes and phantoms have no hand to strike with.
            let is_touch = kind.family() == Family::Slime;
            if !is_touch && kind.family() != Family::Phantom {
                self.show_mob_swing(eid);
            }
            let Foe::Player(player) = victim else {
                self.strike_foe(victim, damage, (striker, who), PUNCH);
                continue;
            };
            let push = if is_touch { Push::ByTouch } else { Push::ByMob };
            let cause = Cause::By(How::Blow, Who::Mob(who));
            let stopped = self.stops_blow(player, pos);
            if let Some(mob) = self.monsters.get_mut(&eid) {
                mob.is_held_off(stopped);
            }
            let hurt = self.damage_player_from_entity(player, damage, striker, push, cause);
            if hurt && is_touch {
                let high = pitch(false, &mut self.random);
                self.play_monster_sound(pos, "minecraft:entity.slime.attack", 1.0, high);
            }
            if hurt && let Some((effect, how)) = effect_of_hit(kind, difficulty, self.day_time) {
                self.give_effect(player, effect, how);
            }
        }
        for shot in shots {
            let from = shot.from;
            if self.shoot_arrow(shot).is_some() {
                self.play_monster_sound(from, "minecraft:entity.skeleton.shoot", 1.0, 1.0);
            }
        }
        for creeper in explosions {
            self.detonate_creeper(&creeper);
            self.remove_monster_for_viewers(creeper.entity_id);
        }
        for (pos, sound, vol, pitch) in sounds {
            self.play_monster_sound(pos, sound, vol, pitch);
        }
        for eid in to_remove {
            self.remove_monster_for_viewers(eid);
        }

        self.track_monsters(Pass::AfterSteps);
    }

    /// Puts a monster that was `before` its step into the world again.
    fn put_back(&mut self, mut mob: Monster, before: [f64; 3]) {
        let (chunk, next) = (chunk_of(before[0], before[2]), mob.chunk());
        if !self.store.is_loaded(next) {
            // It waits at the edge until there is ground to step on.
            mob.position = before;
        } else if next != chunk {
            self.entity_work.note_crossing(mob.entity_id, chunk, next);
        }
        self.monsters.insert(mob.entity_id, mob);
    }

    /// Lets the step be heard that a monster takes on its way from `before`.
    fn let_step(&mut self, mob: &mut Monster, before: [f64; 3]) {
        let [dx, dz] = [0, 2].map(|axis| mob.position[axis] - before[axis]);
        let dip = std::mem::take(&mut mob.mind.dip);
        if !mob
            .mind
            .voice
            .steps(dx.hypot(dz), mob.on_ground || dip.is_in)
        {
            return;
        }
        if !mob.on_ground {
            self.play_stroke(mob.sounds_like(), mob.position, dip.speed);
            return;
        }
        match mob.kind.step() {
            Step::Own(sound) => self.play_monster_sound(mob.position, sound, STEP_VOLUME, 1.0),
            Step::Ground => self.play_block_step(mob.position, SoundSource::Hostile, None),
            Step::Silent => {}
        }
    }

    /// Lightning charges a creeper for good.
    pub(super) fn charge_monster(&mut self, id: i32) {
        let creeper = self
            .monsters
            .get_mut(&id)
            .filter(|mob| mob.kind == MonsterKind::Creeper && mob.is_alive() && !mob.is_charged);
        if let Some(mob) = creeper {
            mob.is_charged = true;
            mob.meta_dirty = true;
            self.entity_work.note(id, mob.chunk());
        }
    }

    fn detonate_creeper(&mut self, creeper: &Monster) {
        let center = creeper.position;
        let factor = if creeper.is_charged {
            CHARGED_FACTOR
        } else {
            1.0
        };
        let radius = CREEPER_EXPLOSION_RADIUS * factor;
        let (block_count, pushed) = self.explode(&Blast {
            center,
            power: radius,
            source: creeper.entity_id,
            who: creeper.beast(),
        });
        let explode_ids = ExplodeIds {
            emitter: self
                .ids
                .particle_type_id("minecraft:explosion_emitter")
                .unwrap_or(29),
            poof: self.ids.particle_type_id("minecraft:poof").unwrap_or(69),
            smoke: self.ids.particle_type_id("minecraft:smoke").unwrap_or(72),
            sound: self
                .ids
                .sound_event_id("minecraft:entity.generic.explode")
                .unwrap_or(703),
        };

        for (id, player) in &self.players {
            let square: f64 = (0..3)
                .map(|axis| (player.position[axis] - center[axis]).powi(2))
                .sum();
            if square < EXPLOSION_SEEN_WITHIN * EXPLOSION_SEEN_WITHIN {
                let push = pushed.get(id).copied();
                let packet = explode_packet(center, radius, block_count as i32, push, explode_ids);
                player.handle.send(Outgoing::Packet(packet));
            }
        }
    }

    /// Lets a monster that died fly on from the last blow, and fall.
    fn throw_dead_monster(&mut self, mob: &mut Monster) {
        let before = mob.position;
        mob.protection.tick();
        self.step_monster_physics(mob, [0.0; 2]);
        if !self.store.is_loaded(mob.chunk()) {
            mob.position = before;
        }
    }

    fn step_monster_physics(&mut self, mob: &mut Monster, way: [f64; 2]) {
        let (half_width, height) = mob.bounds();
        let legs = Legs {
            half_width,
            height,
            flaps: false,
            floats: mob.kind.floats(),
            hurries: mob.hunt.hurries,
            climbs: mob.kind.climbs(),
            heavier: mob.kind.heavier(),
        };
        let before = mob.position;
        let mut stance = Stance {
            position: mob.position,
            velocity: mob.velocity,
            on_ground: mob.on_ground,
        };
        let knocked = mob.protection.is_knocked();
        let (is_blocked, dip) = self.stride_in_world(&mut stance, legs, way, knocked);
        self.play_splash(mob.sounds_like(), stance.position, &dip);
        mob.mind.dip = dip;
        if is_blocked && made_no_way(before, &stance, way) {
            mob.wander_target = None;
            mob.turn_round();
            if let Some(route) = &mut mob.route {
                route.give_up();
            }
        }
        Stance {
            position: mob.position,
            velocity: mob.velocity,
            on_ground: mob.on_ground,
        } = stance;
        mob.mind.has_stepped(mob.on_ground);
    }

    pub(super) fn is_monster_solid(&self, x: i32, y: i32, z: i32) -> bool {
        let Some(state) = self.store.block(x, y, z) else {
            return false;
        };
        if matches!(
            self.source.tables.kind(state),
            Some(StateKind::Air | StateKind::Fluid)
        ) {
            return false;
        }
        self.source
            .tables
            .state_name(state)
            .is_none_or(|n| !is_passable_block(n))
    }

    /// Whether the sun shines on a mob at `pos`.
    pub(super) fn is_in_sunlight(&self, pos: [f64; 3]) -> bool {
        if SUNLESS.contains(&(self.day_time % TICKS_PER_DAY)) {
            return false;
        }
        let x = pos[0].floor() as i32;
        let z = pos[2].floor() as i32;
        let start_y = (pos[1] + 2.0).floor() as i32;
        for y in start_y..MAX_Y.min(start_y + 48) {
            if self.is_monster_solid(x, y, z) {
                return false;
            }
        }
        true
    }

    /// What a monster leaves that died `at` a place.
    fn drop_monster_loot(&mut self, kind: MonsterKind, reward: u32, death: Death, at: [f64; 3]) {
        if !self.game_rules.is_on(GameRule::MobDrops) {
            return;
        }
        if death.by_player {
            self.spawn_xp_orbs(at, reward);
        }
        let tables = self.loot.as_ref();
        let Some(table) = tables.and_then(|tables| tables.entity(kind.entity_id_name())) else {
            return;
        };
        for drop in table.roll_drops(&mut Context::of_death(death, &mut self.random)) {
            if let Some(stack) = self.stack_of(drop) {
                self.spawn_entity_drop(stack, at);
            }
        }
    }

    /// Lets some of what a monster held and wore fall.
    fn drop_gear(&mut self, gear: &Gear, by_player: bool, at: [f64; 3]) {
        if self.game_rules.is_on(GameRule::MobDrops) {
            for stack in self.drops_of_gear(gear, by_player) {
                self.spawn_entity_drop(stack, at);
            }
        }
    }

    /// The item that `drop` stands for.
    fn stack_of(&self, drop: Loot) -> Option<ItemStack> {
        let smelted = self
            .recipes
            .as_ref()
            .filter(|_| drop.is_smelted)
            .and_then(|recipes| recipes.smelt(FurnaceKind::Furnace, &drop.item))
            .map(|recipe| recipe.result_id.clone());
        let item = smelted.unwrap_or(drop.item);
        let max = self.items.max_stack(&item)?;
        let count = u16::try_from(drop.count).ok()?.min(max);
        let stack = ItemStack::try_new(item, count, max).ok()?;
        match drop.potion {
            Some(potion) => {
                let components = stack.components().clone().with_potion(potion).ok()?;
                stack.with_components(components).ok()
            }
            None => Some(stack),
        }
    }

    /// Tells viewers of the monsters. What changed between two ticks is told before they step.
    pub(super) fn track_monsters(&mut self, pass: Pass) {
        let types = self.monster_types;
        for mob in self.monsters.values_mut() {
            let is_changed = mob.mind.jolted || mob.meta_dirty;
            if !pass.tells(is_changed && mob.mind.told.is_some()) {
                continue;
            }
            let Some(entity_type) = types.get(mob.kind).and_then(|t| i32::try_from(t).ok()) else {
                continue;
            };
            let pose = mob.pose();
            let tick = pass.tick(self.tick);
            let hurry = Hurry::of(std::mem::take(&mut mob.mind.jolted), mob.meta_dirty);
            let told = mob.mind.told.get_or_insert_with(|| Told::new(&pose, tick));
            let mut news = told.news(&pose, tick, hurry);
            if std::mem::take(&mut mob.meta_dirty) {
                put_before_head(&mut news, monster_metadata_packet(mob));
            }
            let held = mob.witch.as_mut().and_then(|witch| {
                let drinks = witch.drinks();
                let drink = drinks.and_then(|potion| bottle_of(&self.items, DRINK, potion));
                let packet = drink_packet(mob.entity_id, &drink, &self.ids, &self.dynamic_ids);
                if std::mem::take(&mut witch.changed) {
                    news.extend(packet.clone());
                }
                packet.filter(|_| drink.is_some())
            });
            if std::mem::take(&mut mob.gear.hat_changed) {
                let hat = [mob.gear.hat_now()];
                let id = mob.entity_id;
                news.extend(set_equipment_packet(id, &hat, &self.ids, &self.dynamic_ids));
            }
            let emerges = mob
                .vermin
                .as_mut()
                .is_some_and(|vermin| std::mem::take(&mut vermin.emerges));
            let news: Vec<_> = news.into_iter().map(Arc::new).collect();
            mob.shown = mob.exposure;
            mob.swell_changed = false;
            mob.looked_angry = mob.is_angry;
            mob.bow_changed = false;
            mob.turning.changed = false;
            if let Some(ender) = &mut mob.ender {
                ender.changed = false;
            }
            let id = mob.entity_id;
            let seen_at = (mob.position, range_of_monster(mob.kind));
            show(&mut self.players, id, seen_at, &news, || {
                let worn = mob.gear.entries();
                let worn = set_equipment_packet(id, &worn, &self.ids, &self.dynamic_ids);
                let gear = worn.into_iter().chain(held.clone());
                let mut packets = monster_spawn_packets(mob, entity_type, gear).unwrap_or_default();
                if emerges {
                    packets.push(monster_event(id, ENTITY_EVENT_POOF));
                }
                packets
            });
        }
    }

    fn remove_monster_for_viewers(&mut self, entity_id: i32) {
        let pkt = Arc::new(remove_entity(entity_id));
        for viewer in self.players.values_mut() {
            if viewer.seen.remove(&entity_id) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&pkt)));
            }
        }
    }

    fn broadcast_monster_event(&self, entity_id: i32, status: u8) {
        let pkt = Arc::new(monster_event(entity_id, status));
        for viewer in self.players.values() {
            if viewer.seen.contains(&entity_id) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&pkt)));
            }
        }
    }

    pub(super) fn play_monster_sound(
        &mut self,
        pos: [f64; 3],
        sound: &str,
        volume: f32,
        pitch: f32,
    ) {
        self.play_sound(SoundSource::Hostile, pos, sound, volume, pitch);
    }
}

#[cfg(test)]
mod tests;
