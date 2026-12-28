//! The game loop: the one thread that owns the shared world state and every
//! joined player, ticking at 20 TPS.
//!
//! Why: a single owner of world state needs no locks and makes every change
//! happen in a defined order; connections only exchange messages with it.
//! Done: joining at the terrain surface or where the player left,
//! duplicate-login replacement, keep-alive with timeout kicks, teleport
//! confirmation, chunk streaming around each player, persistence (see
//! `persist`), clean disconnect and save on shutdown.
//! The rules themselves (blocks, chat, commands, mobs, fluids and the rest) are
//! in the submodules, each with its own list of what is missing.

mod about;
mod animals;
mod appearance;
mod arrows;
pub mod attributes;
mod block_clicks;
mod block_news;
mod block_sounds;
mod blocks;
mod bottles;
mod chat;
mod chests;
mod clicks;
mod climbing;
mod combat;
mod command_run;
mod command_tree;
mod commands;
mod crafting;
mod crafting_table;
mod digging;
mod drops;
mod dying;
#[cfg(test)]
pub(crate) use drops::CREATIVE_DROP_COST;
mod eating;
pub mod effects;
mod entity_files;
mod explosion;
mod falling;
mod fire;
mod fluids;
mod furnaces;
mod game_rules;
mod gear;
mod growing;
mod harm;
mod health;
mod hunger;
mod inventory;
mod lightning;
mod mobs;
pub mod monsters;
mod movement;
mod particles;
mod paths;
mod players;
mod potions;
mod reach;
mod recipe_book;
mod shield;
mod signs;
mod sleep;
mod splashes;
mod stats;
mod stride;
mod texts;
#[cfg(test)]
pub(super) use texts::plain;
mod ticks;
mod tracking;
mod use_block;
mod using;
mod weather;
mod windows;
mod world_spawn;
mod xp;

pub use chat::Sender;
pub(in crate::server) use falling::heights::resting_height;
pub(in crate::server) use growing::{Growers, tree_names};
pub use hunger::Difficulty;
pub use players::PLAYER_ENTITY_TYPE;
mod persist;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use self::game_rules::{GameRule, GameRules};
use super::access::SharedAccess;
use super::config::ServerConfig;
use super::connection::{ConnectionHandle, ConnectionId, Event, Outgoing};
use super::items::ItemTable;
use super::join::{self, GameMode};
use super::join::{Spawn, SpawnInfo, ability, join_packets};
use super::log;
use super::ops::Ops;
use super::profiles::{Account, Profiles};
use super::world::store::ChunkStore;
use super::world::view::{View, chunk_of};
use super::world::workers::ColumnSource;
use crate::discovery_java::keepalive::KeepAliveTracker;
use crate::java_packets::play::{clientbound, serverbound};
use crate::java_wire::{put_nbt_text, put_nbt_translate, read_f32_be};
use crate::loot::LootTables;
use crate::net::chat_keys::ServiceKeys;
use crate::net::crypto::random_bytes;
use crate::net::framing::Packet;
use crate::net::identity::{GameProfile, uuid_text};
use crate::net::login::{ChatMode, JoinRequest};
use crate::protocol::chat::SignatureMemory;
use crate::protocol::ids::{DynamicRegistryIds, ProtocolIds};
use crate::protocol::movement::AcceptTeleportation;
use crate::recipes::Recipes;
use crate::registry_manifest::RegistryManifest;
use crate::storage::journal::Journal;
use crate::storage::players::{KeptStack, PlayerData};
use crate::storage::world_files::LevelData;
use crate::vanilla::feature::BlockTags;
use crate::vanilla::random::RandomSource;
use crate::world::inventory::PlayerInventory;
use monsters::spawning::lists::SpawnLists;

/// Length of one game tick at 20 ticks per second.
pub const TICK: Duration = Duration::from_millis(50);
/// Ticks between keep-alive challenges, and between two packets with the age of the world, as
/// on the official 26.3 server (docs/provenance/world-packets.md).
pub const KEEPALIVE_INTERVAL_TICKS: u64 = 300;
const TIME_INTERVAL_TICKS: u64 = 20;
/// Ticks in a Minecraft day.
pub const TICKS_PER_DAY: u64 = 24_000;
/// Ticks between unloads of unedited columns no player views.
pub const UNLOAD_INTERVAL_TICKS: u64 = 100;
/// Ticks between giving up on requested columns no player views any more.
pub const CANCEL_INTERVAL_TICKS: u64 = 10;
/// Game ticks per second.
pub const TICKS_PER_SECOND: u64 = 20;
/// World spawn column; players appear on the terrain surface here.
pub const SPAWN_XZ: [f64; 2] = [0.5, 0.5];

/// Disconnect messages.
pub mod reason {
    pub const TIMED_OUT: &str = "Timed out";
    pub const DUPLICATE: &str = "You logged in from another location";
    pub const SHUTDOWN: &str = "Server closed";
    pub const SLOW: &str = "Connection too slow";
    pub const BAD_PACKET: &str = "Invalid packet";
}

struct Player {
    profile: GameProfile,
    handle: ConnectionHandle,
    keepalive: KeepAliveTracker,
    last_keepalive_tick: u64,
    awaiting_teleport: Option<u32>,
    /// The id of the last teleport sent.
    next_teleport_id: u32,
    /// Player Chat Messages sent to them so far.
    chat_index: u32,
    /// Their key and chain of messages, once their client sent one.
    chat_session: Option<chat::ChatSession>,
    seen_messages: chat::SeenMessages,
    signature_memory: SignatureMemory,
    position: [f64; 3],
    yaw: f32,
    pitch: f32,
    game_mode: GameMode,
    /// Flying now, as the client last reported.
    flying: bool,
    /// Sneaking now, as the client last reported via `Player Input`.
    sneaking: bool,
    /// Displayed skin layers, as the client last sent them.
    skin_parts: u8,
    /// Main arm (`0` left, `1` right), as the client last sent it.
    main_hand: u8,
    /// Messages they want to see, as the client last sent it.
    chat_mode: ChatMode,
    /// Entity data as last sent to this player and their viewers.
    synced: appearance::PlayerEntityData,
    effects: effects::Effects,
    attributes: attributes::Attributes,
    /// The items whose modifiers are in `attributes`.
    gear: attributes::Gear,
    /// Last broadcast visible equipment `[main, off, feet, legs, chest, head]`.
    last_equipment: [Option<crate::item::ItemStack>; appearance::EQUIPMENT_SLOTS],
    /// Sprinting now, as reported via `Player Command` (cleared at food <= 6).
    sprinting: bool,
    /// Whether they swim: they began to sprint with their eyes under water.
    swims: bool,
    inventory: PlayerInventory,
    held: clicks::Held,
    /// The last window state id sent.
    window_state: u32,
    /// Open non-player container screen, if any.
    open_window: Option<windows::OpenWindow>,
    /// Counter for assigning container window ids (`1..=100`).
    next_window_id: u32,
    /// Open/filtering toggle state for the recipe book tabs.
    recipe_book: recipe_book::RecipeBookSettings,
    /// Saved stacks RustMC cannot read, written back unchanged.
    kept: Vec<KeptStack>,
    /// The other tags of their file, for those RustMC does not model.
    other_tags: Arc<std::collections::BTreeMap<String, crate::storage::nbt::Tag>>,
    /// What was counted of them, such as the time without sleep.
    statistics: crate::storage::statistics::Statistics,
    /// The items the journal or the player's file has.
    recorded: persist::Recorded,
    view: View,
    entity_id: i32,
    on_ground: bool,
    /// How much they moved lately.
    pace: movement::pace::Pace,
    /// The last action on a block that was handled and not yet acknowledged.
    handled: Option<u32>,
    /// Where other players think this one is; nothing while nobody sees them.
    told: Option<mobs::Told>,
    /// Which way the head points, which others see a tick after the player turned.
    head: f32,
    /// Whether something else about them changed, with which others are told their place.
    is_changed: bool,
    /// Entity ids of the other players spawned on this client.
    seen: HashSet<i32>,
    health: health::Health,
    hurt_ticks: u32,
    /// The damage of the hit that `hurt_ticks` protects from.
    last_hurt: f32,
    /// The tick from which the time until the next blow is counted.
    struck_at: u64,
    /// The last tick in which they struck or swung an arm, and how often.
    blows: (u64, u8),
    /// The tick of the last click on a block, and how many there were in it.
    touches: (u64, u8),
    /// The speed that hits and mobs gave them, as far as the server knows.
    drift: mobs::Drift,
    /// Whether the others, and maybe they, still have to be told of it.
    pushed: Option<combat::Pushed>,
    /// Until when others see them lie dead.
    lies_until: Option<u64>,
    feet: mobs::Voice,
    sway: splashes::Sway,
    fight: dying::Fight,
    xp: xp::PlayerXp,
    orbs: xp::Taking,
    chat_spam: chat::SpamCount,
    command_spam: chat::SpamCount,
    /// Creative-mode drop spam counter (decreases by 1 per tick).
    creative_drop_spam: u32,
    /// Active Survival block-breaking state.
    digging: Option<digging::ActiveDig>,
    /// A block that their client finished too early.
    unfinished: Option<digging::ActiveDig>,
    /// The item in use while the button is held.
    in_use: Option<using::InUse>,
    /// Items that cannot be used yet, and the tick from which they can.
    cooldowns: BTreeMap<String, u64>,
    /// The bed the player lies in, if they are asleep.
    asleep: Option<sleep::Asleep>,
    /// Since when a dead player waits for the chunks around their bed.
    revives_since: Option<u64>,
}

/// The world-owning game loop.
pub struct Game {
    config: Arc<ServerConfig>,
    manifest: Arc<RegistryManifest>,
    online: Arc<AtomicUsize>,
    source: Arc<ColumnSource>,
    store: ChunkStore,
    journal: Journal,
    journal_work: persist::JournalWork,
    containers: chests::Containers,
    furnaces: furnaces::Furnaces,
    ids: Arc<ProtocolIds>,
    dynamic_ids: DynamicRegistryIds,
    player_entity_type: Option<u32>,
    ops: Ops,
    access: SharedAccess,
    profiles: Profiles,
    /// What players' chat keys are checked with, once the service answered.
    chat_keys: Option<ServiceKeys>,
    items: ItemTable,
    block_tags: crate::vanilla::feature::BlockTags,
    /// What blocks stop players with, as far as it was needed.
    wall_shapes: movement::WallShapes,
    /// The same for animals and monsters.
    mob_walls: movement::WallShapes,
    /// What blocks mean to mobs that look for a way.
    grounds: paths::Grounds,
    /// How much more way mobs may look for in this tick.
    planner: paths::Planner,
    /// Set by `/stop`; the loop then shuts the server down.
    stop_requested: bool,
    tick_stats: stats::TickStats,
    recent_ticks: about::RecentTicks,
    started: Instant,
    loot: Option<LootTables>,
    /// Which monsters appear in which biome.
    spawn_lists: Option<SpawnLists>,
    /// What the blocks looked at so far mean to a monster that wants to appear.
    spawn_spots: monsters::spawning::place::Spots,
    /// Ticks until phantoms may come to players who do not sleep.
    phantoms_in: u32,
    game_rules: GameRules,
    recipes: Option<Recipes>,
    drops: HashMap<i32, drops::Dropped>,
    entity_work: entity_files::EntityWork,
    sign_writers: signs::SignWriters,
    animals: HashMap<i32, animals::Animal>,
    /// The blows since wolves last heard of them.
    blows: Vec<animals::Blow>,
    /// Mobs that players struck since the last tick.
    struck_mobs: Vec<i32>,
    falling: BTreeMap<i32, falling::FallingBlock>,
    resting_heights: falling::heights::RestingHeights,
    /// Which blocks grow as time passes, and which chunks do now.
    growers: growing::Growers,
    /// How each block state burns.
    burning: fire::BurningTable,
    growing: growing::Growing,
    block_shapes: explosion::shapes::Shapes,
    ticks: ticks::ScheduledTicks,
    monsters: HashMap<i32, monsters::Monster>,
    arrows: HashMap<i32, arrows::Arrow>,
    bottles: HashMap<i32, bottles::Bottle>,
    xp_orbs: HashMap<i32, xp::XpOrb>,
    item_entity_type: Option<u32>,
    falling_block_entity_type: Option<u32>,
    lightning: lightning::Lightning,
    fluid_states: fluids::FluidStates,
    lightning_type: Option<u32>,
    xp_orb_entity_type: Option<u32>,
    animal_types: animals::AnimalTypeIds,
    monster_types: monsters::MonsterTypeIds,
    random: RandomSource,
    /// Set while neighbours are being reshaped.
    reshaping: bool,
    /// The spawn block that is saved with the world, once it is known.
    world_spawn: Option<[i32; 3]>,
    /// Whether the world was made just now, so its spawn has to be chosen.
    new_world: bool,
    /// Changed blocks whose neighbours may have lost what held them, while
    /// `drop_unsupported` works through them; `None` at other times.
    support_checks: Option<VecDeque<(i32, i32, i32)>>,
    /// What changed since players were last told of blocks.
    block_news: block_news::BlockNews,
    players: HashMap<ConnectionId, Player>,
    next_entity_id: i32,
    /// Where new and respawning players appear.
    spawn: [f64; 3],
    seed: i64,
    tick: u64,
    day_time: u64,
    weather: weather::Weather,
    difficulty: hunger::Difficulty,
}

/// The world a game loop starts with: where columns come from, the columns
/// already loaded, the edit journal and the saved level data.
pub struct World {
    pub source: Arc<ColumnSource>,
    pub store: ChunkStore,
    pub journal: Journal,
    pub level: LevelData,
    /// Whether the world was made just now.
    pub new_world: bool,
}

/// Who may do what, and the item, block-tag, loot and recipe facts play needs.
pub struct Rules {
    pub ops: Ops,
    pub access: SharedAccess,
    pub profiles: Profiles,
    pub items: ItemTable,
    pub loot: Option<LootTables>,
    pub spawn_lists: Option<SpawnLists>,
    pub block_tags: BlockTags,
    pub recipes: Option<Recipes>,
}

/// First guess of the spawn point, before the spawn chunk is loaded and
/// the spawn is moved onto its ground (`persist::ground_in`): sea level.
fn first_spawn(sea_level: i32) -> [f64; 3] {
    let [x, z] = SPAWN_XZ;
    [x, f64::from(sea_level), z]
}

impl Game {
    pub fn new(
        config: Arc<ServerConfig>,
        manifest: Arc<RegistryManifest>,
        online: Arc<AtomicUsize>,
        world: World,
        rules: Rules,
        ids: Arc<ProtocolIds>,
    ) -> Self {
        let World {
            source,
            store,
            journal,
            level,
            new_world,
        } = world;
        let spawn = first_spawn(store.sea_level());
        let dynamic_ids = DynamicRegistryIds::from_manifest(&manifest);
        let player_entity_type = ids.entity_type_id(players::PLAYER_ENTITY_TYPE);
        let difficulty = config.difficulty;
        let animal_types = animals::AnimalTypeIds::from_ids(&ids);
        let monster_types = monsters::MonsterTypeIds::from_ids(&ids);
        let weather = weather::Weather::of_world(&source.files);
        let game_rules = GameRules::of_world(&source.files);
        let mut game = Self {
            player_entity_type,
            ops: rules.ops,
            access: rules.access,
            profiles: rules.profiles,
            chat_keys: None,
            items: rules.items,
            burning: fire::BurningTable::new(&source.tables, &rules.block_tags),
            block_tags: rules.block_tags,
            wall_shapes: movement::WallShapes::of_players(),
            mob_walls: movement::WallShapes::of_mobs(),
            grounds: paths::Grounds::default(),
            planner: paths::Planner::default(),
            stop_requested: false,
            tick_stats: stats::TickStats::default(),
            recent_ticks: about::RecentTicks::default(),
            started: Instant::now(),
            loot: rules.loot,
            spawn_lists: rules.spawn_lists,
            spawn_spots: Default::default(),
            phantoms_in: 0,
            game_rules,
            recipes: rules.recipes,
            drops: HashMap::new(),
            entity_work: entity_files::EntityWork::default(),
            sign_writers: signs::SignWriters::default(),
            animals: HashMap::new(),
            blows: Vec::new(),
            struck_mobs: Vec::new(),
            falling: BTreeMap::new(),
            resting_heights: Default::default(),
            growers: growing::Growers::new(&source.tables),
            growing: Default::default(),
            block_shapes: Default::default(),
            ticks: ticks::ScheduledTicks::default(),
            monsters: HashMap::new(),
            arrows: HashMap::new(),
            bottles: HashMap::new(),
            xp_orbs: HashMap::new(),
            item_entity_type: ids.entity_type_id(drops::ITEM_ENTITY_TYPE),
            lightning: lightning::Lightning::new(&source.tables),
            fluid_states: fluids::FluidStates::new(&source.tables),
            lightning_type: ids.entity_type_id(lightning::LIGHTNING_BOLT),
            falling_block_entity_type: ids.entity_type_id(falling::FALLING_BLOCK_ENTITY_TYPE),
            xp_orb_entity_type: ids.entity_type_id(xp::XP_ORB_ENTITY_TYPE),
            animal_types,
            monster_types,
            difficulty,
            random: RandomSource::from_world_seed(level.seed as u64),
            reshaping: false,
            world_spawn: level.spawn,
            new_world,
            support_checks: None,
            block_news: block_news::BlockNews::default(),
            ids,
            dynamic_ids,
            config,
            manifest,
            online,
            source,
            store,
            journal,
            journal_work: persist::JournalWork::default(),
            containers: chests::Containers::default(),
            furnaces: furnaces::Furnaces::default(),
            players: HashMap::new(),
            next_entity_id: 1,
            spawn,
            seed: level.seed,
            tick: level.world_age,
            day_time: level.day_time,
            weather,
        };
        game.adopt_old_animals();
        game
    }

    /// Runs until `shutdown` is set, then disconnects every player.
    pub fn run(mut self, events: &Receiver<Event>, shutdown: &AtomicBool) {
        let mut next_tick = Instant::now() + TICK;
        while !shutdown.load(Ordering::SeqCst) {
            let now = Instant::now();
            if now >= next_tick {
                self.tick();
                let took = now.elapsed();
                self.tick_stats.record(took, TICK);
                self.recent_ticks.record(now, took);
                self.report_tick_stats();
                next_tick += TICK;
                if next_tick < now {
                    // Fell behind by more than a tick: skip, do not burst.
                    next_tick = now + TICK;
                }
                continue;
            }
            match events.recv_timeout(next_tick - now) {
                Ok(event) => self.handle(event),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if self.stop_requested {
                // The accept loop and connections watch the same flag.
                shutdown.store(true, Ordering::SeqCst);
            }
        }
        let online_ids: Vec<ConnectionId> = self.players.keys().copied().collect();
        for id in online_ids {
            self.throw_held(id);
            self.close_open_window(id, false);
        }
        for player in self.players.values() {
            disconnect(&player.handle, reason::SHUTDOWN);
        }
        self.persist_falling_on_shutdown();
        self.save_all();
        self.players.clear();
        self.online.store(0, Ordering::Relaxed);
    }

    /// Handles one inbox event.
    pub fn handle(&mut self, event: Event) {
        match event {
            Event::ChunkReady(ready) => {
                let (cx, cz) = (ready.column.x, ready.column.z);
                if ready.saved {
                    self.add_saved_block_entities((cx, cz), &ready.block_entities);
                } else {
                    // A chunk generated just now holds nothing to read.
                    self.furnaces.loaded_chunks.insert((cx, cz));
                    if !ready.damaged {
                        self.containers.loaded_chunks.insert((cx, cz));
                    }
                }
                let is_first = !self.store.is_loaded((cx, cz));
                let is_new_land = is_first && !ready.saved && !ready.damaged;
                if is_first {
                    self.add_saved_entities((cx, cz), &ready.entities);
                    self.load_chunk_ticks(
                        (cx, cz),
                        ready.column.block_ticks(),
                        ready.column.fluid_ticks(),
                    );
                }
                self.store.insert(*ready);
                if is_new_land {
                    self.settle_herds((cx, cz));
                }
            }
            Event::Joined { handle, join } => self.join(handle, *join),
            Event::Packet { id, packet } => self.packet(id, packet),
            Event::Console(line) => self.run_command(chat::Sender::Console, &line),
            Event::ProfileLookedUp(answer) => self.profile_looked_up(*answer),
            Event::ChatKeys(keys) => self.chat_keys = Some(*keys),
            Event::Left { id, reason } => {
                if let Some(player) = self.take_leaving_player(id) {
                    log::event(
                        "player_left",
                        &[("name", &player.profile.name), ("reason", &reason)],
                    );
                }
            }
        }
    }

    fn join(&mut self, handle: ConnectionHandle, join: JoinRequest) {
        let profile = join.profile;
        // Checked again here: a ban or whitelist change can land while the
        // player is still configuring, after the check at login.
        if let Some(refusal) = self
            .access
            .read(|access| access.check(&profile, handle.peer.ip()))
        {
            log::event("player_refused", &[("name", &profile.name)]);
            disconnect_refused(&handle, &refusal);
            return;
        }
        // Commands about this player then work after they have left, too.
        self.profiles.remember(Account {
            uuid: profile.uuid,
            name: profile.name.clone(),
        });
        let duplicates: Vec<ConnectionId> = self
            .players
            .iter()
            .filter(|(_, p)| p.profile.uuid == profile.uuid)
            .map(|(id, _)| *id)
            .collect();
        for id in duplicates {
            if let Some(old) = self.take_leaving_player(id) {
                disconnect(&old.handle, reason::DUPLICATE);
            }
        }
        // Counted now: the join below may still fail and return early.
        self.online.store(self.players.len(), Ordering::Relaxed);
        let entity_id = self.next_entity_id;
        self.next_entity_id = self.next_entity_id.wrapping_add(1).max(1);
        let teleport_id = 1;
        let saved = self.load_player(&profile);
        let statistics = self.load_statistics(&profile);
        let data = saved.unwrap_or_else(|| {
            let mode = self.config.game_mode;
            PlayerData::new(self.arrival(mode), mode)
        });
        let position = data.position;
        let view_distance = self.view_distance_for(join.settings.view_distance);
        let spawn = Spawn {
            entity_id,
            info: SpawnInfo {
                seed: self.seed,
                game_mode: data.game_mode,
                previous_mode: dying::previous_mode(&data.other),
                last_death: dying::last_death(&data.other),
                sea_level: self.store.sea_level(),
            },
            flying: data.flying,
            position,
            yaw: data.yaw,
            pitch: data.pitch,
            teleport_id,
            view_distance: self.config.view_distance,
            max_players: self.config.max_players as u32,
            online_mode: self.config.online_mode,
            secure_chat: self.needs_chat_key(),
            clock: self.day_clock(),
            reduced_debug_info: self.game_rules.is_on(GameRule::ReducedDebugInfo),
            immediate_respawn: self.game_rules.is_on(GameRule::ImmediateRespawn),
            limited_crafting: self.game_rules.is_on(GameRule::LimitedCrafting),
            world_age: self.tick,
            compass: self.compass_target(),
            weather: self.weather.shown(),
        };
        let packets = match join_packets(&spawn, &self.manifest) {
            Ok(packets) => packets,
            Err(error) => {
                log::event("join_failed", &[("name", &profile.name), ("error", &error)]);
                handle.close();
                return;
            }
        };
        if !packets
            .into_iter()
            .all(|p| handle.send(Outgoing::Packet(p)))
        {
            handle.close();
            return;
        }
        log::event(
            "player_joined",
            &[
                ("name", &profile.name),
                ("uuid", &uuid_text(&profile.uuid)),
                ("peer", &handle.peer),
                ("view_distance", &view_distance),
            ],
        );
        let id = handle.id;
        self.players.insert(
            id,
            Player {
                profile,
                handle,
                keepalive: KeepAliveTracker::default(),
                last_keepalive_tick: self.tick,
                awaiting_teleport: Some(teleport_id),
                next_teleport_id: teleport_id,
                chat_index: 0,
                chat_session: None,
                seen_messages: chat::SeenMessages::default(),
                signature_memory: SignatureMemory::default(),
                position,
                yaw: data.yaw,
                pitch: data.pitch,
                game_mode: data.game_mode,
                flying: data.flying,
                sneaking: false,
                skin_parts: join.settings.skin_parts,
                chat_mode: join.settings.chat_mode,
                main_hand: join.settings.main_hand,
                synced: appearance::PlayerEntityData::DEFAULTS,
                effects: effects::Effects::restored(&data.other),
                attributes: attributes::Attributes::restored(&data.other),
                gear: attributes::Gear::default(),
                last_equipment: appearance::visible_equipment(&data.inventory),
                sprinting: false,
                swims: false,
                health: health::Health::restored(&data, position[1]),
                hurt_ticks: 0,
                last_hurt: 0.0,
                struck_at: self.tick,
                blows: (self.tick, 0),
                touches: (self.tick, 0),
                drift: mobs::Drift::default(),
                pushed: None,
                lies_until: None,
                feet: mobs::Voice::default(),
                sway: splashes::Sway::default(),
                fight: dying::Fight::default(),
                xp: xp::PlayerXp::from_data(&data),
                recorded: persist::Recorded::of(&data.inventory),
                inventory: data.inventory,
                kept: data.kept,
                other_tags: data.other,
                statistics,
                held: clicks::Held::default(),
                window_state: 0,
                open_window: None,
                next_window_id: 0,
                recipe_book: recipe_book::RecipeBookSettings::default(),
                view: View::new(chunk_of(position[0], position[2]), view_distance),
                entity_id,
                on_ground: false,
                pace: movement::pace::Pace::default(),
                handled: None,
                told: None,
                head: 0.0,
                is_changed: false,
                seen: HashSet::new(),
                chat_spam: chat::SpamCount::default(),
                command_spam: chat::SpamCount::default(),
                creative_drop_spam: 0,
                orbs: xp::Taking::default(),
                digging: None,
                unfinished: None,
                in_use: None,
                cooldowns: BTreeMap::new(),
                asleep: None,
                revives_since: None,
            },
        );
        if let Some(player) = self.players.get_mut(&id) {
            player.restore_sleep();
            player.refresh_effects();
        }
        self.online.store(self.players.len(), Ordering::Relaxed);
        self.announce(id);
        self.send_permission_level(id);
        self.send_own_entity_data(id);
        if let Some(player) = self.players.get_mut(&id) {
            player.synced = appearance::PlayerEntityData::of(player);
        }
        self.send_effects(id);
        self.send_inventory(id);
        self.send_health(id);
        self.send_experience(id);
        self.send_difficulty(id);
        self.send_recipe_book(id);
    }

    fn packet(&mut self, id: ConnectionId, packet: Packet) {
        let body = packet.body.as_slice();
        let gear = self.gear_before(id, packet.id);
        let routed = match packet.id {
            serverbound::SET_CREATIVE_MODE_SLOT => Some(self.creative_slot(id, body)),
            serverbound::SET_CARRIED_ITEM => Some(self.carried_item(id, body)),
            serverbound::PLAYER_ACTION => Some(self.player_action(id, body)),
            serverbound::PLAYER_COMMAND => Some(self.player_command(id, body)),
            serverbound::PLAYER_INPUT => Some(self.player_input(id, body)),
            serverbound::PUNCH => Some(self.punch(id, body)),
            serverbound::CLIENT_INFORMATION => Some(self.client_information(id, body)),
            serverbound::USE_ITEM_ON => Some(self.use_item_on(id, body)),
            serverbound::MOVE_PLAYER_POS
            | serverbound::MOVE_PLAYER_POS_ROT
            | serverbound::MOVE_PLAYER_ROT
            | serverbound::MOVE_PLAYER_STATUS_ONLY => Some(self.move_player(id, packet.id, body)),
            serverbound::CONTAINER_CLICK => Some(self.container_click(id, body)),
            serverbound::CONTAINER_CLOSE => Some(self.container_close(id, body)),
            serverbound::PLACE_RECIPE => Some(self.place_recipe(id, body)),
            serverbound::RECIPE_BOOK_CHANGE_SETTINGS => {
                Some(self.recipe_book_change_settings(id, body))
            }
            serverbound::RECIPE_BOOK_SEEN_RECIPE => Some(self.recipe_book_seen_recipe(id, body)),
            serverbound::SIGN_UPDATE => Some(self.sign_update(id, body)),
            serverbound::USE_ITEM => Some(self.use_item(id, body)),
            serverbound::INTERACT => Some(self.interact_entity(id, body)),
            serverbound::ATTACK => Some(self.attack_entity(id, body)),
            serverbound::CHAT => Some(self.chat(id, body)),
            serverbound::CHAT_ACK => Some(self.chat_seen(id, body)),
            serverbound::CHAT_SESSION_UPDATE => Some(self.chat_session(id, body)),
            serverbound::CLIENT_COMMAND => Some(self.client_command(id, body)),
            serverbound::CHAT_COMMAND | serverbound::CHAT_COMMAND_SIGNED => {
                Some(self.chat_command(id, packet.id, body))
            }
            _ => None,
        };
        if let Some(result) = routed {
            match (result, gear) {
                (Err(text), _) => self.remove_player(id, text),
                (Ok(()), Some(before)) => self.hear_new_gear(id, &before),
                (Ok(()), None) => {}
            }
            return;
        }
        let tick = self.tick;
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let body = packet.body.as_slice();
        let kick = match packet.id {
            serverbound::KEEP_ALIVE => match <[u8; 8]>::try_from(body) {
                Ok(bytes) => player
                    .keepalive
                    .handle_response(tick, Instant::now(), i64::from_be_bytes(bytes))
                    .map_err(|_| reason::TIMED_OUT),
                Err(_) => Err(reason::BAD_PACKET),
            },
            serverbound::ACCEPT_TELEPORTATION => match AcceptTeleportation::decode(body) {
                Ok(confirmed) => {
                    if player.awaiting_teleport == u32::try_from(confirmed.teleport_id).ok() {
                        player.awaiting_teleport = None;
                        // They may have turned since it was sent.
                        if let Some([yaw, pitch]) = confirmed.target_rot {
                            (player.yaw, player.pitch) = (yaw, pitch);
                        }
                        player.pace.restart(player.position);
                        player.drift = mobs::Drift::default();
                    }
                    Ok(())
                }
                Err(_) => Err(reason::BAD_PACKET),
            },
            serverbound::CLIENT_TICK_END => {
                player.pace.client_tick();
                Ok(())
            }
            serverbound::PLAYER_ABILITIES => match body {
                [flags] => {
                    let allowed = player.game_mode.ability_flags() & ability::ALLOW_FLYING != 0;
                    player.flying = allowed && flags & ability::FLYING != 0;
                    Ok(())
                }
                _ => Err(reason::BAD_PACKET),
            },
            serverbound::CHUNK_BATCH_RECEIVED => match read_f32_be(body) {
                Ok((rate, [])) => {
                    player.view.batch_received(rate);
                    Ok(())
                }
                _ => Err(reason::BAD_PACKET),
            },
            _ => Ok(()),
        };
        if let Err(text) = kick {
            self.remove_player(id, text);
        }
    }

    fn tick(&mut self) {
        self.tick += 1;
        self.sync_journal();
        // The day clock counts on past one day, as vanilla's does; clients
        // and queries take it modulo a day.
        if self.game_rules.is_on(GameRule::AdvanceTime) {
            self.day_time = self.day_time.saturating_add(1);
        }
        let tick = self.tick;
        let mut dropped = Vec::new();
        for (id, player) in &mut self.players {
            player.chat_spam.tick();
            player.command_spam.tick();
            if player.keepalive.is_timed_out(tick) {
                dropped.push((*id, reason::TIMED_OUT));
                continue;
            }
            let mut healthy = !player.handle.is_behind();
            if healthy
                && !player.keepalive.has_pending_challenge()
                && tick - player.last_keepalive_tick >= KEEPALIVE_INTERVAL_TICKS
            {
                let mut challenge = [0u8; 8];
                healthy = random_bytes(&mut challenge).is_ok()
                    && player
                        .keepalive
                        .issue_challenge(tick, Instant::now(), i64::from_be_bytes(challenge))
                        .is_ok()
                    && player.handle.send(Outgoing::Packet(Packet {
                        id: clientbound::KEEP_ALIVE,
                        body: challenge.to_vec(),
                    }));
                player.last_keepalive_tick = tick;
            }
            healthy = healthy
                && player
                    .view
                    .resize()
                    .into_iter()
                    .all(|out| player.handle.send(out));
            if healthy && let Some(batch) = player.view.next_batch(&mut self.store) {
                healthy = batch.into_iter().all(|out| player.handle.send(out));
            }
            if !healthy {
                dropped.push((*id, reason::SLOW));
            }
        }
        for (id, text) in dropped {
            self.remove_player(id, text);
        }
        if tick.is_multiple_of(TIME_INTERVAL_TICKS) {
            self.broadcast(join::age(tick));
        }
        if tick.is_multiple_of(players::LATENCY_INTERVAL_TICKS) {
            self.tell_latencies();
        }
        self.tick_pace();
        // Changes go to those who already see a player before new viewers
        // get the player whole.
        self.sync_entity_data();
        self.tell_pushes(combat::Told::Next);
        self.track_animals(mobs::Pass::BeforeSteps);
        self.track_monsters(mobs::Pass::BeforeSteps);
        self.tell_struck_mobs();
        self.bury_players();
        self.track_players();
        self.sync_equipment();
        self.tick_using();
        self.tick_scheduled();
        self.tick_growing();
        self.tick_weather();
        self.tick_lightning();
        // What digs, falls, moves or explodes from here on changes blocks that are told of in
        // the next tick, as on the official server.
        self.tell_changed_blocks();
        self.tick_digging();
        self.tick_sign_writers();
        self.tick_drops();
        self.tick_xp_orbs();
        self.tick_animals();
        self.tick_monsters();
        self.tick_arrows();
        self.tick_bottles();
        self.push_mobs_apart();
        self.tell_pushes(combat::Told::AfterDrift);
        // After all whom a block may hit, who are older than it.
        self.tick_falling();
        self.tick_furnaces();
        self.tick_open_windows();
        self.tick_effects();
        self.tick_health();
        self.tick_harm();
        self.tick_fights();
        self.tick_sways();
        self.tick_sleep();
        self.tick_revivals();
        self.tick_attributes();
        for player in self.players.values_mut() {
            player.send_acknowledgement();
        }
        if tick.is_multiple_of(self.config.autosave_interval_seconds * TICKS_PER_SECOND) {
            self.save_all();
        }
        if tick.is_multiple_of(CANCEL_INTERVAL_TICKS) {
            let players = &self.players;
            self.store.cancel_unviewed(|position| {
                players
                    .values()
                    .any(|p| p.view.touches(position) || p.waits_for(position))
            });
        }
        if tick.is_multiple_of(UNLOAD_INTERVAL_TICKS) {
            let players = &self.players;
            let falling_chunks: HashSet<(i32, i32)> = self
                .falling
                .values()
                .map(falling::FallingBlock::chunk)
                .collect();
            let spawn_chunks = self.spawn_chunks();
            let unloaded = self.store.unload_unviewed(|position| {
                spawn_chunks.contains(&position)
                    || falling_chunks.contains(&position)
                    || self.entity_work.is_unsaved(position)
                    || players
                        .values()
                        .any(|p| p.view.contains(position) || p.waits_for(position))
            });
            self.store.set_players(self.players.len());
            self.unload_chunk_ticks(&unloaded);
            let unloaded: HashSet<(i32, i32)> = unloaded.into_iter().collect();
            self.forget_entities(|chunk| unloaded.contains(&chunk));
            self.prune_unloaded_containers();
            self.prune_unloaded_furnaces();
        }
    }

    /// Disconnects a player with `text`, saving their state first.
    fn remove_player(&mut self, id: ConnectionId, text: &str) {
        if let Some(player) = self.take_leaving_player(id) {
            log_removed(&player, text);
            disconnect(&player.handle, text);
        }
    }

    /// Disconnects a player with a translated message, saving their state first.
    fn remove_player_translated(&mut self, id: ConnectionId, key: &str) {
        if let Some(player) = self.take_leaving_player(id) {
            log_removed(&player, key);
            disconnect_translated(&player.handle, key);
        }
    }

    /// Takes a leaving player out of the game: returns what they held to
    /// their inventory, journals and then writes their file, and tells the
    /// others. Every way of leaving goes through here.
    fn take_leaving_player(&mut self, id: ConnectionId) -> Option<Player> {
        self.cancel_dig(id);
        self.stop_using(id);
        let was_asleep = self.get_up(id);
        self.throw_held(id);
        self.close_open_window(id, false);
        self.journal_player(id);
        let player = self.players.remove(&id)?;
        self.save_player(&player);
        self.online.store(self.players.len(), Ordering::Relaxed);
        self.depart(&player.profile, player.entity_id);
        if was_asleep {
            self.announce_sleepers();
        }
        Some(player)
    }

    /// Players currently joined.
    pub fn player_count(&self) -> usize {
        self.players.len()
    }
}

/// Sends a play-phase Disconnect and closes the connection.
pub fn disconnect(handle: &ConnectionHandle, text: &str) {
    let mut body = Vec::new();
    if put_nbt_text(text, &mut body).is_ok() {
        let _ = handle.send(Outgoing::Packet(Packet {
            id: clientbound::DISCONNECT,
            body,
        }));
    }
    handle.close();
}

/// Disconnects a player who may not join, with vanilla's ban or whitelist
/// message; a ban reason too long for the packet falls back to the reason key.
fn disconnect_refused(handle: &ConnectionHandle, refusal: &super::access::Refusal) {
    match refusal.to_network_nbt() {
        Ok(body) => {
            let _ = handle.send(Outgoing::Packet(Packet {
                id: clientbound::DISCONNECT,
                body,
            }));
            handle.close();
        }
        Err(_) => disconnect_translated(handle, "multiplayer.disconnect.banned"),
    }
}

/// Logs a player whom the server disconnected.
fn log_removed(player: &Player, reason: &str) {
    crate::server::log::event(
        "player_left",
        &[("name", &player.profile.name), ("reason", &reason)],
    );
}

/// Like [`disconnect`], with a translation key the client shows in its own
/// language, as the official server does for bans and the whitelist.
pub fn disconnect_translated(handle: &ConnectionHandle, key: &str) {
    let mut body = Vec::new();
    if put_nbt_translate(key, &mut body).is_ok() {
        let _ = handle.send(Outgoing::Packet(Packet {
            id: clientbound::DISCONNECT,
            body,
        }));
    }
    handle.close();
}
