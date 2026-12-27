//! Status effects of players: given, stacked, running down, acting and shown.
//!
//! Why: food, potions, beacons and many mobs only make sense once poison, speed
//! and the rest do something, and the client draws what the server tells it.
//! Done: all 40 effects can be given, run down, wait behind a stronger one, end
//! and are saved; those that change an attribute, act over time or are asked
//! for by other parts (fire resistance, water breathing, resistance, absorption,
//! levitation, slow falling, invisibility, glowing, digging speed).
//! TODO: effects of mobs, with the potions and tipped arrows that give them;
//! lasting clouds; how far monsters see somebody invisible; the fainter swirls
//! of beacons and conduits. What single effects still miss is in `kinds`.
//!
//! Sources: measured on the official Java 26.3 server
//! (docs/provenance/effects.md); minecraft.wiki `Effect` (what each does).

pub mod kinds;

use std::collections::BTreeMap;

pub use kinds::{Act, EffectKind, Particle};

use super::attributes::{Attribute, Modifier};
use super::eating::apply_food_values;
use super::harm::Hazard;
use super::health::takes_damage;
use super::{Game, Player};
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::net::framing::Packet;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::storage::nbt::Tag;

/// The tag of a player's file with the effects.
pub const EFFECTS_TAG: &str = "active_effects";
const HIDDEN_TAG: &str = "hidden_effect";
/// The time of an effect without an end, in files and packets.
const ENDLESS: i32 = -1;
/// The most effects of one kind that wait behind each other. Files hold each
/// inside the one before it, and more levels than `storage::nbt` reads would make
/// a player's file unreadable.
const LONGEST_CHAIN: usize = 48;
/// The client hears of an effect again whenever this many ticks, or a multiple of
/// it, are left.
const REMIND_TICKS: u32 = 600;
/// The share of the damage that each level of resistance takes away.
const RESISTED_PER_LEVEL: f32 = 0.2;

/// Flags of `Update Mob Effect`.
const FLAG_FAINT: u8 = 0x01;
const FLAG_PARTICLES: u8 = 0x02;
const FLAG_ICON: u8 = 0x04;
/// The screen changes slowly, for an effect that just began.
const FLAG_BLEND: u8 = 0x08;

/// Swirls take a color with this in front: not see-through.
pub(super) const SOLID: u32 = 0xFF00_0000;

/// How an effect is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// Comes from a beacon or conduit.
    pub faint: bool,
    pub particles: bool,
    pub icon: bool,
}

impl Look {
    pub const FULL: Self = Self {
        faint: false,
        particles: true,
        icon: true,
    };
    pub const HIDDEN: Self = Self {
        faint: false,
        particles: false,
        icon: false,
    };
}

/// One effect somebody was given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effect {
    /// 0 for level I.
    pub strength: u8,
    /// Ticks left; `None` when it does not end.
    pub left: Option<u32>,
    pub look: Look,
}

impl Effect {
    /// One of level I that everybody can see.
    pub fn plain(ticks: u32) -> Self {
        Self {
            strength: 0,
            left: Some(ticks),
            look: Look::FULL,
        }
    }

    fn is_shorter_than(&self, other: &Self) -> bool {
        match (self.left, other.left) {
            (Some(own), Some(others)) => own < others,
            (own, others) => own.is_some() && others.is_none(),
        }
    }

    fn run_down(&mut self) {
        if let Some(left) = &mut self.left {
            *left = left.saturating_sub(1);
        }
    }

    fn is_over(&self) -> bool {
        self.left == Some(0)
    }
}

/// Puts `new` into the effects of its kind, which start with the one that counts
/// and get weaker and longer. Returns whether the one that counts changed.
fn stack(chain: &mut Vec<Effect>, new: Effect) -> bool {
    let mut first_changed = false;
    let mut at = 0;
    while let Some(own) = chain.get_mut(at) {
        let mut changed = false;
        let mut goes_on = false;
        if new.strength > own.strength {
            let old = *own;
            own.strength = new.strength;
            own.left = new.left;
            changed = true;
            if new.is_shorter_than(&old) && chain.len() < LONGEST_CHAIN {
                chain.insert(at + 1, old);
            }
        } else if own.is_shorter_than(&new) {
            if new.strength == own.strength {
                own.left = new.left;
                changed = true;
            } else {
                goes_on = true;
            }
        }
        let own = &mut chain[at];
        let mut look = new.look;
        // A faint one does not make a full one faint, unless it replaces it.
        look.faint = if own.look.faint || changed {
            look.faint
        } else {
            false
        };
        changed |= own.look != look;
        own.look = look;
        if at == 0 {
            first_changed = changed;
        }
        at += 1;
        if !goes_on {
            return first_changed;
        }
    }
    if chain.len() < LONGEST_CHAIN {
        chain.push(new);
    }
    first_changed || at == 0
}

/// The effects of one kind.
#[derive(Debug, Clone, PartialEq)]
struct Active {
    kind: EffectKind,
    /// Never empty: the one that counts and those that wait for its end.
    chain: Vec<Effect>,
}

/// What a tick did to somebody's effects.
#[derive(Debug, Default, PartialEq)]
pub struct Ticked {
    pub acts: Vec<Act>,
    /// A weaker one took over, or the client is told the time again.
    pub changed: Vec<EffectKind>,
    pub ended: Vec<EffectKind>,
}

/// Everything somebody is under the influence of.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Effects {
    active: Vec<Active>,
}

impl Effects {
    pub fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    pub fn get(&self, kind: EffectKind) -> Option<Effect> {
        let active = self.active.iter().find(|active| active.kind == kind)?;
        active.chain.first().copied()
    }

    pub fn has(&self, kind: EffectKind) -> bool {
        self.active.iter().any(|active| active.kind == kind)
    }

    /// The level of an effect: 0 without it, 1 at strength 0.
    pub fn level(&self, kind: EffectKind) -> u32 {
        self.get(kind)
            .map_or(0, |effect| u32::from(effect.strength) + 1)
    }

    pub fn iter(&self) -> impl Iterator<Item = (EffectKind, Effect)> + '_ {
        self.active
            .iter()
            .filter_map(|active| Some((active.kind, *active.chain.first()?)))
    }

    /// Adds an effect; `false` when what counts stayed as it was.
    pub fn add(&mut self, kind: EffectKind, effect: Effect) -> bool {
        if effect.is_over() {
            return false;
        }
        match self.active.iter_mut().find(|active| active.kind == kind) {
            Some(active) => stack(&mut active.chain, effect),
            None => {
                self.active.push(Active {
                    kind,
                    chain: vec![effect],
                });
                true
            }
        }
    }

    /// Takes an effect away with all that wait behind it.
    pub fn remove(&mut self, kind: EffectKind) -> bool {
        let before = self.active.len();
        self.active.retain(|active| active.kind != kind);
        self.active.len() < before
    }

    /// Lets every effect act and run down by a tick. Endless ones act by the
    /// `clock`.
    pub fn tick(&mut self, clock: u64) -> Ticked {
        let mut ticked = Ticked::default();
        self.active.retain_mut(|active| {
            let Some(first) = active.chain.first() else {
                return false;
            };
            let count = first.left.map_or(clock, u64::from);
            ticked.acts.extend(active.kind.act(first.strength, count));
            active.chain.iter_mut().for_each(Effect::run_down);
            let before = active.chain.len();
            while active.chain.first().is_some_and(Effect::is_over) {
                active.chain.remove(0);
            }
            if active.chain.is_empty() {
                ticked.ended.push(active.kind);
                return false;
            }
            let reminds = |left: u32| left.is_multiple_of(REMIND_TICKS);
            let left = active.chain.first().and_then(|first| first.left);
            if active.chain.len() < before || left.is_some_and(reminds) {
                ticked.changed.push(active.kind);
            }
            true
        });
        ticked
    }

    /// The effects in the tags of a player's file. What cannot be read is left
    /// out.
    pub fn restored(tags: &BTreeMap<String, Tag>) -> Self {
        let mut all = Self::default();
        let saved = tags.get(EFFECTS_TAG).and_then(Tag::as_list);
        for tag in saved.unwrap_or(&[]) {
            let Some(Tag::String(name)) = tag.get("id") else {
                continue;
            };
            let Some(kind) = EffectKind::named(name) else {
                continue;
            };
            let mut next = Some(tag);
            for _ in 0..LONGEST_CHAIN {
                let Some(tag) = next else {
                    break;
                };
                if let Some(effect) = read_effect(tag) {
                    all.add(kind, effect);
                }
                next = tag.get(HIDDEN_TAG);
            }
        }
        all
    }

    /// Puts the effects among a player's tags.
    pub fn write(&self, tags: &mut BTreeMap<String, Tag>) {
        tags.remove(EFFECTS_TAG);
        if self.active.is_empty() {
            return;
        }
        let list = self.active.iter().filter_map(|active| {
            let mut whole: Option<BTreeMap<String, Tag>> = None;
            for effect in active.chain.iter().rev() {
                let mut tag = effect_tags(effect);
                if let Some(hidden) = whole.take() {
                    tag.insert(HIDDEN_TAG.to_owned(), Tag::Compound(hidden));
                }
                whole = Some(tag);
            }
            let mut tag = whole?;
            let name = Tag::String(active.kind.name().to_owned());
            tag.insert("id".to_owned(), name);
            Some(Tag::Compound(tag))
        });
        tags.insert(EFFECTS_TAG.to_owned(), Tag::List(list.collect()));
    }

    /// What others can see of the effects.
    pub fn shown(&self) -> ShownEffects {
        let mut shown = ShownEffects::default();
        for (kind, effect) in self.iter() {
            if effect.look.particles {
                shown.kinds |= 1 << kind as u32;
            }
        }
        shown.faint = !self.is_empty()
            && self
                .iter()
                .all(|(_, effect)| effect.look.faint || !effect.look.particles);
        shown
    }
}

/// The effects whose particles are seen, one bit for each kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShownEffects {
    kinds: u64,
    /// None of them is a full one.
    pub faint: bool,
}

impl ShownEffects {
    pub const NONE: Self = Self {
        kinds: 0,
        faint: false,
    };

    /// Writes the list of particles for the entity data.
    pub fn put_particles(self, particle_id: impl Fn(&str) -> Option<u32>, body: &mut Vec<u8>) {
        let mut count = 0;
        let mut list = Vec::new();
        let seen = EffectKind::ALL
            .iter()
            .filter(|kind| self.kinds & (1 << **kind as u32) != 0);
        for kind in seen {
            let (name, color) = match kind.particle() {
                Particle::Swirl(color) => ("minecraft:entity_effect", Some(color)),
                Particle::Named(name) => (name, None),
            };
            let Some(id) = particle_id(name) else {
                continue;
            };
            put_varint(id, &mut list);
            if let Some(color) = color {
                list.extend((SOLID | color).to_be_bytes());
            }
            count += 1;
        }
        put_varint(count, body);
        body.extend(list);
    }
}

fn read_effect(tag: &Tag) -> Option<Effect> {
    let flag = |name, otherwise| {
        tag.get(name)
            .and_then(Tag::as_i32)
            .map_or(otherwise, |flag| flag != 0)
    };
    let left = match tag.get("duration").and_then(Tag::as_i32).unwrap_or(0) {
        ENDLESS => None,
        ticks => Some(u32::try_from(ticks).ok()?),
    };
    let particles = flag("show_particles", true);
    // A byte in files, so strengths from 128 on are negative there.
    let strength = tag.get("amplifier").and_then(Tag::as_i32).unwrap_or(0) as u8;
    Some(Effect {
        strength,
        left,
        look: Look {
            faint: flag("ambient", false),
            particles,
            icon: flag("show_icon", particles),
        },
    })
}

/// An effect as the official server saves it: only what is not as usual, but
/// always the icon.
fn effect_tags(effect: &Effect) -> BTreeMap<String, Tag> {
    let left = effect
        .left
        .map_or(ENDLESS, |left| i32::try_from(left).unwrap_or(i32::MAX));
    let flag = |on| Tag::Byte(i8::from(on));
    let mut tags = BTreeMap::from([
        ("duration".to_owned(), Tag::Int(left)),
        ("show_icon".to_owned(), flag(effect.look.icon)),
    ]);
    if effect.strength > 0 {
        let strength = Tag::Byte(effect.strength as i8);
        tags.insert("amplifier".to_owned(), strength);
    }
    if effect.look.faint {
        tags.insert("ambient".to_owned(), flag(true));
    }
    if !effect.look.particles {
        tags.insert("show_particles".to_owned(), flag(false));
    }
    tags
}

/// `Update Mob Effect`; `new` ones fade in on the screen.
fn update_packet(entity_id: i32, id: u32, effect: &Effect, new: bool) -> Packet {
    let left = effect
        .left
        .map_or(ENDLESS, |left| i32::try_from(left).unwrap_or(i32::MAX));
    let mut body = Vec::with_capacity(12);
    put_varint(entity_id as u32, &mut body);
    put_varint(id, &mut body);
    put_varint(u32::from(effect.strength), &mut body);
    put_varint(left as u32, &mut body);
    let flags = [
        (effect.look.faint, FLAG_FAINT),
        (effect.look.particles, FLAG_PARTICLES),
        (effect.look.icon, FLAG_ICON),
        (new, FLAG_BLEND),
    ];
    body.push(
        flags
            .into_iter()
            .filter(|(on, _)| *on)
            .fold(0, |all, (_, flag)| all | flag),
    );
    Packet {
        id: clientbound::UPDATE_MOB_EFFECT,
        body,
    }
}

impl Player {
    /// Takes over the attributes of an effect as it is now.
    fn refresh_effect(&mut self, kind: EffectKind) {
        let Some((attribute, amount, operation)) = kind.change() else {
            return;
        };
        let level = self.effects.level(kind);
        if level == 0 {
            self.attributes.remove(attribute, kind.modifier_id());
        } else {
            let modifier = Modifier {
                id: kind.modifier_id().into(),
                amount: amount * f64::from(level),
                operation,
                passing: false,
            };
            self.attributes.set(attribute, modifier);
        }
        match attribute {
            Attribute::MaxHealth | Attribute::MaxAbsorption => self.refresh_health(),
            _ => {}
        }
    }

    /// Takes over the most health and absorption the player can have.
    pub(super) fn refresh_health(&mut self) {
        let value = |attribute| self.attributes.value(attribute) as f32;
        let (health, absorption) = (value(Attribute::MaxHealth), value(Attribute::MaxAbsorption));
        self.health.set_most(health, absorption);
    }

    /// Takes over the attributes of all effects of a player who is back.
    pub(super) fn refresh_effects(&mut self) {
        let kinds: Vec<EffectKind> = self.effects.iter().map(|(kind, _)| kind).collect();
        for kind in kinds {
            self.refresh_effect(kind);
        }
        self.refresh_health();
    }

    /// What resistance leaves of `damage`.
    pub(super) fn resisted(&self, damage: f32) -> f32 {
        let level = self.effects.level(EffectKind::Resistance) as f32;
        damage * (1.0 - RESISTED_PER_LEVEL * level).max(0.0)
    }

    /// Whether the player does not need air under water.
    pub(super) fn breathes_under_water(&self) -> bool {
        [
            EffectKind::WaterBreathing,
            EffectKind::ConduitPower,
            EffectKind::BreathOfTheNautilus,
        ]
        .into_iter()
        .any(|kind| self.effects.has(kind))
    }

    /// Whether an effect carries the player, so that no fall begins.
    pub(super) fn floats(&self) -> bool {
        self.effects.has(EffectKind::Levitation) || self.effects.has(EffectKind::SlowFalling)
    }
}

impl Game {
    /// Gives a player an effect; `false` when they had a better one.
    pub(super) fn give_effect(
        &mut self,
        id: ConnectionId,
        kind: EffectKind,
        effect: Effect,
    ) -> bool {
        let Some(player) = self.players.get_mut(&id) else {
            return false;
        };
        if player.health.dead {
            return false;
        }
        let new = !player.effects.has(kind);
        let changed = player.effects.add(kind, effect);
        if changed {
            player.refresh_effect(kind);
            if kind == EffectKind::Absorption {
                player
                    .health
                    .absorb(player.attributes.value(Attribute::MaxAbsorption) as f32);
            }
            self.tell_effect(id, kind, new);
        }
        if new
            && kind == EffectKind::BadOmen
            && let Some(at) = self.players.get(&id).map(|player| player.position)
        {
            self.play_combat_sound(at, "minecraft:event.mob_effect.bad_omen", 1.0, 1.0);
        }
        changed
    }

    /// Takes an effect from a player; `false` when they did not have it.
    pub(super) fn take_effect(&mut self, id: ConnectionId, kind: EffectKind) -> bool {
        let had = self
            .players
            .get_mut(&id)
            .is_some_and(|player| player.effects.remove(kind));
        if had {
            self.after_effect(id, kind);
        }
        had
    }

    /// Takes every effect from a player; `false` when there was none.
    pub(super) fn take_all_effects(&mut self, id: ConnectionId) -> bool {
        let kinds: Vec<EffectKind> = self
            .players
            .get(&id)
            .map(|player| player.effects.iter().map(|(kind, _)| kind).collect())
            .unwrap_or_default();
        for kind in &kinds {
            self.take_effect(id, *kind);
        }
        !kinds.is_empty()
    }

    /// Tells a player's client about an effect as it is now.
    fn tell_effect(&self, id: ConnectionId, kind: EffectKind, new: bool) {
        if let Some(player) = self.players.get(&id)
            && let Some(effect) = player.effects.get(kind)
            && let Some(effect_id) = self.ids.mob_effect_id(kind.name())
        {
            let packet = update_packet(player.entity_id, effect_id, &effect, new);
            player.handle.send(Outgoing::Packet(packet));
        }
    }

    /// Tells a client that starts with a new player about all its effects.
    pub(super) fn send_effects(&self, id: ConnectionId) {
        if let Some(player) = self.players.get(&id) {
            for (kind, _) in player.effects.iter() {
                self.tell_effect(id, kind, false);
            }
        }
    }

    /// An effect of a player is gone.
    fn after_effect(&mut self, id: ConnectionId, kind: EffectKind) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        player.refresh_effect(kind);
        if let Some(effect_id) = self.ids.mob_effect_id(kind.name()) {
            let mut body = Vec::with_capacity(4);
            put_varint(player.entity_id as u32, &mut body);
            put_varint(effect_id, &mut body);
            player.handle.send(Outgoing::Packet(Packet {
                id: clientbound::REMOVE_MOB_EFFECT,
                body,
            }));
        }
        if player.health.needs_health_sync() {
            self.send_health(id);
        }
    }

    /// Lets the effects of all players act and run down.
    pub(super) fn tick_effects(&mut self) {
        let clock = self.tick;
        let mut ticked = Vec::new();
        for (&id, player) in &mut self.players {
            if player.health.dead || player.effects.is_empty() {
                continue;
            }
            // Absorption is over once it has taken all it can.
            let used_up =
                player.health.absorption <= 0.0 && player.effects.remove(EffectKind::Absorption);
            let mut tick = player.effects.tick(clock);
            if used_up {
                tick.ended.push(EffectKind::Absorption);
            }
            ticked.push((id, tick));
        }
        for (id, tick) in ticked {
            for act in tick.acts {
                self.act(id, act);
            }
            for kind in tick.changed {
                if let Some(player) = self.players.get_mut(&id) {
                    player.refresh_effect(kind);
                }
                self.tell_effect(id, kind, false);
            }
            for kind in tick.ended {
                self.after_effect(id, kind);
            }
        }
    }

    /// What an instant effect does, without the player having it.
    pub(super) fn act_at_once(&mut self, id: ConnectionId, kind: EffectKind, strength: u8) {
        if let Some(act) = kind.act(strength, 1) {
            self.act(id, act);
        }
    }

    fn act(&mut self, id: ConnectionId, act: Act) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let health = &mut player.health;
        // An act before this one may have killed them.
        if health.dead {
            return;
        }
        let vulnerable = takes_damage(player.game_mode);
        match act {
            Act::Heal(amount) => health.heal(amount),
            Act::Feed(level) => {
                /// Every point of food comes with this much saturation.
                const RICHNESS: f32 = 2.0;
                (health.food, health.saturation) = apply_food_values(
                    health.food,
                    health.saturation,
                    level,
                    level as f32 * RICHNESS,
                );
            }
            Act::Exhaust(amount) if vulnerable => health.add_exhaustion(amount),
            Act::Poison(amount) if vulnerable && health.health > 1.0 => {
                self.hurt_by_world(id, amount, Hazard::Magic);
                return;
            }
            Act::Harm(amount) if vulnerable => {
                self.hurt_by_world(id, amount, Hazard::Magic);
                return;
            }
            Act::Wither(amount) if vulnerable => {
                self.hurt_by_world(id, amount, Hazard::Wither);
                return;
            }
            _ => return,
        }
        if player.health.needs_health_sync() {
            self.send_health(id);
        }
    }
}

#[cfg(test)]
mod tests;
