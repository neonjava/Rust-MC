//! Game rules: settings of a world that change how it works.
//!
//! Why: server owners set them for each world (keeping items after a death, no
//! damage between players, how fast plants grow), and worlds of the official
//! server come with their own.
//! Done: the `gamerule` command for all rules of 26.3, the saved
//! `game_rules.dat`, what clients are told, and the rules marked as working in
//! [`RULES`]; the value of the others is kept.
//! TODO: the rules of what RustMC does not have yet (raids, portals, TNT, ...).
//!
//! Sources: every rule asked and changed on the official Java 26.3 server
//! (docs/provenance/game-rules.md); the registry `game_rule` of its reports.

use super::Game;
use crate::server::connection::Outgoing;
use crate::server::join::{EVENT_IMMEDIATE_RESPAWN, EVENT_LIMITED_CRAFTING, game_event};
use crate::server::log;
use crate::storage::nbt::Tag;
use crate::storage::world_files::{SavedRules, WorldFiles};

const NAMESPACE: &str = "minecraft:";
/// Entity events that hide and show details on a player's debug screen.
const EVENT_REDUCE_DEBUG: u8 = 22;
const EVENT_FULL_DEBUG: u8 = 23;

/// A game rule of 26.3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameRule {
    AdvanceTime,
    AdvanceWeather,
    AllowEnteringNetherUsingPortals,
    BlockDrops,
    BlockExplosionDropDecay,
    CommandBlockOutput,
    CommandBlocksWork,
    DrowningDamage,
    ElytraMovementCheck,
    EnderPearlsVanishOnDeath,
    EntityDrops,
    FallDamage,
    FireDamage,
    FireSpreadRadiusAroundPlayer,
    ForgiveDeadPlayers,
    FreezeDamage,
    GlobalSoundEvents,
    ImmediateRespawn,
    KeepInventory,
    LavaSourceConversion,
    LimitedCrafting,
    LocatorBar,
    LogAdminCommands,
    MaxBlockModifications,
    MaxCommandForks,
    MaxCommandSequenceLength,
    MaxEntityCramming,
    MaxSnowAccumulationHeight,
    MobDrops,
    MobExplosionDropDecay,
    MobGriefing,
    NaturalHealthRegeneration,
    PlayerMovementCheck,
    PlayersNetherPortalCreativeDelay,
    PlayersNetherPortalDefaultDelay,
    PlayersSleepingPercentage,
    ProjectilesCanBreakBlocks,
    Pvp,
    Raids,
    RandomTickSpeed,
    ReducedDebugInfo,
    RespawnRadius,
    SendCommandFeedback,
    ShowAdvancementMessages,
    ShowDeathMessages,
    SpawnMobs,
    SpawnMonsters,
    SpawnPatrols,
    SpawnPhantoms,
    SpawnWanderingTraders,
    SpawnWardens,
    SpawnerBlocksWork,
    SpectatorsGenerateChunks,
    SpreadVines,
    TntExplodes,
    TntExplosionDropDecay,
    UniversalAnger,
    WaterSourceConversion,
}

/// What a rule can be set to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `true` or `false`, kept as 1 and 0.
    Switch,
    /// A whole number from the first to the second.
    Number(i32, i32),
}

const SWITCH: Kind = Kind::Switch;

struct Rule {
    rule: GameRule,
    name: &'static str,
    kind: Kind,
    default: i32,
    /// Whether RustMC acts on it.
    works: bool,
}

const fn rule(rule: GameRule, name: &'static str, kind: Kind, default: i32, works: bool) -> Rule {
    Rule {
        rule,
        name,
        kind,
        default,
        works,
    }
}

/// Every rule at the place of its number.
#[rustfmt::skip]
const RULES: [Rule; 58] = [
    rule(GameRule::AdvanceTime, "minecraft:advance_time", SWITCH, 1, true),
    rule(GameRule::AdvanceWeather, "minecraft:advance_weather", SWITCH, 1, true),
    rule(GameRule::AllowEnteringNetherUsingPortals, "minecraft:allow_entering_nether_using_portals", SWITCH, 1, false),
    rule(GameRule::BlockDrops, "minecraft:block_drops", SWITCH, 1, true),
    rule(GameRule::BlockExplosionDropDecay, "minecraft:block_explosion_drop_decay", SWITCH, 1, false),
    rule(GameRule::CommandBlockOutput, "minecraft:command_block_output", SWITCH, 1, false),
    rule(GameRule::CommandBlocksWork, "minecraft:command_blocks_work", SWITCH, 1, false),
    rule(GameRule::DrowningDamage, "minecraft:drowning_damage", SWITCH, 1, true),
    rule(GameRule::ElytraMovementCheck, "minecraft:elytra_movement_check", SWITCH, 1, false),
    rule(GameRule::EnderPearlsVanishOnDeath, "minecraft:ender_pearls_vanish_on_death", SWITCH, 1, false),
    rule(GameRule::EntityDrops, "minecraft:entity_drops", SWITCH, 1, false),
    rule(GameRule::FallDamage, "minecraft:fall_damage", SWITCH, 1, true),
    rule(GameRule::FireDamage, "minecraft:fire_damage", SWITCH, 1, true),
    rule(GameRule::FireSpreadRadiusAroundPlayer, "minecraft:fire_spread_radius_around_player", Kind::Number(-1, i32::MAX), 128, false),
    rule(GameRule::ForgiveDeadPlayers, "minecraft:forgive_dead_players", SWITCH, 1, false),
    rule(GameRule::FreezeDamage, "minecraft:freeze_damage", SWITCH, 1, true),
    rule(GameRule::GlobalSoundEvents, "minecraft:global_sound_events", SWITCH, 1, false),
    rule(GameRule::ImmediateRespawn, "minecraft:immediate_respawn", SWITCH, 0, true),
    rule(GameRule::KeepInventory, "minecraft:keep_inventory", SWITCH, 0, true),
    rule(GameRule::LavaSourceConversion, "minecraft:lava_source_conversion", SWITCH, 0, true),
    rule(GameRule::LimitedCrafting, "minecraft:limited_crafting", SWITCH, 0, false),
    rule(GameRule::LocatorBar, "minecraft:locator_bar", SWITCH, 1, false),
    rule(GameRule::LogAdminCommands, "minecraft:log_admin_commands", SWITCH, 1, true),
    rule(GameRule::MaxBlockModifications, "minecraft:max_block_modifications", Kind::Number(1, i32::MAX), 32768, false),
    rule(GameRule::MaxCommandForks, "minecraft:max_command_forks", Kind::Number(0, i32::MAX), 65536, false),
    rule(GameRule::MaxCommandSequenceLength, "minecraft:max_command_sequence_length", Kind::Number(0, i32::MAX), 65536, false),
    rule(GameRule::MaxEntityCramming, "minecraft:max_entity_cramming", Kind::Number(0, i32::MAX), 24, true),
    rule(GameRule::MaxSnowAccumulationHeight, "minecraft:max_snow_accumulation_height", Kind::Number(0, 8), 1, true),
    rule(GameRule::MobDrops, "minecraft:mob_drops", SWITCH, 1, true),
    rule(GameRule::MobExplosionDropDecay, "minecraft:mob_explosion_drop_decay", SWITCH, 1, true),
    rule(GameRule::MobGriefing, "minecraft:mob_griefing", SWITCH, 1, true),
    rule(GameRule::NaturalHealthRegeneration, "minecraft:natural_health_regeneration", SWITCH, 1, true),
    rule(GameRule::PlayerMovementCheck, "minecraft:player_movement_check", SWITCH, 1, true),
    rule(GameRule::PlayersNetherPortalCreativeDelay, "minecraft:players_nether_portal_creative_delay", Kind::Number(0, i32::MAX), 0, false),
    rule(GameRule::PlayersNetherPortalDefaultDelay, "minecraft:players_nether_portal_default_delay", Kind::Number(0, i32::MAX), 80, false),
    rule(GameRule::PlayersSleepingPercentage, "minecraft:players_sleeping_percentage", Kind::Number(0, i32::MAX), 100, true),
    rule(GameRule::ProjectilesCanBreakBlocks, "minecraft:projectiles_can_break_blocks", SWITCH, 1, false),
    rule(GameRule::Pvp, "minecraft:pvp", SWITCH, 1, true),
    rule(GameRule::Raids, "minecraft:raids", SWITCH, 1, false),
    rule(GameRule::RandomTickSpeed, "minecraft:random_tick_speed", Kind::Number(0, i32::MAX), 3, true),
    rule(GameRule::ReducedDebugInfo, "minecraft:reduced_debug_info", SWITCH, 0, true),
    rule(GameRule::RespawnRadius, "minecraft:respawn_radius", Kind::Number(0, i32::MAX), 10, true),
    rule(GameRule::SendCommandFeedback, "minecraft:send_command_feedback", SWITCH, 1, true),
    rule(GameRule::ShowAdvancementMessages, "minecraft:show_advancement_messages", SWITCH, 1, false),
    rule(GameRule::ShowDeathMessages, "minecraft:show_death_messages", SWITCH, 1, true),
    rule(GameRule::SpawnMobs, "minecraft:spawn_mobs", SWITCH, 1, true),
    rule(GameRule::SpawnMonsters, "minecraft:spawn_monsters", SWITCH, 1, true),
    rule(GameRule::SpawnPatrols, "minecraft:spawn_patrols", SWITCH, 1, false),
    rule(GameRule::SpawnPhantoms, "minecraft:spawn_phantoms", SWITCH, 1, false),
    rule(GameRule::SpawnWanderingTraders, "minecraft:spawn_wandering_traders", SWITCH, 1, false),
    rule(GameRule::SpawnWardens, "minecraft:spawn_wardens", SWITCH, 1, false),
    rule(GameRule::SpawnerBlocksWork, "minecraft:spawner_blocks_work", SWITCH, 1, false),
    rule(GameRule::SpectatorsGenerateChunks, "minecraft:spectators_generate_chunks", SWITCH, 1, false),
    rule(GameRule::SpreadVines, "minecraft:spread_vines", SWITCH, 1, false),
    rule(GameRule::TntExplodes, "minecraft:tnt_explodes", SWITCH, 1, false),
    rule(GameRule::TntExplosionDropDecay, "minecraft:tnt_explosion_drop_decay", SWITCH, 0, false),
    rule(GameRule::UniversalAnger, "minecraft:universal_anger", SWITCH, 0, false),
    rule(GameRule::WaterSourceConversion, "minecraft:water_source_conversion", SWITCH, 1, true),
];

impl GameRule {
    fn entry(self) -> &'static Rule {
        &RULES[self as usize]
    }

    /// The rule called `name`, with or without the namespace.
    pub fn named(name: &str) -> Option<Self> {
        let name = name.strip_prefix(NAMESPACE).unwrap_or(name);
        RULES
            .iter()
            .map(|entry| entry.rule)
            .find(|rule| rule.name() == name)
    }

    /// Its name without the namespace.
    pub fn name(self) -> &'static str {
        let name = self.entry().name;
        name.strip_prefix(NAMESPACE).unwrap_or(name)
    }

    pub fn kind(self) -> Kind {
        self.entry().kind
    }

    /// Reads a value as it is typed.
    pub fn parse(self, text: &str) -> Result<i32, String> {
        match self.kind() {
            Kind::Switch => match text {
                "true" => Ok(1),
                "false" => Ok(0),
                _ => Err(format!(
                    "Invalid boolean: expected 'true' or 'false' but found '{text}'"
                )),
            },
            Kind::Number(least, most) => {
                let number = text
                    .parse()
                    .map_err(|_| format!("Invalid integer '{text}'"))?;
                if number < least {
                    Err(format!(
                        "Integer must not be less than {least}: found {number}"
                    ))
                } else if number > most {
                    Err(format!(
                        "Integer must not be more than {most}: found {number}"
                    ))
                } else {
                    Ok(number)
                }
            }
        }
    }

    fn shown(self, value: i32) -> String {
        match self.kind() {
            Kind::Switch => (value != 0).to_string(),
            Kind::Number(..) => value.to_string(),
        }
    }

    fn saved(self, value: i32) -> Tag {
        match self.kind() {
            Kind::Switch => Tag::Byte(i8::from(value != 0)),
            Kind::Number(..) => Tag::Int(value),
        }
    }

    /// What a file says about it; `None` if that is not a value of its kind.
    fn restored(self, tag: &Tag) -> Option<i32> {
        match (self.kind(), tag) {
            (Kind::Switch, Tag::Byte(value)) => Some(i32::from(*value != 0)),
            (Kind::Number(least, most), Tag::Int(value)) => Some((*value).clamp(least, most)),
            _ => None,
        }
    }
}

/// Every rule, by name.
pub fn all() -> impl Iterator<Item = GameRule> {
    RULES.iter().map(|entry| entry.rule)
}

/// The rules of the world.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct GameRules {
    values: [i32; RULES.len()],
    /// Rules in the world's file that this version does not know.
    others: SavedRules,
}

impl Default for GameRules {
    fn default() -> Self {
        Self {
            values: RULES.each_ref().map(|entry| entry.default),
            others: SavedRules::new(),
        }
    }
}

impl GameRules {
    fn from_saved(saved: SavedRules) -> Self {
        let mut rules = Self::default();
        for (name, tag) in saved {
            match GameRule::named(&name) {
                Some(rule) => {
                    if let Some(value) = rule.restored(&tag) {
                        rules.values[rule as usize] = value;
                    }
                }
                None => {
                    rules.others.insert(name, tag);
                }
            }
        }
        rules
    }

    /// The rules `files` were saved with. A file that cannot be read costs a
    /// world its rules, but nothing else.
    pub(super) fn of_world(files: &WorldFiles) -> Self {
        let saved = files.load_game_rules().unwrap_or_else(|error| {
            log::event("load_failed", &[("what", &"game rules"), ("error", &error)]);
            SavedRules::new()
        });
        Self::from_saved(saved)
    }

    pub(super) fn saved(&self) -> SavedRules {
        let known = RULES.iter().map(|entry| {
            (
                entry.name.to_owned(),
                entry.rule.saved(self.number(entry.rule)),
            )
        });
        self.others.clone().into_iter().chain(known).collect()
    }

    pub(super) fn number(&self, rule: GameRule) -> i32 {
        self.values[rule as usize]
    }

    /// A number that is never below zero.
    pub(super) fn count(&self, rule: GameRule) -> u32 {
        self.number(rule).max(0).unsigned_abs()
    }

    pub(super) fn is_on(&self, rule: GameRule) -> bool {
        self.number(rule) != 0
    }

    #[cfg(test)]
    pub(super) fn set(&mut self, rule: GameRule, value: i32) {
        self.values[rule as usize] = value;
    }
}

impl Game {
    /// The `gamerule` command: asks for a rule or changes it.
    pub(super) fn game_rule(
        &mut self,
        rule: GameRule,
        value: Option<i32>,
    ) -> Result<String, String> {
        let name = rule.name();
        let before = self.game_rules.number(rule);
        let Some(value) = value else {
            return Ok(format!(
                "Game rule {name} is currently set to {}",
                rule.shown(before)
            ));
        };
        let shown = rule.shown(value);
        if value == before {
            return Err(format!("Game rule {name} is already set to {shown}"));
        }
        self.game_rules.values[rule as usize] = value;
        self.rule_changed(rule);
        self.save_game_rules();
        let mut reply = format!("Game rule {name} is now set to {shown}");
        if !rule.entry().works {
            reply.push_str("\nRustMC does not act on this rule yet");
        }
        Ok(reply)
    }

    /// Does what cannot wait until somebody asks for the rule.
    fn rule_changed(&mut self, rule: GameRule) {
        let is_on = self.game_rules.is_on(rule);
        let strength = f32::from(u8::from(is_on));
        match rule {
            GameRule::ImmediateRespawn => {
                self.broadcast(game_event(EVENT_IMMEDIATE_RESPAWN, strength));
            }
            GameRule::LimitedCrafting => {
                self.broadcast(game_event(EVENT_LIMITED_CRAFTING, strength));
            }
            GameRule::ReducedDebugInfo => {
                let event = if is_on {
                    EVENT_REDUCE_DEBUG
                } else {
                    EVENT_FULL_DEBUG
                };
                for player in self.players.values() {
                    let packet = super::chat::entity_event(player.entity_id, event);
                    player.handle.send(Outgoing::Packet(packet));
                }
            }
            GameRule::AdvanceTime => self.tell_time(),
            GameRule::RespawnRadius => {
                for chunk in self.spawn_chunks() {
                    if self.store.column(chunk).is_none() {
                        self.store.request(chunk);
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn save_game_rules(&self) -> bool {
        let saved = self.source.files.save_game_rules(self.game_rules.saved());
        if let Err(error) = &saved {
            log::event("save_failed", &[("what", &"game rules"), ("error", error)]);
        }
        saved.is_ok()
    }
}

#[cfg(test)]
mod tests;
