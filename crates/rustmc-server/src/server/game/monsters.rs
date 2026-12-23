//! Hostile monsters: zombies, skeletons, spiders with their relatives (`kinds`)
//! and creepers, with
//! chasing AI, melee & ranged bow attacks, spider wall climbing & daylight
//! neutrality, undead sunlight burning, creeper fuse & block-breaking explosions,
//! natural night spawning, despawning (`despawn`), and vanilla loot + XP drops.
//!
//! Why: Survival gameplay needs genuine nighttime danger and combat loops with
//! distinct mob behaviors, armor/shield counterplay, and loot rewards.
//! Done: `MonsterKind`, `MonsterTypeIds`, `Monster`; zombie melee chase;
//! skeleton bow equipment + shooting (`archer`) + retreat; spider daylight
//! neutrality + provocation + vertical wall
//! climbing; creeper silent approach + 30-tick swell/cancel fuse + `EXPLODE`
//! (`36`) packet (what it does: `explosion`); natural night spawning
//! (`24..48` blocks), despawning far from players or on Peaceful;
//! player melee attacks with knockback, hurt frames, death animation, vanilla
//! loot, and `5 XP` orb drops.
//! Kept in the world's entity files (`entity_files`). What the world does to
//! them, sunlight among it: `harm::mobs`.
//! Whom they hunt and how they come near: `hunt`.
//! TODO: mob heads that charged creepers leave, monsters that ride others, and cave
//! block-light spawning during daytime.
//!
//! Sources: entity type IDs (`zombie=154`, `skeleton=118`, `spider=127`,
//! `creeper=32`, `arrow=6`), metadata indices (index `0` on-fire, index `9`
//! health, creeper index `16` swell), `Set Equipment` (`104`), `Explode` (`36`),
//! and `entity.*` sound IDs measured live on Official Java 26.3
//! (`docs/PROVENANCE.md`); minecraft.wiki `Zombie`, `Skeleton`, `Spider`, `Creeper`.

mod afflict;
mod archer;
mod despawn;
mod hunt;
mod kinds;
mod packets;
mod persist;
mod shearing;
mod species;
mod turning;
mod villager;

use super::game_rules::GameRule;
use std::collections::BTreeMap;
use std::sync::Arc;

use afflict::effect_of_hit;
use hunt::Hunt;
use kinds::Family;
pub use kinds::MonsterKind;
pub(super) use kinds::MonsterTypeIds;
use packets::{
    ExplodeIds, explode_packet, monster_metadata_packet, monster_spawn_packets, remove_entity,
};
pub(super) use species::Monster;
use turning::Turning;
use villager::Villager;

use super::animals::{
    ATTACK_REACH, BODY_TURN, DEATH_REMOVE_TICKS, ENTITY_EVENT_DEATH, PUNCH, is_passable_block,
};
use super::arrows::Shot;
use super::combat::{Difficulty, SoundSource, damage_after_armor};
use super::entity_files::{ChunkPos, Kept};
use super::explosion::blast::Blast;
use super::harm::{EASY_DROP, Exposure, Protection, Source, drop_dared};
use super::health::{Cause, takes_damage};
use super::mobs::{
    Gaze, Look, Mind, STEP_VOLUME, Told, knocked, pitch, show, turned, wander_off, yaw_along,
};
use super::stride::{Legs, Stance, made_no_way};
use super::{Game, TICKS_PER_DAY};
use crate::chunk_adapter::StateKind;
use crate::item::ItemStack;
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::loot::{Context, Death, Loot};
use crate::net::crypto::random_bytes;
use crate::net::framing::Packet;
use crate::recipes::FurnaceKind;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::join::GameMode;
use crate::server::world::column::MAX_Y;
use crate::server::world::view::chunk_of;
use crate::storage::mobs::SavedMob;
use crate::storage::nbt::Tag;

/// Players closer than this are told of an explosion.
const EXPLOSION_SEEN_WITHIN: f64 = 64.0;

/// Ticks a monster stays angry at players after one hurt it.
const PROVOKED_TICKS: u32 = 600;
/// Ticks after a blow by a player in which its death counts as theirs.
const REMEMBERED_TICKS: u32 = 100;
/// How far monsters see who they look at.
const LOOK_RANGE: f64 = 8.0;
/// How near a place a monster is there.
const REACHED: f64 = 0.4;
const MELEE_COOLDOWN_TICKS: u32 = 20;
/// Ticks for which one steps up to its prey with a hit. Spiders, which are
/// faster, do so for a shorter time.
const STEP_UP_TICKS: u32 = 5;
const SPIDER_STEP_UP_TICKS: u32 = 3;
const CREEPER_FUSE_TICKS: u32 = 30;
const CREEPER_IGNITE_RANGE: f64 = 3.0;
const CREEPER_CANCEL_RANGE: f64 = 7.0;
const HISS_PITCH: f32 = 0.5;
/// Ticks a monster is silent at least between two calls.
const SILENCE: u32 = 80;
const CREEPER_EXPLOSION_RADIUS: f32 = 3.0;
/// How much farther the explosion of a charged creeper reaches.
const CHARGED_FACTOR: f32 = 2.0;
/// How far a monster without a target looks for a way.
const WANDER_RANGE: f64 = 16.0;
const HOSTILE_XP_REWARD: u32 = 5;

/// What a young one leaves instead.
const YOUNG_XP_REWARD: u32 = 12;
/// The chance that a new zombie is a young one.
const YOUNG_CHANCE: f32 = 0.05;

/// The kinds that appear by themselves.
/// TODO: which appear where, from the biome data.
const SPAWNED: [MonsterKind; 4] = [
    MonsterKind::Zombie,
    MonsterKind::Skeleton,
    MonsterKind::Spider,
    MonsterKind::Creeper,
];
const NATURAL_HOSTILE_CAP: usize = 24;
const NATURAL_HOSTILE_INTERVAL: u64 = 100;

/// The part of a day in which the sun does not burn monsters.
const SUNLESS: std::ops::Range<u64> = 12_542..23_460;
/// The most light of the sky in which monsters come.
const SPAWN_LIGHT: u8 = 7;
/// Spiders leave players alone in more light than this.
const SPIDER_LIGHT: u8 = 11;

impl Game {
    /// Spawns a hostile monster at `position`. Blocked on `Difficulty::Peaceful`.
    pub(super) fn spawn_monster(&mut self, kind: MonsterKind, position: [f64; 3]) -> Option<i32> {
        if self.difficulty == Difficulty::Peaceful {
            return None;
        }
        self.monster_types.get(kind)?;
        let mut uuid = [0u8; 16];
        random_bytes(&mut uuid).ok()?;
        let yaw = (self.random.next_double() * 360.0 - 180.0) as f32;
        let name = kind.entity_id_name();
        let mut mob = SavedMob::new(name, uuid, position, yaw, kind.max_health());
        if kind.has_young() && self.random.next_float() < YOUNG_CHANCE {
            mob.other.insert(persist::YOUNG.to_owned(), Tag::Byte(1));
        }
        if kind == MonsterKind::ZombieVillager {
            self.new_villager(position).write(&mut mob.other);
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
        mob: SavedMob,
        saved_in: Option<ChunkPos>,
    ) -> Option<i32> {
        if self.difficulty == Difficulty::Peaceful {
            return None;
        }
        let entity_id = self.take_entity_id();
        let exposure = Exposure::of_mob(&mob.other, mob.placed.position[1]);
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
            attack_cooldown: 10,
            dying_ticks: None,
            exposure,
            shown: exposure,
            swelling: false,
            swell_changed: false,
            bow_ticks: None,
            bow_changed: false,
            fuse_ticks: 0,
            is_charged: is_set(persist::POWERED),
            is_sheared: kind == MonsterKind::Bogged && is_set(persist::SHEARED),
            is_young: kind.has_young() && is_set(persist::YOUNG),
            villager: (kind == MonsterKind::ZombieVillager).then(|| Villager::read(&mob.other)),
            turning: Turning::of(kind, &mob.other),
            provoked_ticks: 0,
            hunt: Hunt::new(kind),
            is_angry: false,
            looked_angry: false,
            left_alone_ticks: 0,
            wander_target: None,
            route: None,
            mind: Mind {
                look: Look::along(mob.yaw),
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

    /// Handles player melee attack on a hostile monster. Returns `true` if
    /// `entity_id` belongs to a monster.
    pub(super) fn try_attack_monster(&mut self, id: ConnectionId, entity_id: i32) -> bool {
        if !self.monsters.contains_key(&entity_id) {
            return false;
        }
        let Some(player) = self.players.get(&id) else {
            return true;
        };
        if player.health.dead || player.game_mode == GameMode::Spectator {
            return true;
        }
        let attacker_eid = player.entity_id;
        let attacker_pos = player.position;
        let eye = super::reach::eye_position(player.position, player.sneaking);
        let damage = player.blow_damage();
        let Some(mob) = self.monsters.get_mut(&entity_id) else {
            return true;
        };
        if !mob.is_alive()
            || !mob.protection.lets_through(damage)
            || mob.distance_sq_to_eye(eye) > ATTACK_REACH * ATTACK_REACH
        {
            return true;
        }
        self.strike_monster(entity_id, damage, (attacker_eid, attacker_pos), PUNCH, true);
        true
    }

    /// Hurts a monster by a blow from `attacker`, which pushes it with `force`.
    /// Returns whether it hurt; a player makes it angry and gets experience.
    pub(super) fn strike_monster(
        &mut self,
        entity_id: i32,
        damage: f32,
        (attacker, from): (i32, [f64; 3]),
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
        }
        if mob.protection.is_over() {
            mob.velocity = knocked(mob.velocity, from, pos, force);
        }
        let source = Source::Creature { id: attacker, from };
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
        let (mut damage, fresh) = mob.protection.take(damage, &source)?;
        let armor_helps = match source {
            Source::Creature { .. } => true,
            Source::World(hazard) => hazard.armor_helps(),
        };
        if armor_helps {
            damage = damage_after_armor(damage, mob.kind.armor(), 0.0);
        }
        mob.health = (mob.health - damage).max(0.0);
        mob.left_alone_ticks = 0;
        if fresh && matches!(source, Source::Creature { .. }) {
            mob.on_ground = false;
            mob.mind.jolted = true;
        }
        mob.meta_dirty = true;

        let killed = mob.health <= 0.0;
        let pos = mob.position;
        let (kind, is_young) = (mob.kind, mob.is_young);
        let eyes = mob.eyes();
        let death = Death {
            by_player: mob.provoked_ticks > PROVOKED_TICKS - REMEMBERED_TICKS,
            burns: mob.exposure.is_burning(),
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
            Source::Creature { id, from } if fresh => {
                let hurt_yaw = (from[0] - pos[0]).atan2(pos[2] - from[2]).to_degrees() as f32;
                self.broadcast_monster_damage(entity_id, id, hurt_yaw);
            }
            Source::World(hazard) if fresh => {
                self.broadcast_world_damage(None, entity_id, hazard);
            }
            _ => {}
        }
        let in_water = self.is_wet_at(eyes);
        let high = pitch(is_young, &mut self.random);
        if killed {
            self.play_monster_sound(pos, kind.death_sound(in_water), 1.0, high);
            self.broadcast_monster_event(entity_id, ENTITY_EVENT_DEATH);
            self.drop_monster_loot((kind, is_young), death, pos);
        } else if fresh {
            self.play_monster_sound(pos, kind.hurt_sound(in_water), 1.0, high);
        }
        Some(killed)
    }

    /// Hurts and pushes a monster in an explosion. It leaves no experience.
    pub(super) fn blast_monster(&mut self, id: i32, damage: f32, push: [f64; 3], blast: &Blast) {
        let Some(mob) = self.monsters.get_mut(&id).filter(|mob| mob.is_alive()) else {
            return;
        };
        for (speed, push) in mob.velocity.iter_mut().zip(push) {
            *speed += push;
        }
        mob.on_ground = false;
        mob.mind.jolted = true;
        let source = Source::Creature {
            id: blast.source,
            from: blast.center,
        };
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
        self.maybe_spawn_natural_monster();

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
        let mut melee_hits: Vec<(ConnectionId, i32, [f64; 3], MonsterKind)> = Vec::new();
        let mut shots: Vec<Shot> = Vec::new();
        let mut explosions: Vec<(i32, [f64; 3])> = Vec::new();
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
                    to_remove.push(eid);
                    continue;
                }
                mob.dying_ticks = Some(left - 1);
                self.monsters.insert(eid, mob);
                continue;
            }

            mob.protection.tick();
            mob.attack_cooldown = mob.attack_cooldown.saturating_sub(1);
            mob.provoked_ticks = mob.provoked_ticks.saturating_sub(1);
            if mob.kind.ambient_sound(false).is_some()
                && mob.mind.voice.calls(SILENCE, &mut self.random)
                && let Some(call) = mob.kind.ambient_sound(self.is_wet_at(mob.eyes()))
            {
                let high = pitch(mob.is_young, &mut self.random);
                sounds.push((mob.position, call, 1.0, high));
            }

            let prey = self.prey_of(&mut mob, &targets, night);
            let deepest = if prey.is_some() {
                drop_dared(mob.health, mob.kind.max_health())
            } else {
                EASY_DROP
            };
            let mut way = [0.0; 2];
            // Whether the way it goes was already checked for dangers.
            let mut is_checked = false;
            // Whether it goes sideways or back, with its face to the target.
            let mut faces = None;
            mob.hunt.hurries = false;
            if let Some(prey) = prey {
                mob.wander_target = None;
                mob.mind.look.start(Gaze::Place(prey.eyes()), 1);
                let mut comes = true;
                match mob.kind.family() {
                    Family::Zombie | Family::Spider => {
                        let reaches = mob.reaches(prey.feet);
                        if reaches && mob.attack_cooldown == 0 && mob.hunt.sees {
                            mob.attack_cooldown = MELEE_COOLDOWN_TICKS;
                            melee_hits.push((prey.id, eid, mob.position, mob.kind));
                        }
                        // It steps up to its prey with each hit, and is pushed
                        // back until the next. Behind a corner it walks on.
                        let since = MELEE_COOLDOWN_TICKS - mob.attack_cooldown;
                        let steps_up = if mob.kind.family() == Family::Spider {
                            SPIDER_STEP_UP_TICKS
                        } else {
                            STEP_UP_TICKS
                        };
                        comes = !reaches || !mob.hunt.sees || since < steps_up;
                        mob.leap(&prey, &mut self.random);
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
                        shots.extend(self.aim_bow(&mut mob, prey.id, prey.distance));
                    }
                    Family::Creeper => {
                        if !mob.swelling && prey.distance <= CREEPER_IGNITE_RANGE {
                            mob.swelling = true;
                            mob.swell_changed = true;
                            mob.meta_dirty = true;
                            sounds.push((
                                mob.position,
                                "minecraft:entity.creeper.primed",
                                1.0,
                                HISS_PITCH,
                            ));
                        } else if mob.swelling && prey.distance > CREEPER_CANCEL_RANGE {
                            mob.swelling = false;
                            mob.swell_changed = true;
                            mob.meta_dirty = true;
                        }
                        if mob.swelling {
                            comes = false;
                            mob.fuse_ticks += 1;
                            if mob.fuse_ticks >= CREEPER_FUSE_TICKS {
                                self.entity_work.note_gone(eid, &mut mob);
                                explosions.push((eid, mob.position));
                                continue; // creeper consumed by explosion
                            }
                        } else {
                            mob.fuse_ticks = mob.fuse_ticks.saturating_sub(1);
                        }
                    }
                }
                if comes {
                    let who = mob.traveller(mob.pace(true), deepest, mob.kind.chase_range());
                    let step = self.step_towards(&mut mob.route, &who, prey.feet);
                    (way, is_checked) = (step.by, step.is_checked);
                } else if faces.is_none() {
                    let [dx, dz] = [0, 2].map(|axis| prey.feet[axis] - mob.position[axis]);
                    faces = yaw_along([dx, dz]);
                }
            } else {
                mob.lower_bow();
                // Cancel swelling if target vanished.
                if mob.swelling {
                    mob.swelling = false;
                    mob.swell_changed = true;
                    mob.meta_dirty = true;
                }
                mob.fuse_ticks = mob.fuse_ticks.saturating_sub(1);
                if let Some(target) = mob.wander_target {
                    let dx = target[0] - mob.position[0];
                    let dz = target[1] - mob.position[2];
                    if dx.hypot(dz) < REACHED {
                        mob.wander_target = None;
                    } else {
                        let goal = [target[0], mob.position[1], target[1]];
                        let who = mob.traveller(mob.pace(false), deepest, WANDER_RANGE);
                        let step = self.step_towards(&mut mob.route, &who, goal);
                        (way, is_checked) = (step.by, step.is_checked);
                        if step.is_stuck {
                            mob.wander_target = None;
                        }
                    }
                } else {
                    mob.wander_target = wander_off(mob.position, &mut self.random);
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
            let heading = faces.or_else(|| yaw_along(way));
            mob.show_anger();
            if let Some(yaw) = heading {
                mob.yaw = turned(mob.yaw, yaw, BODY_TURN);
            }
            let (eyes, walks) = (mob.eyes(), heading.is_some());
            let head = (mob.yaw, &mut mob.pitch);
            self.look_around(&mut mob.mind, eyes, head, (LOOK_RANGE, walks));

            let before = mob.position;
            self.step_monster_physics(&mut mob, way);
            let [dx, dz] = [0, 2].map(|axis| mob.position[axis] - before[axis]);
            if let Some(step) = mob.kind.step_sound()
                && mob.on_ground
                && mob.mind.voice.steps(dx.hypot(dz))
            {
                sounds.push((mob.position, step, STEP_VOLUME, 1.0));
            }
            let next = mob.chunk();
            if !self.store.is_loaded(next) {
                // It waits at the edge until there is ground to step on.
                mob.position = before;
            } else if next != chunk {
                self.entity_work.note_crossing(eid, chunk, next);
            }
            stepped.push((eid, before));
            self.monsters.insert(eid, mob);
        }
        self.harm_mobs(&stepped);

        for (player, eid, pos, kind) in melee_hits {
            let damage = kind.melee_damage(difficulty);
            let cause = Cause::Mob(kind.display_name());
            let hurt = self.damage_player_from_entity(player, damage, eid, pos, None, cause);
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
        for (eid, pos) in explosions {
            self.remove_monster_for_viewers(eid);
            self.detonate_creeper(eid, pos);
        }
        for (pos, sound, vol, pitch) in sounds {
            self.play_monster_sound(pos, sound, vol, pitch);
        }
        for eid in to_remove {
            self.remove_monster_for_viewers(eid);
        }

        self.track_monsters();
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

    fn detonate_creeper(&mut self, creeper_eid: i32, center: [f64; 3]) {
        let charged = self
            .monsters
            .get(&creeper_eid)
            .is_some_and(|mob| mob.is_charged);
        let factor = if charged { CHARGED_FACTOR } else { 1.0 };
        let radius = CREEPER_EXPLOSION_RADIUS * factor;
        let (block_count, pushed) = self.explode(&Blast {
            center,
            power: radius,
            source: creeper_eid,
            source_name: "Creeper",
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

    fn step_monster_physics(&mut self, mob: &mut Monster, way: [f64; 2]) {
        let (half_width, height) = mob.bounds();
        let legs = Legs {
            half_width,
            height,
            flaps: false,
            floats: mob.kind.floats(),
            hurries: mob.hunt.hurries,
            climbs: mob.kind.climbs(),
        };
        let before = mob.position;
        let mut stance = Stance {
            position: mob.position,
            velocity: mob.velocity,
            on_ground: mob.on_ground,
        };
        let knocked = mob.protection.is_knocked();
        if self.stride_in_world(&mut stance, legs, way, knocked)
            && made_no_way(before, &stance, way)
        {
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

    fn maybe_spawn_natural_monster(&mut self) {
        if self.tick == 0
            || !self.tick.is_multiple_of(NATURAL_HOSTILE_INTERVAL)
            || !self.game_rules.is_on(GameRule::SpawnMobs)
            || !self.game_rules.is_on(GameRule::SpawnMonsters)
            || !(self.weather.is_thundering() || self.sky_light() <= SPAWN_LIGHT)
            || self.monsters.len() >= NATURAL_HOSTILE_CAP
            || self.players.is_empty()
        {
            return;
        }
        let Some(anchor) = self.players.values().next().map(|p| p.position) else {
            return;
        };
        let kind = SPAWNED[(self.random.next_int() as usize) % SPAWNED.len()];
        let angle = self.random.next_double() * std::f64::consts::TAU;
        let dist = 24.0 + self.random.next_double() * 24.0;
        let x = (anchor[0] + angle.cos() * dist).floor() as i32;
        let z = (anchor[2] + angle.sin() * dist).floor() as i32;
        let base_y = anchor[1].floor() as i32;
        for y in (base_y - 8..=base_y + 8).rev() {
            if self.is_monster_solid(x, y, z)
                && !self.is_monster_solid(x, y + 1, z)
                && !self.is_monster_solid(x, y + 2, z)
            {
                let _ = self.spawn_monster(
                    kind,
                    [f64::from(x) + 0.5, f64::from(y + 1), f64::from(z) + 0.5],
                );
                break;
            }
        }
    }

    /// What a monster leaves that died at `pos`.
    fn drop_monster_loot(
        &mut self,
        (kind, is_young): (MonsterKind, bool),
        death: Death,
        pos: [f64; 3],
    ) {
        if !self.game_rules.is_on(GameRule::MobDrops) {
            return;
        }
        let at = [pos[0], pos[1] + 0.5, pos[2]];
        if death.by_player {
            let reward = if is_young {
                YOUNG_XP_REWARD
            } else {
                HOSTILE_XP_REWARD
            };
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
        if kind.bow().is_some()
            && death.by_player
            && let Some(bow) = self.dropped_bow()
        {
            self.spawn_entity_drop(bow, at);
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

    fn track_monsters(&mut self) {
        let types = self.monster_types;
        let bow_id = self.ids.item_id("minecraft:bow");
        for mob in self.monsters.values_mut() {
            let Some(entity_type) = types.get(mob.kind).and_then(|t| i32::try_from(t).ok()) else {
                continue;
            };
            let chunk = chunk_of(mob.position[0], mob.position[2]);
            let pose = mob.pose();
            let tick = self.tick;
            let jolted = std::mem::take(&mut mob.mind.jolted);
            let told = mob.mind.told.get_or_insert_with(|| Told::new(&pose, tick));
            let mut news = told.news(&pose, tick, jolted);
            if std::mem::take(&mut mob.meta_dirty) {
                news.push(monster_metadata_packet(mob));
            }
            let news: Vec<_> = news.into_iter().map(Arc::new).collect();
            mob.shown = mob.exposure;
            mob.swell_changed = false;
            mob.looked_angry = mob.is_angry;
            mob.bow_changed = false;
            mob.turning.changed = false;
            let id = mob.entity_id;
            show(&mut self.players, id, chunk, &news, || {
                monster_spawn_packets(mob, entity_type, bow_id).unwrap_or_default()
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
        let mut body = Vec::with_capacity(5);
        body.extend(entity_id.to_be_bytes());
        body.push(status);
        let pkt = Arc::new(Packet {
            id: clientbound::ENTITY_EVENT,
            body,
        });
        for viewer in self.players.values() {
            if viewer.seen.contains(&entity_id) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&pkt)));
            }
        }
    }

    fn broadcast_monster_damage(&self, entity_id: i32, attacker_eid: i32, hurt_yaw: f32) {
        let mut dmg_body = Vec::new();
        put_varint(entity_id as u32, &mut dmg_body);
        put_varint(0, &mut dmg_body);
        put_varint((attacker_eid + 1) as u32, &mut dmg_body);
        put_varint((attacker_eid + 1) as u32, &mut dmg_body);
        dmg_body.push(0);
        let dmg = Arc::new(Packet {
            id: clientbound::DAMAGE_EVENT,
            body: dmg_body,
        });

        let mut hurt_body = Vec::new();
        put_varint(entity_id as u32, &mut hurt_body);
        hurt_body.extend(hurt_yaw.to_be_bytes());
        let hurt = Arc::new(Packet {
            id: clientbound::HURT_ANIMATION,
            body: hurt_body,
        });
        for viewer in self.players.values() {
            if viewer.seen.contains(&entity_id) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&dmg)));
                viewer.handle.send(Outgoing::Shared(Arc::clone(&hurt)));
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
