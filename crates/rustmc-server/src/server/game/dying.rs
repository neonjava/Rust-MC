//! Who or what killed a player, and what everybody is told of it.
//!
//! Why: a death message names the killer in the language of each reader, and the last wounds
//! decide which one it is: somebody who was struck and then fell "was doomed to fall".
//! Done: translated messages for every way to die that RustMC has, for the chat and for the
//! screen of the dead; the start and end of a fight; the place of the last death.
//! TODO: weapons of mobs with a name, the colors of rare items, teams.
//!
//! Sources: `death.attack.*` and `death.fell.*` of the official language file, the
//! `message_id` of each `minecraft:damage_type`, and 90 deaths on the official Java 26.3
//! server (docs/provenance/deaths.md).

use std::collections::BTreeMap;
use std::sync::Arc;

use super::harm::Hazard;
use super::texts::{text, translated};
use super::{Game, Player};
use crate::item::ItemStack;
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::net::framing::Packet;
use crate::net::identity::uuid_text;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::join::{GameMode, OVERWORLD};
use crate::storage::items::stack_tag;
use crate::storage::nbt::{Tag, compound, write_network, write_payload};

/// For so long somebody is to blame for what happens to a player whom they struck.
const BLAMED_FOR: u64 = 100;
/// A fight is over after so long without a wound, and other wounds are forgotten.
const FIGHTS_FOR: u64 = 300;
const HURTS_FOR: u64 = 100;
/// How often that is looked at.
const LOOKS_EVERY: u64 = 20;
/// Falls that are longer have messages of their own.
const HIGH: f64 = 5.0;
/// All players get the name of a weapon and what it shows, and creative players choose both.
/// What takes more bytes than this is left out.
const MOST_SHOWN: usize = 4096;
/// Where the player file keeps the last death and the game mode before this one.
const LAST_DEATH: &str = "LastDeathLocation";
const LAST_MODE: &str = "previousPlayerGameType";

/// How clients translate the name of a falling block, with that of the block in it.
const FALLING: &str = "entity.minecraft.falling_block_type";

/// A mob, as messages name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Beast {
    /// Its name in the entity-type registry.
    pub kind: &'static str,
    pub uuid: [u8; 16],
}

/// Somebody who can be blamed for a death.
#[derive(Debug, Clone, PartialEq)]
pub enum Who {
    Mob(Beast),
    Player {
        name: String,
        uuid: [u8; 16],
        /// What they hold, if it has a name of its own.
        weapon: Option<ItemStack>,
    },
    /// A falling block.
    Block {
        name: String,
        uuid: [u8; 16],
    },
}

/// How somebody killed a player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Blow,
    Arrow,
    Explosion,
    /// A bottle that they threw.
    Spell,
    /// The fall of an anvil, or of a stalactite.
    Anvil,
    Stalactite,
}

/// What killed a player.
#[derive(Debug, Clone, PartialEq)]
pub enum Cause {
    /// Something that is not a creature.
    World(Hazard),
    By(How, Who),
}

/// What it costs a player in food to be hurt by somebody.
const EXHAUSTION: f32 = 0.1;

impl Cause {
    /// What it costs a player in food to lose health by it.
    pub fn exhaustion(&self) -> f32 {
        match self {
            Self::World(hazard) => hazard.exhaustion(),
            Self::By(How::Spell, _) => 0.0,
            Self::By(_, _) => EXHAUSTION,
        }
    }
}

/// What a player last held on to before they fell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Climbed(&'static str);

impl Climbed {
    /// That of a block that can be climbed.
    fn on(block: &str) -> Self {
        Self(match block {
            "minecraft:ladder" => "ladder",
            "minecraft:vine" => "vines",
            "minecraft:weeping_vines" | "minecraft:weeping_vines_plant" => "weeping_vines",
            "minecraft:twisting_vines" | "minecraft:twisting_vines_plant" => "twisting_vines",
            "minecraft:scaffolding" => "scaffolding",
            _ => "other_climbable",
        })
    }
}

/// A wound: by whom, or by the world.
type Wound = Option<Who>;

/// The longest fall of late.
#[derive(Debug, Clone, PartialEq)]
struct Fall {
    distance: f64,
    /// The wound before it.
    after: Option<Wound>,
    from: Option<Climbed>,
}

/// The wounds of a player of late.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Fight {
    /// Since when they fight with somebody.
    since: Option<u64>,
    /// When they were hurt last, and by whom.
    last: Option<(u64, Wound)>,
    fall: Option<Fall>,
    /// Who struck them last, and when.
    enemy: Option<(Who, u64)>,
    climbed: Option<Climbed>,
    /// How far they fell when they landed in this move.
    fell: f64,
}

impl Fight {
    /// Whether the wounds are forgotten by `now`.
    fn is_over(&self, now: u64) -> bool {
        let most = if self.since.is_some() {
            FIGHTS_FOR
        } else {
            HURTS_FOR
        };
        self.last.as_ref().is_some_and(|(at, _)| now - at > most)
    }

    /// Forgets the wounds. Returns how long the fight was, if there was one.
    fn end(&mut self, now: u64) -> Option<u64> {
        let since = self.since.take();
        (self.last, self.fall) = (None, None);
        since.map(|since| now - since)
    }

    /// Adds a wound. Returns whether a fight begins with it.
    fn hurt(&mut self, now: u64, by: Wound, fell: bool) -> bool {
        let longest = self.fall.as_ref().map_or(0.0, |fall| fall.distance);
        if fell && self.fell > longest {
            self.fall = Some(Fall {
                distance: self.fell,
                after: self.last.take().map(|(_, wound)| wound),
                from: self.climbed,
            });
        }
        let begins = by.is_some() && self.since.is_none();
        if begins {
            self.since = Some(now);
        }
        if let Some(who) = &by {
            self.enemy = Some((who.clone(), now));
        }
        self.last = Some((now, by));
        begins
    }

    fn enemy(&self, now: u64) -> Option<&Who> {
        let (who, at) = self.enemy.as_ref()?;
        (now - at <= BLAMED_FOR).then_some(who)
    }

    /// The key of the death message, and who is named in it besides the dead.
    fn message<'a>(&'a self, cause: &'a Cause, now: u64) -> (String, Option<&'a Who>) {
        match cause {
            Cause::By(how, who) => (format!("death.attack.{}", how.message_id(who)), Some(who)),
            Cause::World(Hazard::Fall) => {
                let high = self.fall.as_ref().filter(|fall| fall.distance > HIGH);
                match high.map(|fall| (&fall.after, fall.from)) {
                    Some((None, from)) => {
                        let from = from.map_or("generic", |climbed| climbed.0);
                        (format!("death.fell.accident.{from}"), None)
                    }
                    Some((Some(Some(who)), _)) => ("death.fell.assist".to_owned(), Some(who)),
                    Some((Some(None), _)) => ("death.fell.killer".to_owned(), None),
                    None => self.beside(Hazard::Fall, now),
                }
            }
            Cause::World(hazard) => self.beside(*hazard, now),
        }
    }

    /// The message for something that the world did, maybe with somebody around.
    fn beside(&self, hazard: Hazard, now: u64) -> (String, Option<&Who>) {
        let (id, enemy) = (hazard.message_id(), self.enemy(now));
        let with = if enemy.is_some() { ".player" } else { "" };
        (format!("death.attack.{id}{with}"), enemy)
    }
}

impl How {
    fn message_id(self, who: &Who) -> &'static str {
        match (self, who) {
            (Self::Blow, Who::Mob(_) | Who::Block { .. }) => "mob",
            (Self::Blow, Who::Player { .. }) => "player",
            (Self::Arrow, _) => "arrow",
            (Self::Explosion, _) => "explosion.player",
            (Self::Spell, _) => "indirectMagic",
            (Self::Anvil, _) => "anvil",
            (Self::Stalactite, _) => "fallingStalactite",
        }
    }
}

impl Hazard {
    /// The `message_id` of its damage type.
    fn message_id(self) -> &'static str {
        match self {
            Self::Fall => "fall",
            Self::Stalagmite => "stalagmite",
            Self::Void => "outOfWorld",
            Self::Starve => "starve",
            Self::Drown => "drown",
            Self::Lava => "lava",
            Self::Fire | Self::Campfire => "inFire",
            Self::Burning => "onFire",
            Self::Wall => "inWall",
            Self::HotFloor => "hotFloor",
            Self::Cactus => "cactus",
            Self::BerryBush => "sweetBerryBush",
            Self::Freeze => "freeze",
            Self::Cramming => "cramming",
            Self::Magic => "magic",
            Self::Spell => "indirectMagic",
            Self::Wither => "wither",
            Self::Lightning => "lightningBolt",
        }
    }
}

/// What a name shows to those who point at it.
fn shown_entity(kind: &str, uuid: &[u8; 16], name: Tag) -> Tag {
    let (parts, _) = uuid.as_chunks::<4>();
    let parts = parts.iter().map(|part| i32::from_be_bytes(*part));
    compound(&[
        ("action", text("show_entity")),
        ("id", text(kind)),
        ("uuid", Tag::IntArray(parts.collect())),
        ("name", name),
    ])
}

/// The name of a player as the chat shows it: a click begins a message to them.
pub(super) fn player_name(name: &str, uuid: &[u8; 16]) -> Tag {
    let click = [
        ("action", text("suggest_command")),
        ("command", text(&format!("/tell {name} "))),
    ];
    compound(&[
        ("text", text(name)),
        ("insertion", text(name)),
        ("click_event", compound(&click)),
        (
            "hover_event",
            shown_entity("minecraft:player", uuid, text(name)),
        ),
    ])
}

fn is_long(tag: &Tag) -> bool {
    let mut bytes = Vec::new();
    write_payload(tag, &mut bytes);
    bytes.len() > MOST_SHOWN
}

/// An item with a name of its own, in brackets.
fn item_name(stack: &ItemStack) -> Option<Tag> {
    let Tag::Compound(mut tags) = stack_tag(stack) else {
        return None;
    };
    let components = tags.get("components")?;
    let name = components.get("minecraft:custom_name")?.clone();
    if is_long(&name) {
        return None;
    }
    if is_long(components) {
        tags.remove("components");
    }
    let name = compound(&[
        ("text", text("")),
        ("extra", Tag::List(vec![name])),
        ("italic", Tag::Byte(1)),
    ]);
    if stack.count() == 1 {
        tags.remove("count");
    }
    tags.insert("action".to_owned(), text("show_item"));
    Some(compound(&[
        ("translate", text("chat.square_brackets")),
        ("with", Tag::List(vec![name])),
        ("color", text("white")),
        ("hover_event", Tag::Compound(tags)),
    ]))
}

impl Who {
    /// The name of a mob as clients translate it.
    fn key(kind: &str) -> String {
        format!("entity.{}", kind.replacen(':', ".", 1))
    }

    fn tag(&self) -> Tag {
        match self {
            Self::Player { name, uuid, .. } => player_name(name, uuid),
            Self::Mob(Beast { kind, uuid }) => {
                let key = Self::key(kind);
                let name = compound(&[("translate", text(&key))]);
                compound(&[
                    ("translate", text(&key)),
                    ("insertion", text(&uuid_text(uuid))),
                    ("hover_event", shown_entity(kind, uuid, name)),
                ])
            }
            Self::Block { name, uuid } => {
                let block = format!("block.{}", name.replacen(':', ".", 1));
                let with = Tag::List(vec![compound(&[("translate", text(&block))])]);
                let name = [("translate", text(FALLING)), ("with", with)];
                let kind = super::falling::FALLING_BLOCK_ENTITY_TYPE;
                let [key, block] = name.clone();
                compound(&[
                    key,
                    block,
                    ("insertion", text(&uuid_text(uuid))),
                    ("hover_event", shown_entity(kind, uuid, compound(&name))),
                ])
            }
        }
    }

    fn weapon(&self) -> Option<Tag> {
        match self {
            Self::Player { weapon, .. } => weapon.as_ref().and_then(item_name),
            Self::Mob(_) | Self::Block { .. } => None,
        }
    }

    /// For the log of the server.
    fn name(&self) -> &str {
        match self {
            Self::Player { name, .. } => name,
            Self::Mob(beast) => beast.kind,
            Self::Block { name, .. } => name,
        }
    }
}

impl Player {
    /// The player as somebody to blame.
    pub(super) fn blamed(&self) -> Who {
        let held = self.inventory.held_item();
        let named = held.filter(|stack| stack.components().custom_name_component().is_some());
        Who::Player {
            name: self.profile.name.clone(),
            uuid: self.profile.uuid,
            weapon: named.cloned(),
        }
    }

    /// Keeps something in the player's file.
    fn keep(&mut self, name: &str, tag: Tag) {
        let tags: &mut BTreeMap<String, Tag> = Arc::make_mut(&mut self.other_tags);
        tags.insert(name.to_owned(), tag);
    }

    /// Remembers the game mode before a change.
    pub(super) fn leave_mode(&mut self) {
        self.keep(LAST_MODE, Tag::Int(self.game_mode as i32));
    }
}

/// Where a player died last, from what their file holds.
pub(super) fn last_death(tags: &BTreeMap<String, Tag>) -> Option<[i32; 3]> {
    let death = tags.get(LAST_DEATH)?;
    if death.get("dimension")?.as_str()? != OVERWORLD {
        return None;
    }
    match death.get("pos")? {
        Tag::IntArray(place) => place.as_slice().try_into().ok(),
        _ => None,
    }
}

/// The game mode before this one, from what a player's file holds.
pub(super) fn previous_mode(tags: &BTreeMap<String, Tag>) -> Option<GameMode> {
    let id = tags.get(LAST_MODE)?.as_i32()?;
    [
        GameMode::Survival,
        GameMode::Creative,
        GameMode::Adventure,
        GameMode::Spectator,
    ]
    .into_iter()
    .find(|mode| *mode as i32 == id)
}

fn fight_begins() -> Packet {
    Packet {
        id: clientbound::PLAYER_COMBAT_ENTER,
        body: Vec::new(),
    }
}

fn fight_ends(ticks: u64) -> Packet {
    let mut body = Vec::new();
    put_varint(u32::try_from(ticks).unwrap_or(u32::MAX), &mut body);
    Packet {
        id: clientbound::PLAYER_COMBAT_END,
        body,
    }
}

impl Game {
    /// Remembers a wound of a player that takes `amount`, before they are told of it. What
    /// absorption takes on itself is none.
    pub(super) fn note_wound(&mut self, id: ConnectionId, amount: f32, cause: &Cause) {
        let now = self.tick;
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        if player.fight.is_over(now)
            && let Some(ticks) = player.fight.end(now)
        {
            player.handle.send(Outgoing::Packet(fight_ends(ticks)));
        }
        if amount <= player.health.absorption {
            return;
        }
        let (by, fell) = match cause {
            Cause::World(hazard) => (None, *hazard == Hazard::Fall),
            Cause::By(_, Who::Block { .. }) => (None, false),
            Cause::By(_, who) => (Some(who.clone()), false),
        };
        if player.fight.hurt(now, by, fell) {
            player.handle.send(Outgoing::Packet(fight_begins()));
        }
    }

    /// Ends the fights in which nobody was hurt for a while.
    pub(super) fn tick_fights(&mut self) {
        let now = self.tick;
        for player in self.players.values_mut() {
            let looks =
                (now + u64::from(player.entity_id.unsigned_abs())).is_multiple_of(LOOKS_EVERY);
            if looks
                && player.fight.is_over(now)
                && let Some(ticks) = player.fight.end(now)
            {
                player.handle.send(Outgoing::Packet(fight_ends(ticks)));
            }
        }
    }

    /// Remembers what a player holds on to, and how far they fell when they land.
    pub(super) fn note_climb(&mut self, id: ConnectionId, stood: bool) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        if player.on_ground {
            if stood && let Some(player) = self.players.get_mut(&id) {
                player.fight.climbed = None;
            }
            return;
        }
        let [x, y, z] = player.position.map(|part| part.floor() as i32);
        let block = self
            .state_name_at((x, y, z))
            .map(super::digging::base_block_name)
            .filter(|name| self.block_tags.contains("minecraft:climbable", name))
            .map(Climbed::on);
        if let Some(block) = block
            && let Some(player) = self.players.get_mut(&id)
        {
            player.fight.climbed = Some(block);
        }
    }

    /// Lets a player land who fell so far.
    pub(super) fn note_fall(&mut self, id: ConnectionId, distance: f64) {
        if let Some(player) = self.players.get_mut(&id) {
            player.fight.fell = distance;
        }
    }

    /// Remembers where a player died of `cause`, and returns the message about it.
    pub(super) fn last_words(&mut self, id: ConnectionId, cause: &Cause) -> Option<Tag> {
        let now = self.tick;
        let player = self.players.get_mut(&id)?;
        let place = player.position.map(|part| part.floor() as i32);
        let place = compound(&[
            ("dimension", text(OVERWORLD)),
            ("pos", Tag::IntArray(place.to_vec())),
        ]);
        player.keep(LAST_DEATH, place);
        let (mut key, who) = player.fight.message(cause, now);
        let name = &player.profile.name;
        let mut with = vec![player_name(name, &player.profile.uuid)];
        with.extend(who.map(Who::tag));
        let blames = matches!(cause, Cause::By(..)) || key == "death.fell.assist";
        if blames && let Some(weapon) = who.and_then(Who::weapon) {
            key.push_str(".item");
            with.push(weapon);
        }
        crate::server::log::event(
            "player_died",
            &[
                ("name", name),
                ("message", &key),
                ("by", &who.map_or("", Who::name)),
            ],
        );
        Some(translated(&key, with))
    }
}

impl Player {
    /// Ends the fight of one who died, and forgets it.
    pub(super) fn rest(&mut self, now: u64) {
        if let Some(since) = std::mem::take(&mut self.fight).since {
            self.handle.send(Outgoing::Packet(fight_ends(now - since)));
        }
    }
}

/// A text as the body of a packet, after what is in `body` already.
pub(super) fn put_text(tag: &Tag, body: &mut Vec<u8>) {
    write_network(tag, body);
}

#[cfg(test)]
mod tests;
