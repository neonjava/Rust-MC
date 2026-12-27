//! Passive animals: cow (`minecraft:cow`), pig (`minecraft:pig`), sheep
//! (`minecraft:sheep`), and chicken (`minecraft:chicken`) with species-specific
//! AI, tempting, breeding, milking, shearing, dyeing, grass grazing, egg laying,
//! slow-fall wing flapping, adult-only loot drops, and restart persistence.
//!
//! Why: a living Overworld needs the full farm-animal loop (food, wool, leather,
//! feathers, eggs, breeding herds that survive server restarts) built on one
//! shared entity lifecycle and AABB physics engine.
//! Done: `cow`, `pig`, `sheep`, and `chicken` spawn/track/remove per viewer
//! chunk; young ones that follow the grown (`family`); sheep that eat grass
//! (`graze`); AABB walking, 1-block ledge jumping, water buoyancy, chicken
//! slow-fall; species food tempting and same-species breeding into baby mobs;
//! cow bucket milking; sheep shearing, 16-color dyeing, and grass grazing wool
//! regrowth; chicken periodic egg laying; `serverbound::ATTACK` damage,
//! knockback, panic, death animation, and vanilla adult-only loot drops;
//! cats and ocelots (`cats`), wolves (`wolves`, `pack`), what both have in
//! common (`pets`), rabbits (`rabbits`), foxes (`foxes`, `pounce`), goats (`goats`,
//! `ram`, `vault`) and armadillos (`armadillos`);
//! natural passive spawning; spawn eggs & `/summon`; kept in the world's entity files
//! (`entity_files`). Only animals somebody sees move.
//! What the world does to them, and how they keep clear of it: `harm::mobs`.
//! TODO: pig saddling/carrot-on-a-stick riding, looting enchantments.
//!
//! Sources: entity type IDs (`cow=30`, `pig=101`, `sheep=114`, `chicken=26`),
//! `Set Entity Data` metadata bytes (health, `is_baby` index 16, sheep wool
//! byte index 18), `serverbound::INTERACT`/`ATTACK`, `Entity Event 3/10/18`,
//! `Damage Event`, and `entity.*` sound IDs were verified live on Official Java
//! 26.3 (`docs/PROVENANCE.md`); vanilla loot bounds from
//! `data/minecraft/loot_table/entities/{cow,pig,sheep,chicken}.json`;
//! minecraft.wiki `Cow`, `Pig`, `Sheep`, `Chicken`.

mod armadillos;
mod cats;
mod family;
mod foxes;
mod goats;
mod graze;
mod nap;
mod pack;
mod packets;
mod persist;
mod pets;
pub(super) mod physics;
mod pounce;
mod prowl;
mod rabbits;
mod ram;
mod species;
mod vault;
mod wolves;

use super::game_rules::GameRule;
use std::collections::BTreeMap;
use std::sync::Arc;

use foxes::Fox;
use goats::Goat;
pub(super) use pack::Blow;
use packets::{
    animal_metadata_packet, animal_spawn_packets, decode_attack, decode_interact, remove_entity,
};
pub(super) use physics::is_passable_block;
pub(super) use species::{Animal, AnimalTypeIds};
pub use species::{AnimalKind, dye_color_of, wool_item_of};
use species::{Doing, VoiceType};
use wolves::Wolf;

use super::Game;
use super::combat::SoundSource;
use super::entity_files::{ChunkPos, Kept};
use super::explosion::blast::Blast;
use super::harm::{EASY_DROP, Exposure, Protection, Source};
use super::mobs::{
    Gaze, Habits, Look, Mind, STEP_VOLUME, Told, ahead, between, flight_from, knocked, pitch, show,
    turned, yaw_along,
};
use super::paths::Aim;
use super::reach::EYE_HEIGHT;
use super::stride::{Legs, Stance, made_no_way};
use super::tracking::range_of_animal;
use crate::chunk_adapter::StateKind;
use crate::item::ItemStack;
use crate::java_packets::play::clientbound;
use crate::net::crypto::random_bytes;
use crate::net::framing::Packet;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::join::GameMode;
use crate::storage::mobs::SavedMob;
use crate::world::inventory::OFF_HAND_SLOT;

/// Growth duration of a newly bred baby animal in ticks (20 minutes).
pub const BABY_AGE_TICKS: i32 = -24_000;
/// Duration of love mode after feeding (30 seconds).
pub const LOVE_DURATION_TICKS: u32 = 600;
/// Cooldown after breeding before an adult can breed again (5 minutes).
pub const BREED_COOLDOWN_TICKS: u32 = 6_000;
/// Delay between death (`health <= 0`) and entity removal (1 second).
pub const DEATH_REMOVE_TICKS: u32 = 20;
/// Ticks a pair spends on finding together before there is a young one.
pub const MATE_COMPLETE_TICKS: u32 = 60;
/// Minimum/range ticks between chicken egg lays (5..=10 minutes).
const EGG_LAY_MIN_TICKS: u32 = 6_000;
const EGG_LAY_RANGE_TICKS: u32 = 6_000;

/// Distance within which an animal follows a player holding its food.
pub const TEMPT_RANGE: f64 = 10.0;
const TEMPT_STOP_RANGE: f64 = 2.5;
/// Distance within which an animal in love seeks a same-species mate.
pub const BREED_SEARCH_RANGE: f64 = 12.0;
const BREED_MATE_RANGE: f64 = 1.8;
/// How near the two have to be when their time is over.
const BREED_DONE_RANGE: f64 = 3.0;
/// Maximum eye-to-animal distance for `INTERACT`.
pub const INTERACT_REACH: f64 = 4.5;

/// Ticks without a push between two legs of a flight, after the one in which it arrived.
const FLIGHT_HALTS: u32 = 2;
/// How near a place an animal is there.
const REACHED: f64 = 0.35;
/// The most a body turns in one tick, in degrees.
pub(super) const BODY_TURN: f32 = 90.0;
/// How hard a player's fist pushes a mob.
pub(super) const PUNCH: f64 = 0.4;

/// Entity Event status bytes verified live on Official 26.3.
pub const ENTITY_EVENT_DEATH: u8 = 3;
pub const ENTITY_EVENT_SHEEP_EAT: u8 = 10;
pub const ENTITY_EVENT_LOVE_HEARTS: u8 = 18;

/// In one of how many calls a tame cat purrs.
const PURRS_SELDOM: u32 = 4;
/// One of how many rabbits that a player kills leaves a foot.
const FEET_SELDOM: u32 = 10;
/// In one of how many calls at night, far from players, a fox screeches.
const SCREECHES_SELDOM: u32 = 10;
/// In one of how many calls a wolf pants or whines.
const PANTS_SELDOM: u32 = 3;
/// How far a young animal sees grown ones, sideways and up, and how near it
/// comes.
const FAMILY_RANGE: [f64; 2] = [8.0, 4.0];
const FAMILY_NEAR: f64 = 3.0;

/// Maximum naturally spawned passive animals kept per loaded world.
const NATURAL_ANIMAL_CAP: usize = 20;
const NATURAL_SPAWN_INTERVAL: u64 = 200;

/// Whose voice is heard: its kind, its voice type and whether it is young.
type Speaker = (AnimalKind, VoiceType, bool);

impl Game {
    /// Spawns a passive animal at `position`. Returns the new entity ID, or
    /// `None` if that species is not in the loaded entity-type registry.
    pub(super) fn spawn_animal(
        &mut self,
        kind: AnimalKind,
        position: [f64; 3],
        baby: bool,
        wool_color: Option<u8>,
    ) -> Option<i32> {
        self.animal_types.get(kind)?;
        let mut uuid = [0u8; 16];
        random_bytes(&mut uuid).ok()?;
        let yaw = (self.random.next_double() * 360.0 - 180.0) as f32;
        let color = wool_color.unwrap_or_else(|| {
            if kind == AnimalKind::Sheep {
                self.natural_sheep_color()
            } else {
                0
            }
        });
        let name = kind.entity_id_name();
        let mob = SavedMob::new(name, uuid, position, yaw, kind.max_health());
        let entity_id = self.add_animal(kind, mob, None);
        if let Some(animal) = self.animals.get_mut(&entity_id) {
            animal.age = if baby { BABY_AGE_TICKS } else { 0 };
            animal.wool_color = color;
            self.entity_work.note(entity_id, animal.chunk());
        }
        self.dress_cat(entity_id);
        self.dress_wolf(entity_id);
        self.dress_rabbit(entity_id);
        self.dress_fox(entity_id);
        self.dress_goat(entity_id);
        self.dress_armadillo(entity_id);
        Some(entity_id)
    }

    /// Puts an animal into the world, new or as it was saved.
    pub(super) fn add_animal(
        &mut self,
        kind: AnimalKind,
        mob: SavedMob,
        saved_in: Option<ChunkPos>,
    ) -> i32 {
        let entity_id = self.take_entity_id();
        let exposure = Exposure::of_mob(&mob.other, mob.placed.position[1]);
        let mut animal = Animal {
            kind,
            entity_id,
            uuid: mob.placed.uuid,
            position: mob.placed.position,
            velocity: mob.placed.velocity,
            yaw: mob.yaw,
            pitch: mob.pitch,
            on_ground: mob.placed.on_ground,
            health: mob.health,
            age: 0,
            in_love_ticks: 0,
            breed_cooldown: 0,
            mate_ticks: 0,
            protection: Protection::default(),
            exposure,
            shown: exposure,
            panic_ticks: 0,
            halts: 0,
            dying_ticks: None,
            wander_target: None,
            route: None,
            wool_color: 0,
            sheared: false,
            voice_type: self.voice_of_newborn(kind),
            meal_ticks: 0,
            egg_ticks: EGG_LAY_MIN_TICKS + self.random.next_int() % EGG_LAY_RANGE_TICKS,
            cat: None,
            wolf: None,
            rabbit: None,
            fox: None,
            goat: None,
            armadillo: None,
            mind: Mind {
                look: Look::along(mob.yaw),
                ..Mind::default()
            },
            meta_dirty: false,
            charges: false,
            charged: false,
            grew_up: false,
            other: Default::default(),
            saved_in,
        };
        animal.read_tags(mob.other, |item| self.items.max_stack(item));
        self.animals.insert(entity_id, animal);
        entity_id
    }

    fn natural_sheep_color(&mut self) -> u8 {
        // Vanilla natural wool distribution: ~81.8% white, 5% black/gray/light_gray,
        // 3% brown, 0.16% pink.
        let r = self.random.next_int() % 1000;
        if r < 818 {
            0 // white
        } else if r < 868 {
            15 // black
        } else if r < 918 {
            7 // gray
        } else if r < 968 {
            8 // light_gray
        } else if r < 998 {
            12 // brown
        } else {
            6 // pink
        }
    }

    /// Handles `serverbound::INTERACT` on passive animals: feeding/breeding,
    /// cow bucket milking, sheep shearing, and sheep dyeing.
    pub(super) fn interact_entity(
        &mut self,
        id: ConnectionId,
        body: &[u8],
    ) -> Result<(), &'static str> {
        let packet = decode_interact(body).ok_or(super::blocks::MALFORMED)?;
        let Some(player) = self.players.get(&id) else {
            return Ok(());
        };
        if player.health.dead || player.game_mode == GameMode::Spectator {
            return Ok(());
        }
        let eye = super::reach::eye_position(player.position, player.sneaking);
        let slot = if packet.hand == 0 {
            player.inventory.held_slot()
        } else {
            OFF_HAND_SLOT
        };
        let held_item = player.inventory.get_slot(slot).map(|s| s.item().to_owned());
        let survival = player.game_mode == GameMode::Survival;
        let feeder = Some(player.profile.uuid);
        let feet = player.position;

        let Some(animal) = self.animals.get(&packet.entity_id) else {
            self.use_on_monster(id, slot, packet.entity_id);
            return Ok(());
        };
        if !animal.is_alive() || animal.distance_sq_to_eye(eye) > INTERACT_REACH * INTERACT_REACH {
            return Ok(());
        }
        let kind = animal.kind;
        let pos = animal.position;
        let is_baby = animal.is_baby();
        let is_rolled_up = animal.is_rolled_up();
        let voice = animal.voice_type;
        let sheared = animal.sheared;
        let wool_color = animal.wool_color;
        let can_breed = !is_baby && animal.breed_cooldown == 0 && animal.in_love_ticks == 0;

        let click = (slot, held_item.as_deref());
        if self.use_on_cat(id, click, packet.entity_id)
            || self.use_on_wolf(id, click, packet.entity_id)
            || self.brush_armadillo(id, click, packet.entity_id)
        {
            return Ok(());
        }
        let Some(item) = held_item.as_deref() else {
            return Ok(());
        };

        if kind.is_food(item) {
            if is_rolled_up {
                return Ok(());
            }
            // Goats are heard twice, as on the official server.
            let times = match kind {
                AnimalKind::Cat | AnimalKind::Armadillo => 1,
                AnimalKind::Goat => 2,
                _ => 0,
            };
            for _ in (0..times).filter(|_| can_breed || is_baby) {
                self.play_voice(pos, (kind, voice, is_baby), "eat");
            }
            if can_breed {
                if let Some(a) = self.animals.get_mut(&packet.entity_id) {
                    a.in_love_ticks = LOVE_DURATION_TICKS;
                    if let Some(fox) = &mut a.fox {
                        fox.fed_by = feeder;
                    }
                }
                self.broadcast_animal_event(packet.entity_id, ENTITY_EVENT_LOVE_HEARTS);
                if survival {
                    self.consume_player_slot(id, slot);
                }
            } else if is_baby {
                if let Some(a) = self.animals.get_mut(&packet.entity_id) {
                    let boost = ((-a.age) / 10).max(20);
                    a.age = (a.age + boost).min(0);
                    if !a.is_baby() {
                        a.grew_up = true;
                        a.meta_dirty = true;
                    }
                }
                self.broadcast_animal_event(packet.entity_id, ENTITY_EVENT_LOVE_HEARTS);
                if survival {
                    self.consume_player_slot(id, slot);
                }
            }
        } else if matches!(kind, AnimalKind::Cow | AnimalKind::Goat)
            && item == "minecraft:bucket"
            && !is_baby
        {
            let sound = match (kind, voice) {
                (AnimalKind::Cow, _) => "minecraft:entity.cow.milk",
                (_, VoiceType::Screaming) => "minecraft:entity.goat.screaming.milk",
                _ => "minecraft:entity.goat.milk",
            };
            // The client of who milks plays it itself.
            self.play_sound_to_others(SoundSource::Players, feet, sound, [1.0; 2], Some(id));
            self.give_milk_bucket(id, slot, survival);
        } else if kind == AnimalKind::Sheep && item == "minecraft:shears" && !is_baby && !sheared {
            if let Some(a) = self.animals.get_mut(&packet.entity_id) {
                a.sheared = true;
                a.meta_dirty = true;
            }
            self.play_animal_sound(pos, "minecraft:entity.sheep.shear", 1.0, 1.0);
            let wool_count = 1 + (self.random.next_int() % 3) as u16;
            let wool_name = wool_item_of(wool_color);
            self.drop_item_stack(&wool_name, wool_count, [pos[0], pos[1] + 0.8, pos[2]]);
        } else if kind == AnimalKind::Sheep
            && let Some(new_color) = dye_color_of(item)
            && !sheared
            && new_color != wool_color
        {
            if let Some(a) = self.animals.get_mut(&packet.entity_id) {
                a.wool_color = new_color;
                a.meta_dirty = true;
            }
            if survival {
                self.consume_player_slot(id, slot);
            }
        }
        if let Some(animal) = self.animals.get(&packet.entity_id) {
            self.entity_work.note(packet.entity_id, animal.chunk());
        }
        Ok(())
    }

    /// Handles `serverbound::ATTACK` on a passive animal: damage, knockback,
    /// panic, death, and adult-only drops.
    pub(super) fn attack_entity(
        &mut self,
        id: ConnectionId,
        body: &[u8],
    ) -> Result<(), &'static str> {
        let entity_id = decode_attack(body).ok_or(super::blocks::MALFORMED)?;
        let Some(player) = self.players.get(&id) else {
            return Ok(());
        };
        if player.health.dead || player.game_mode == GameMode::Spectator {
            return Ok(());
        }
        let attacker_eid = player.entity_id;
        let attacker_pos = player.position;
        let eye = super::reach::eye_position(player.position, player.sneaking);
        let (damage, reach) = (player.blow_damage(), player.blow_reach());

        let Some(animal) = self.animals.get_mut(&entity_id) else {
            if !self.try_attack_monster(id, entity_id) {
                let _ = self.try_attack_player(id, entity_id);
            }
            return Ok(());
        };
        if !animal.is_alive()
            || !animal.protection.lets_through(animal.softened(damage))
            || animal.distance_sq_to_eye(eye) > reach * reach
        {
            return Ok(());
        }

        self.strike_animal(entity_id, damage, (attacker_eid, attacker_pos), PUNCH, true);
        Ok(())
    }

    /// Hurts an animal by a blow from `attacker`, which pushes it with `force`.
    /// Returns whether it hurt; a death by a player leaves experience.
    pub(super) fn strike_animal(
        &mut self,
        entity_id: i32,
        damage: f32,
        (attacker, from): (i32, [f64; 3]),
        force: f64,
        by_player: bool,
    ) -> bool {
        let Some(animal) = self.animals.get_mut(&entity_id) else {
            return false;
        };
        if !animal.is_alive() || !animal.protection.lets_through(animal.softened(damage)) {
            return false;
        }
        let pos = animal.position;
        let grown = !animal.is_baby();
        if animal.protection.is_over() {
            if animal.armadillo.is_some() {
                // Blows throw it 1.15 blocks high and others 0.96, as if it did not fall before.
                animal.velocity[1] = 0.0;
            }
            animal.velocity = knocked(animal.velocity, from, (pos, animal.on_ground), force);
        }
        self.note_blow(attacker, entity_id);
        let source = Source::Creature { id: attacker, from };
        let killed = self.hurt_animal(entity_id, damage, source) == Some(true);
        if killed && grown && by_player && self.game_rules.is_on(GameRule::MobDrops) {
            let xp = 1 + (self.random.next_int() % 3);
            self.spawn_xp_orbs([pos[0], pos[1] + 0.5, pos[2]], xp);
            let is_rabbit = self
                .animals
                .get(&entity_id)
                .is_some_and(|one| one.rabbit.is_some());
            if is_rabbit && self.random.next_int_bounded(FEET_SELDOM) == 0 {
                self.drop_item_stack("minecraft:rabbit_foot", 1, pos);
            }
        }
        true
    }

    /// Takes health from a living animal, with its sound, look, flight and, if
    /// it is grown, drops. Returns whether it died, or `None` if an earlier hit
    /// still protected it.
    pub(super) fn hurt_animal(
        &mut self,
        entity_id: i32,
        damage: f32,
        source: Source,
    ) -> Option<bool> {
        let animal = self
            .animals
            .get_mut(&entity_id)
            .filter(|animal| animal.is_alive())?;
        let damage = animal.softened(damage);
        let (damage, fresh) = animal.protection.take(damage, &source)?;
        let is_kept_off = self.wear_wolf_armor(entity_id, damage, &source);
        let animal = self.animals.get_mut(&entity_id)?;
        if !is_kept_off {
            animal.health = (animal.health - damage).max(0.0);
        }
        let rolls = match source {
            Source::Creature { id, .. } if fresh && animal.health > 0.0 => {
                self.roll_up_from(entity_id, id)
            }
            _ => false,
        };
        let animal = self.animals.get_mut(&entity_id)?;
        match source {
            Source::Creature { .. } if fresh => {
                // Wolves bite back.
                if animal.wolf.is_some() {
                    animal.halts = between(pack::TURNS_AFTER, &mut self.random);
                } else if !rolls {
                    animal.panic_ticks = between(animal.kind.panic(), &mut self.random);
                    animal.halts = 0;
                }
                animal.mind.jolted = true;
            }
            Source::World(hazard) if hazard.scares() => {
                animal.panic_ticks = between(animal.kind.panic(), &mut self.random);
                animal.halts = 0;
                if let Some(armadillo) = &mut animal.armadillo {
                    armadillo.startle();
                }
            }
            _ => {}
        }
        if let Some(fox) = &mut animal.fox {
            fox.startle();
        }
        if let Some(goat) = &mut animal.goat {
            goat.startle();
        }
        animal.wander_target = None;
        animal.meta_dirty = true;

        let killed = animal.health <= 0.0;
        let pos = animal.position;
        let kind = animal.kind;
        let was_baby = animal.is_baby();
        let voice = (kind, animal.voice_type, was_baby);
        let is_rolled_up = animal.is_rolled_up();
        let sheared = animal.sheared;
        let wool_color = animal.wool_color;
        let burning = animal.exposure.is_burning();
        if killed {
            animal.dying_ticks = Some(DEATH_REMOVE_TICKS);
            animal.in_love_ticks = 0;
            animal.mate_ticks = 0;
        }
        if killed {
            self.entity_work.note_gone(entity_id, animal);
        } else {
            self.entity_work.note(entity_id, animal.chunk());
        }

        match source {
            Source::Creature { id, .. } if fresh => self.broadcast_blow(entity_id, id),
            Source::World(hazard) if fresh => {
                self.broadcast_world_damage(None, entity_id, hazard);
            }
            _ => {}
        }
        if killed {
            self.play_voice(pos, voice, "death");
            self.broadcast_animal_event(entity_id, ENTITY_EVENT_DEATH);
            if !was_baby && self.game_rules.is_on(GameRule::MobDrops) {
                self.drop_animal_loot(kind, wool_color, sheared, burning, pos);
            }
            let left = self.animals.get_mut(&entity_id).and_then(|animal| {
                let armor = animal.wolf.as_mut().and_then(|wolf| wolf.armor.take());
                armor.or_else(|| animal.fox.as_mut()?.mouth.take())
            });
            if let Some(left) = left {
                self.spawn_entity_drop(left, pos);
            }
        } else if fresh && !is_kept_off {
            let cry = if is_rolled_up { "hurt_reduced" } else { "hurt" };
            self.play_voice(pos, voice, cry);
            if let Some(animal) = self.animals.get_mut(&entity_id) {
                animal.mind.voice.hushes(kind.silence());
            }
        }
        Some(killed)
    }

    /// Gives a living animal health back.
    pub(super) fn heal_animal(&mut self, id: i32, amount: f32) {
        let animal = self.animals.get_mut(&id);
        if let Some(animal) = animal.filter(|animal| animal.is_alive()) {
            animal.health = (animal.health + amount).min(animal.max_health());
            animal.meta_dirty = true;
            self.entity_work.note(id, animal.chunk());
        }
    }

    /// Hurts and pushes an animal in an explosion. It leaves no experience.
    pub(super) fn blast_animal(&mut self, id: i32, damage: f32, push: [f64; 3], blast: &Blast) {
        let Some(animal) = self.animals.get_mut(&id).filter(|animal| animal.is_alive()) else {
            return;
        };
        for (speed, push) in animal.velocity.iter_mut().zip(push) {
            *speed += push;
        }
        animal.mind.jolted = true;
        let source = Source::Creature {
            id: blast.source,
            from: blast.center,
        };
        self.hurt_animal(id, damage, source);
    }

    /// Ticks every animal's AI, breeding, grazing, egg laying, physics, natural
    /// spawning, and viewer synchronization.
    pub(super) fn tick_animals(&mut self) {
        if !self.animal_types.any_registered() {
            return;
        }
        self.maybe_spawn_natural_animal();
        self.hear_blows();

        // Snapshot living players and their main/off-hand items for tempting.
        let holders: Vec<([f64; 3], Option<String>, Option<String>)> = self
            .players
            .values()
            .filter(|p| !p.health.dead && p.game_mode != GameMode::Spectator)
            .map(|p| {
                (
                    p.position,
                    p.inventory.held_item().map(|s| s.item().to_owned()),
                    p.inventory
                        .get_slot(OFF_HAND_SLOT)
                        .map(|s| s.item().to_owned()),
                )
            })
            .collect();

        // Snapshot adult animals currently in love for same-species mate lookup.
        let in_love: Vec<(i32, AnimalKind, [f64; 3])> = self
            .animals
            .values()
            .filter(|a| a.is_alive() && !a.is_baby() && a.in_love_ticks > 0)
            .map(|a| (a.entity_id, a.kind, a.position))
            .collect();

        let ids: Vec<i32> = self.animals.keys().copied().collect();
        let mut to_remove = Vec::new();
        let mut breeds: Vec<(i32, i32, AnimalKind, [f64; 3], u8)> = Vec::new();
        // Where which voice is heard, and what it does.
        let mut heard: Vec<([f64; 3], Speaker, &str)> = Vec::new();
        let herds = self.herds();
        let people = self.people_of_pets();
        let dangers = self.dangers();
        let threats = self.threats();
        let mut eggs: Vec<[f64; 3]> = Vec::new();
        // Those that moved, and from where.
        let mut stepped = Vec::new();

        let mut watched = BTreeMap::new();
        for eid in ids {
            let Some(mut animal) = self.animals.remove(&eid) else {
                continue;
            };
            let chunk = animal.chunk();
            if !self.is_watched(chunk, &mut watched) {
                self.animals.insert(eid, animal);
                continue;
            }
            self.entity_work.note_age(chunk);
            if let Some(left) = animal.dying_ticks {
                if left <= 1 {
                    to_remove.push(eid);
                    continue;
                }
                animal.dying_ticks = Some(left - 1);
                self.throw_dead_animal(&mut animal);
                self.animals.insert(eid, animal);
                continue;
            }

            // Timers & baby growth.
            if animal.age < 0 {
                animal.age += 1;
                if animal.age == 0 {
                    animal.grew_up = true;
                    animal.meta_dirty = true;
                }
            }
            animal.protection.tick();
            animal.breed_cooldown = animal.breed_cooldown.saturating_sub(1);
            animal.panic_ticks = animal.panic_ticks.saturating_sub(1);
            if animal.in_love_ticks > 0 {
                animal.in_love_ticks -= 1;
            } else {
                animal.mate_ticks = 0;
            }
            let voice = (animal.kind, animal.voice_type, animal.is_baby());
            if animal
                .mind
                .voice
                .calls(animal.kind.silence(), &mut self.random)
                && !animal.is_rolled_up()
            {
                let is_stray = |cat: &cats::Cat| cat.pet.owner.is_none();
                let is_stray =
                    animal.kind == AnimalKind::Cat && animal.cat.as_ref().is_some_and(is_stray);
                let call = if is_stray {
                    "stray_ambient"
                } else if animal.kind == AnimalKind::Cat
                    && self.random.next_int_bounded(PURRS_SELDOM) == 0
                {
                    "purreow"
                } else if let Some(wolf) = &animal.wolf {
                    let pants = self.random.next_int_bounded(PANTS_SELDOM) == 0;
                    pack::call_of(wolf, animal.health, pants)
                } else if let Some(fox) = &animal.fox {
                    let screeches = self.sky_light() < foxes::DAY
                        && foxes::is_alone(animal.position, &people)
                        && self.random.next_int_bounded(SCREECHES_SELDOM) == 0;
                    foxes::call_of(fox, screeches)
                } else {
                    "ambient"
                };
                heard.push((animal.position, voice, call));
            }

            // Adult chicken periodic egg laying.
            if animal.kind == AnimalKind::Chicken && !animal.is_baby() {
                if animal.egg_ticks <= 1 {
                    eggs.push(animal.position);
                    animal.egg_ticks =
                        EGG_LAY_MIN_TICKS + self.random.next_int() % EGG_LAY_RANGE_TICKS;
                } else {
                    animal.egg_ticks -= 1;
                }
            }

            self.shed(&mut animal);

            // The first of these that applies: flee, find a partner, follow
            // food, stay with the grown, eat grass, wander.
            let mut goal: Option<([f64; 3], Doing)> = None;
            let mut aim = Aim::Exactly;
            let mut is_eating = false;
            // What it cannot take its eyes off.
            let mut watches = None;
            // A rabbit that already runs from somebody runs on.
            let runs = animal.rabbit.as_ref().is_some_and(rabbits::Rabbit::runs);
            if animal.panic_ticks > 0 && !runs {
                let rhythm = animal.kind.rhythm();
                animal.mind.idle.walks(rhythm, &mut self.random);
                animal.wander_target = animal
                    .wander_target
                    .filter(|place| !is_there(animal.position, *place));
                if animal.wander_target.is_some() {
                    animal.halts = FLIGHT_HALTS;
                } else if animal.halts > 0 {
                    // It stops for a moment at each turn.
                    animal.halts -= 1;
                } else {
                    animal.wander_target = Some(flight_from(animal.position, &mut self.random));
                }
                let place = animal.wander_target;
                goal = place.map(|place| (level(animal.position, place), Doing::Flees));
                aim = animal.kind.stroll();
                if animal.panic_ticks == 1 {
                    animal.wander_target = None;
                }
            } else if let Some(errand) = self
                .cat_errand(&mut animal, &people)
                .or_else(|| self.wolf_errand(&mut animal, &people))
                .or_else(|| self.rabbit_errand(&mut animal, &people, &dangers))
                .or_else(|| self.fox_errand(&mut animal, &people, &dangers.wolves))
                .or_else(|| self.armadillo_errand(&mut animal, &people, &threats))
                .or_else(|| {
                    animal.goat.as_ref()?;
                    let at = (animal.kind, animal.position);
                    let food = closest_food_holder(at.0, at.1, &holders, TEMPT_RANGE);
                    let is_busy = food.is_some() || animal.wander_target.is_some();
                    self.goat_errand(&mut animal, is_busy)
                })
            {
                (goal, watches, aim) = errand.parts();
                animal.wander_target = None;
            } else if let Some((mate_id, mate_pos)) = (!animal.is_baby()
                && animal.in_love_ticks > 0)
                .then(|| closest_mate(eid, animal.kind, animal.position, &in_love))
                .flatten()
            {
                let dx = mate_pos[0] - animal.position[0];
                let dz = mate_pos[2] - animal.position[2];
                watches = Some([mate_pos[0], mate_pos[1] + animal.eye_height(), mate_pos[2]]);
                if dx.hypot(dz) > BREED_MATE_RANGE {
                    goal = Some((mate_pos, Doing::Walks));
                }
                animal.mate_ticks += 1;
                if animal.mate_ticks >= MATE_COMPLETE_TICKS {
                    animal.mate_ticks = 0;
                    if dx.hypot(dz) < BREED_DONE_RANGE && eid < mate_id {
                        breeds.push((
                            eid,
                            mate_id,
                            animal.kind,
                            [
                                (animal.position[0] + mate_pos[0]) * 0.5,
                                animal.position[1].max(mate_pos[1]),
                                (animal.position[2] + mate_pos[2]) * 0.5,
                            ],
                            animal.wool_color,
                        ));
                    }
                }
            } else if let Some(holder) =
                closest_food_holder(animal.kind, animal.position, &holders, TEMPT_RANGE)
            {
                let dx = holder[0] - animal.position[0];
                let dz = holder[2] - animal.position[2];
                watches = Some([holder[0], holder[1] + EYE_HEIGHT, holder[2]]);
                animal.wander_target = None;
                if dx.hypot(dz) > TEMPT_STOP_RANGE {
                    goal = Some((holder, Doing::Follows));
                }
            } else if let Some(grown) = animal
                .is_baby()
                .then(|| herds.nearest(animal.kind, animal.position))
                .flatten()
            {
                animal.wander_target = None;
                goal = Some((grown, Doing::Joins));
            } else if self.graze(&mut animal) {
                is_eating = true;
            } else if let Some(place) = animal.wander_target {
                let rhythm = animal.kind.rhythm();
                animal.mind.idle.walks(rhythm, &mut self.random);
                if is_there(animal.position, place) {
                    animal.wander_target = None;
                } else {
                    goal = Some((level(animal.position, place), Doing::Strolls));
                    aim = animal.kind.stroll();
                }
            } else if animal.on_ground || self.is_fluid_at(animal.position) {
                let rhythm = animal.kind.rhythm();
                let idle = &mut animal.mind.idle;
                animal.wander_target = idle.wander_off(animal.position, rhythm, &mut self.random);
            }

            if !is_eating {
                // Something else came up.
                animal.meal_ticks = 0;
            }
            let mut way = [0.0; 2];
            // Whether the way it goes was already checked for dangers.
            let mut is_checked = false;
            if let Some((goal, does)) = goal {
                let who = animal.traveller(animal.kind.pace(does), aim);
                let step = self.step_towards(&mut animal.route, &who, goal);
                (way, is_checked) = (step.by, step.is_checked);
                if step.is_stuck {
                    animal.wander_target = None;
                }
            }
            if let Some(run) = animal.goat.as_ref().and_then(Goat::runs) {
                let speed = animal.kind.pace(Doing::Bolts);
                (way, is_checked) = (run.map(|part| part * speed), true);
            }
            if animal.on_ground
                && !is_checked
                && self.is_risky_way(animal.position, way, animal.body().shape, EASY_DROP)
            {
                way = [0.0; 2];
                animal.wander_target = None;
            }
            // It cannot steer in a leap, and its head goes back to where its body points.
            let leaps = !animal.mind.steers();
            if leaps {
                way = [0.0; 2];
            }
            let heading = yaw_along(way);
            // A head follows where the body was.
            let body = animal.yaw;
            if let Some(yaw) = heading {
                animal.yaw = turned(animal.yaw, yaw, BODY_TURN);
                way = ahead(way, animal.yaw);
            }
            if leaps {
                animal.mind.look.start(Gaze::Nothing, 0);
            } else if let Some(place) = watches {
                animal.mind.look.start(Gaze::Place(place), 1);
            }
            let [x, y, z] = animal.position;
            let eyes = [x, y + animal.eye_height(), z];
            let is_rolled_up = animal.is_rolled_up();
            let head = (body, &mut animal.pitch);
            // One that rolls up draws in its head.
            if is_rolled_up {
                animal.mind.look.start(Gaze::Nothing, 0);
                self.look_around(&mut animal.mind, eyes, head, (Habits::BLIND, true));
            } else {
                let mut habits = animal.kind.habits();
                if animal.panic_ticks > 0 && animal.kind == AnimalKind::Goat {
                    // It only looks where it runs.
                    habits = Habits::BLIND;
                    animal.mind.look.start(Gaze::Nothing, 0);
                }
                let walks = heading.is_some() || leaps;
                self.look_around(&mut animal.mind, eyes, head, (habits, walks));
                if walks {
                    animal.mind.look.keeps_near(animal.yaw, habits.neck);
                }
            }

            let before = animal.position;
            let runs = animal.goat.as_ref().and_then(Goat::runs).is_some();
            if animal.rabbit.is_some() {
                self.hop_along(&mut animal, way);
            } else {
                self.step_animal_physics(&mut animal, way);
            }
            let [dx, dz] = [0, 2].map(|axis| animal.position[axis] - before[axis]);
            let stance = Stance {
                position: animal.position,
                velocity: animal.velocity,
                on_ground: animal.on_ground,
            };
            if runs && made_no_way(before, &stance, way) {
                self.run_into_wall(&mut animal);
            }
            if animal.mind.voice.steps(dx.hypot(dz), animal.on_ground) {
                heard.push((animal.position, voice, "step"));
            }
            let next = animal.chunk();
            if !self.store.is_loaded(next) {
                // It waits at the edge until there is ground to step on.
                animal.position = before;
            } else if next != chunk {
                self.entity_work.note_crossing(eid, chunk, next);
            }
            stepped.push((eid, before));
            self.animals.insert(eid, animal);
        }

        self.harm_mobs(&stepped);

        // Complete same-species breeding pairs.
        for (a, b, kind, mid, color) in breeds {
            let both_ready = self.animals.get(&a).is_some_and(|c| c.in_love_ticks > 0)
                && self.animals.get(&b).is_some_and(|c| c.in_love_ticks > 0);
            if !both_ready {
                continue;
            }
            for parent in [a, b] {
                if let Some(c) = self.animals.get_mut(&parent) {
                    c.in_love_ticks = 0;
                    c.mate_ticks = 0;
                    c.breed_cooldown = BREED_COOLDOWN_TICKS;
                }
            }
            self.broadcast_animal_event(a, ENTITY_EVENT_LOVE_HEARTS);
            if let Some(young) = self.spawn_animal(kind, mid, true, Some(color)) {
                self.inherit(young, [a, b]);
                self.inherit_from_wolves(young, [a, b]);
                self.inherit_from_rabbits(young, [a, b]);
                self.inherit_from_foxes(young, [a, b]);
                self.inherit_from_goats(young, [a, b]);
            }
            let xp = 1 + (self.random.next_int() % 7);
            self.spawn_xp_orbs([mid[0], mid[1] + 0.5, mid[2]], xp);
        }

        for pos in eggs {
            self.play_animal_sound(pos, "minecraft:entity.chicken.egg", 1.0, 1.0);
            self.drop_item_stack("minecraft:egg", 1, [pos[0], pos[1] + 0.3, pos[2]]);
        }
        for (pos, voice, what) in heard {
            self.play_voice(pos, voice, what);
        }
        for eid in to_remove {
            self.remove_animal_for_viewers(eid);
        }

        self.track_animals();
    }

    fn is_grass_block(&self, x: i32, y: i32, z: i32) -> bool {
        self.store
            .block(x, y, z)
            .and_then(|s| self.source.tables.state_name(s))
            .is_some_and(|n| n.starts_with("minecraft:grass_block"))
    }

    /// Lets an animal that died fly on from the last blow, and fall.
    fn throw_dead_animal(&mut self, animal: &mut Animal) {
        let before = animal.position;
        animal.protection.tick();
        self.step_animal_physics(animal, [0.0; 2]);
        if !self.store.is_loaded(animal.chunk()) {
            animal.position = before;
        }
    }

    fn step_animal_physics(&mut self, animal: &mut Animal, way: [f64; 2]) {
        let (half_width, height) = animal.bounds();
        let legs = Legs {
            half_width,
            height,
            flaps: animal.kind == AnimalKind::Chicken,
            floats: true,
            hurries: false,
            climbs: false,
            heavier: 0.0,
        };
        let before = animal.position;
        let mut stance = Stance {
            position: animal.position,
            velocity: animal.velocity,
            on_ground: animal.on_ground,
        };
        let knocked = animal.protection.is_knocked() || animal.mind.leaps;
        if self.stride_in_world(&mut stance, legs, way, knocked)
            && made_no_way(before, &stance, way)
        {
            animal.wander_target = None;
            // Who runs away looks for another way.
            if let Some(cat) = &mut animal.cat {
                cat.flees_to = None;
            }
            if let Some(rabbit) = &mut animal.rabbit {
                rabbit.flees_to = None;
            }
            if let Some(fox) = &mut animal.fox {
                fox.flees_to = None;
            }
            if let Some(route) = &mut animal.route {
                route.give_up();
            }
        }
        Stance {
            position: animal.position,
            velocity: animal.velocity,
            on_ground: animal.on_ground,
        } = stance;
        animal.mind.has_stepped(animal.on_ground);
    }

    fn is_solid_support(&self, x: i32, y: i32, z: i32) -> bool {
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
            .is_none_or(|name| !is_passable_block(name))
    }

    fn animal_can_stand_at(&self, x: i32, y: i32, z: i32) -> bool {
        !self.is_solid_support(x, y, z) && !self.is_solid_support(x, y + 1, z)
    }

    fn maybe_spawn_natural_animal(&mut self) {
        if self.tick == 0
            || !self.tick.is_multiple_of(NATURAL_SPAWN_INTERVAL)
            || !self.game_rules.is_on(GameRule::SpawnMobs)
            || self.animals.len() >= NATURAL_ANIMAL_CAP
            || self.players.is_empty()
        {
            return;
        }
        let Some(anchor) = self.players.values().next().map(|p| p.position) else {
            return;
        };
        let kind =
            AnimalKind::OF_FARMS[(self.random.next_int() as usize) % AnimalKind::OF_FARMS.len()];
        if self.animal_types.get(kind).is_none() {
            return;
        }
        let angle = self.random.next_double() * std::f64::consts::TAU;
        let dist = 16.0 + self.random.next_double() * 16.0;
        let x = (anchor[0] + angle.cos() * dist).floor() as i32;
        let z = (anchor[2] + angle.sin() * dist).floor() as i32;
        let base_y = anchor[1].floor() as i32;
        for y in (base_y - 8..=base_y + 8).rev() {
            if self.is_grass_block(x, y, z) && self.animal_can_stand_at(x, y + 1, z) {
                let _ = self.spawn_animal(
                    kind,
                    [f64::from(x) + 0.5, f64::from(y + 1), f64::from(z) + 0.5],
                    false,
                    None,
                );
                break;
            }
        }
    }

    pub(super) fn drop_item_stack(&mut self, item: &str, count: u16, pos: [f64; 3]) {
        if count == 0 {
            return;
        }
        let max_stack = self.items.max_stack(item).unwrap_or(64);
        if let Ok(stack) = ItemStack::try_new(item, count, max_stack) {
            self.spawn_entity_drop(stack, pos);
        }
    }

    /// What a grown animal leaves; its meat is cooked if it was `burning`.
    fn drop_animal_loot(
        &mut self,
        kind: AnimalKind,
        wool_color: u8,
        sheared: bool,
        burning: bool,
        pos: [f64; 3],
    ) {
        let meat = |raw, cooked| if burning { cooked } else { raw };
        let drop_pos = [pos[0], pos[1] + 0.5, pos[2]];
        match kind {
            AnimalKind::Cow => {
                let leather = (self.random.next_int() % 3) as u16;
                let beef = 1 + (self.random.next_int() % 3) as u16;
                self.drop_item_stack("minecraft:leather", leather, drop_pos);
                let item = meat("minecraft:beef", "minecraft:cooked_beef");
                self.drop_item_stack(item, beef, drop_pos);
            }
            AnimalKind::Pig => {
                let pork = 1 + (self.random.next_int() % 3) as u16;
                let item = meat("minecraft:porkchop", "minecraft:cooked_porkchop");
                self.drop_item_stack(item, pork, drop_pos);
            }
            AnimalKind::Sheep => {
                let mutton = 1 + (self.random.next_int() % 2) as u16;
                let item = meat("minecraft:mutton", "minecraft:cooked_mutton");
                self.drop_item_stack(item, mutton, drop_pos);
                if !sheared {
                    let wool = wool_item_of(wool_color);
                    self.drop_item_stack(&wool, 1, drop_pos);
                }
            }
            AnimalKind::Cat => {
                let string = (self.random.next_int() % 3) as u16;
                self.drop_item_stack("minecraft:string", string, drop_pos);
            }
            AnimalKind::Rabbit => {
                let hide = (self.random.next_int() % 2) as u16;
                self.drop_item_stack("minecraft:rabbit_hide", hide, drop_pos);
                let item = meat("minecraft:rabbit", "minecraft:cooked_rabbit");
                self.drop_item_stack(item, 1, drop_pos);
            }
            AnimalKind::Ocelot
            | AnimalKind::Wolf
            | AnimalKind::Fox
            | AnimalKind::Goat
            | AnimalKind::Armadillo => {}
            AnimalKind::Chicken => {
                let feather = (self.random.next_int() % 3) as u16;
                self.drop_item_stack("minecraft:feather", feather, drop_pos);
                let item = meat("minecraft:chicken", "minecraft:cooked_chicken");
                self.drop_item_stack(item, 1, drop_pos);
            }
        }
    }

    fn consume_player_slot(&mut self, id: ConnectionId, slot: u8) {
        if let Some(player) = self.players.get_mut(&id) {
            let before = player.slots();
            let _ = player.inventory.consume(slot, 1);
            player.sync_changed_slots(&before, &self.ids, &self.dynamic_ids);
        }
    }

    fn give_milk_bucket(&mut self, id: ConnectionId, slot: u8, survival: bool) {
        let max_stack = self.items.max_stack("minecraft:milk_bucket").unwrap_or(1);
        let Ok(milk) = ItemStack::try_new("minecraft:milk_bucket", 1, max_stack) else {
            return;
        };
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let before = player.slots();
        if survival {
            let count = player.inventory.get_slot(slot).map_or(0, ItemStack::count);
            if count <= 1 {
                let _ = player.inventory.set_slot(slot, Some(milk));
            } else {
                let _ = player.inventory.consume(slot, 1);
                let _ = player.inventory.grant_item(milk);
            }
        } else {
            let has_milk = player
                .slots()
                .iter()
                .any(|s| s.as_ref().map(ItemStack::item) == Some("minecraft:milk_bucket"));
            if !has_milk {
                let _ = player.inventory.grant_item(milk);
            }
        }
        player.sync_changed_slots(&before, &self.ids, &self.dynamic_ids);
    }

    fn track_animals(&mut self) {
        let types = self.animal_types;
        for animal in self.animals.values_mut() {
            let Some(entity_type) = types.get(animal.kind).and_then(|t| i32::try_from(t).ok())
            else {
                continue;
            };
            let pose = animal.pose();
            let tick = self.tick;
            let jolted = std::mem::take(&mut animal.mind.jolted);
            let told = animal
                .mind
                .told
                .get_or_insert_with(|| Told::new(&pose, tick));
            let id = animal.entity_id;
            let mut news = told.news(&pose, tick, jolted);
            if std::mem::take(&mut animal.meta_dirty) {
                news.push(animal_metadata_packet(animal));
            }
            let gear = |wolf: &Wolf, changed| wolf.gear(id, changed, &self.ids, &self.dynamic_ids);
            if let Some(wolf) = &mut animal.wolf
                && std::mem::take(&mut wolf.gear_changed)
            {
                news.extend(gear(wolf, true));
            }
            let mouthful = |fox: &Fox| fox.mouthful(id, &self.ids, &self.dynamic_ids);
            if let Some(fox) = &mut animal.fox
                && std::mem::take(&mut fox.mouth_changed)
            {
                news.extend(mouthful(fox));
            }
            let news: Vec<_> = news.into_iter().map(Arc::new).collect();
            animal.shown = animal.exposure;
            animal.grew_up = false;
            let seen_at = (animal.position, range_of_animal(animal.kind));
            show(&mut self.players, id, seen_at, &news, || {
                let spawn = animal_spawn_packets(animal, entity_type);
                let mut packets = spawn.map_or(Vec::new(), Vec::from);
                if let Some(wolf) = &animal.wolf
                    && !packets.is_empty()
                {
                    packets.extend(gear(wolf, false));
                }
                if let Some(fox) = animal.fox.as_ref().filter(|fox| fox.mouth.is_some())
                    && !packets.is_empty()
                {
                    packets.extend(mouthful(fox));
                }
                packets
            });
        }
    }

    fn remove_animal_for_viewers(&mut self, entity_id: i32) {
        let removed = Arc::new(remove_entity(entity_id));
        for viewer in self.players.values_mut() {
            if viewer.seen.remove(&entity_id) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&removed)));
            }
        }
    }

    fn broadcast_animal_event(&self, entity_id: i32, status: u8) {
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

    /// Lets a voice be heard. Young animals and voice types without a sound of
    /// their own for `what` have the one of their kind.
    fn play_voice(&mut self, pos: [f64; 3], (kind, voice, young): Speaker, what: &str) {
        let name = kind.entity_id_name();
        let short = |full: &'static str| full.trim_start_matches("minecraft:");
        let (kind_name, type_name) = (short(name), short(voice.name()));
        let special = if voice == VoiceType::Screaming {
            format!("minecraft:entity.{kind_name}.screaming.{what}")
        } else if young {
            format!("minecraft:entity.baby_{kind_name}.{what}")
        } else {
            format!("minecraft:entity.{kind_name}_{type_name}.{what}")
        };
        let sound = if self.ids.sound_event_id(&special).is_some() {
            special
        } else {
            format!("minecraft:entity.{kind_name}.{what}")
        };
        let (volume, high) = match what {
            "step" => (STEP_VOLUME, 1.0),
            "screech" => (foxes::SCREECH, pitch(young, &mut self.random)),
            "purr" => (nap::PURR + self.random.next_float() * nap::PURR_MORE, 1.0),
            _ => (kind.volume(), pitch(young, &mut self.random)),
        };
        self.play_animal_sound(pos, &sound, volume, high);
    }

    /// The voice of an animal that comes into the world.
    fn voice_of_newborn(&mut self, kind: AnimalKind) -> VoiceType {
        let types = kind.voice_types();
        types[self.random.next_int_bounded(types.len() as u32) as usize]
    }

    fn play_animal_sound(&mut self, pos: [f64; 3], sound: &str, volume: f32, pitch: f32) {
        self.play_sound(SoundSource::Neutral, pos, sound, volume, pitch);
    }
}

/// Whether an animal at `position` got to `place`.
fn is_there([x, _, z]: [f64; 3], place: [f64; 2]) -> bool {
    (place[0] - x).hypot(place[1] - z) < REACHED
}

/// `place` at the height of `position`.
fn level([_, y, _]: [f64; 3], [x, z]: [f64; 2]) -> [f64; 3] {
    [x, y, z]
}

fn closest_food_holder(
    kind: AnimalKind,
    from: [f64; 3],
    holders: &[([f64; 3], Option<String>, Option<String>)],
    max_range: f64,
) -> Option<[f64; 3]> {
    // Foxes keep away even from their food.
    if kind == AnimalKind::Fox {
        return None;
    }
    let mut best = None;
    let mut best_sq = max_range * max_range;
    for (pos, main, off) in holders {
        let holds_food = main.as_deref().is_some_and(|i| kind.is_food(i))
            || off.as_deref().is_some_and(|i| kind.is_food(i));
        if !holds_food {
            continue;
        }
        let d2 =
            (pos[0] - from[0]).powi(2) + (pos[1] - from[1]).powi(2) + (pos[2] - from[2]).powi(2);
        if d2 <= best_sq {
            best_sq = d2;
            best = Some(*pos);
        }
    }
    best
}

fn closest_mate(
    self_id: i32,
    kind: AnimalKind,
    from: [f64; 3],
    in_love: &[(i32, AnimalKind, [f64; 3])],
) -> Option<(i32, [f64; 3])> {
    let mut best = None;
    let mut best_sq = BREED_SEARCH_RANGE * BREED_SEARCH_RANGE;
    for &(oid, okind, pos) in in_love {
        if oid == self_id || okind != kind {
            continue;
        }
        let d2 =
            (pos[0] - from[0]).powi(2) + (pos[1] - from[1]).powi(2) + (pos[2] - from[2]).powi(2);
        if d2 <= best_sq {
            best_sq = d2;
            best = Some((oid, pos));
        }
    }
    best
}
