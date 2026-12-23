//! Parsing typed commands into the actions the game loop carries out.
//!
//! Why: parsing is pure and testable on its own; running a command needs
//! the world and players, which only the game loop owns.
//! Done: the commands in [`COMMANDS`], each with vanilla's permission level;
//! `version` is RustMC's own, as other server software has one.
//! TODO: selector arguments such as `@a[distance=..5]`, the other vanilla
//! commands, several players at once for `ban`, `op` and the whitelist.
//!
//! Sources: minecraft.wiki `Commands` and the page of each command (syntax
//! and required permission level), `Permission level`.

use super::attributes::{Attribute, Operation};
use super::effects::{self, Effect, EffectKind};
use super::game_rules::GameRule;
use super::hunger::Difficulty;
use crate::commands::{
    Coordinate, Coordinates3, GameMode as ModeName, MAX_GIVE_COUNT, TICKS_PER_DAY, TIME_DAY,
    TIME_MIDNIGHT, TIME_NIGHT, TIME_NOON, TargetSelector, tokenize_command,
};
use crate::server::join::GameMode;

/// Where a teleport goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Destination {
    Position(Coordinates3),
    /// A place, and where to look from there.
    Facing(Coordinates3, Look),
    Player(TargetSelector),
}

/// Where a teleported player looks.
#[derive(Debug, Clone, PartialEq)]
pub enum Look {
    /// Yaw and pitch in degrees; `~` counts from those of the sender.
    Rotation(Coordinate, Coordinate),
    At(Coordinates3),
    Player {
        target: TargetSelector,
        /// At the eyes instead of the feet.
        eyes: bool,
    },
}

/// The weather the `weather` command sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherKind {
    Clear,
    Rain,
    Thunder,
}

impl WeatherKind {
    const ALL: [Self; 3] = [Self::Clear, Self::Rain, Self::Thunder];

    pub fn name(self) -> &'static str {
        match self {
            Self::Clear => "clear",
            Self::Rain => "rain",
            Self::Thunder => "thunder",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == text)
    }
}

/// What `/time query` reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeQuery {
    DayTime,
    GameTime,
    Day,
}

/// A change to the day clock or a question about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeAction {
    Set(u64),
    Add(u64),
    Query(TimeQuery),
}

/// A form of `/effect`.
#[derive(Debug, Clone, PartialEq)]
pub enum EffectAction {
    Give {
        targets: TargetSelector,
        kind: EffectKind,
        effect: Effect,
    },
    Clear {
        /// Who typed the command, if not given.
        targets: Option<TargetSelector>,
        /// Every effect, if not given.
        kind: Option<EffectKind>,
    },
}

/// What `/attribute` does; the numbers in the questions are a scale.
#[derive(Debug, Clone, PartialEq)]
pub enum AttributeAction {
    Get(f64),
    BaseGet(f64),
    BaseSet(f64),
    BaseReset,
    Add {
        id: String,
        amount: f64,
        operation: Operation,
    },
    Remove(String),
    ModifierGet(String, f64),
}

/// A subcommand of `/whitelist`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhitelistAction {
    On,
    Off,
    List,
    Reload,
    Add(String),
    Remove(String),
}

/// A parsed command.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Help,
    Version,
    List,
    Say(String),
    GameMode {
        mode: GameMode,
        target: Option<TargetSelector>,
    },
    Teleport {
        targets: Option<TargetSelector>,
        destination: Destination,
    },
    Give {
        targets: TargetSelector,
        item: String,
        count: u32,
    },
    Time(TimeAction),
    Difficulty(Option<Difficulty>),
    /// For this many ticks, or a random time.
    Weather(WeatherKind, Option<u32>),
    /// Asks for a rule, or changes it.
    GameRule(GameRule, Option<i32>),
    Summon {
        entity: String,
        position: Option<Coordinates3>,
    },
    Effect(EffectAction),
    Attribute {
        target: TargetSelector,
        attribute: Attribute,
        action: AttributeAction,
    },
    Kick {
        target: TargetSelector,
        reason: Option<String>,
    },
    Ban {
        player: String,
        reason: Option<String>,
    },
    Pardon(String),
    /// An address, or a player who is on.
    BanIp {
        target: String,
        reason: Option<String>,
    },
    PardonIp(String),
    BanList(BanKind),
    Whitelist(WhitelistAction),
    Op(String),
    Deop(String),
    Stop,
}

/// Which bans `banlist` shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BanKind {
    All,
    Players,
    Addresses,
}

impl Command {
    /// The command's name in [`COMMANDS`], which decides who may run it.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Help => "help",
            Self::Version => "version",
            Self::List => "list",
            Self::Say(_) => "say",
            Self::GameMode { .. } => "gamemode",
            Self::Teleport { .. } => "tp",
            Self::Give { .. } => "give",
            Self::Time(_) => "time",
            Self::Weather(..) => "weather",
            Self::GameRule(..) => "gamerule",
            Self::Difficulty(_) => "difficulty",
            Self::Summon { .. } => "summon",
            Self::Effect(_) => "effect",
            Self::Attribute { .. } => "attribute",
            Self::Kick { .. } => "kick",
            Self::Ban { .. } => "ban",
            Self::Pardon(_) => "pardon",
            Self::BanIp { .. } => "ban-ip",
            Self::PardonIp(_) => "pardon-ip",
            Self::BanList(_) => "banlist",
            Self::Whitelist(_) => "whitelist",
            Self::Op(_) => "op",
            Self::Deop(_) => "deop",
            Self::Stop => "stop",
        }
    }
}

/// Every command name with its required permission level and usage, in the
/// order `help` lists them. Levels follow the vanilla command pages.
pub const COMMANDS: [(&str, u8, &str); 24] = [
    ("help", 0, "/help"),
    ("version", 0, "/version"),
    ("list", 0, "/list"),
    ("say", 2, "/say <message>"),
    ("gamemode", 2, "/gamemode <mode> [<target>]"),
    (
        "tp",
        2,
        "/tp [<targets>] <location>|<destination> | /tp <targets> <location> <rotation>|facing <location>|facing entity <player> [eyes|feet]",
    ),
    ("give", 2, "/give <targets> <item> [<count>]"),
    (
        "time",
        2,
        "/time set|add <time> | /time query daytime|gametime|day",
    ),
    ("weather", 2, "/weather clear|rain|thunder [<duration>]"),
    ("gamerule", 2, "/gamerule <rule> [<value>]"),
    ("difficulty", 2, "/difficulty [<peaceful|easy|normal|hard>]"),
    ("summon", 2, "/summon <entity> [<x> <y> <z>]"),
    (
        "effect",
        2,
        "/effect give <targets> <effect> [<seconds>|infinite] [<amplifier>] [<hideParticles>] | /effect clear [<targets>] [<effect>]",
    ),
    (
        "attribute",
        2,
        "/attribute <target> <attribute> get [<scale>] | base get [<scale>] | base set <value> | base reset | modifier add <id> <value> <operation> | modifier remove <id> | modifier value get <id> [<scale>]",
    ),
    ("kick", 3, "/kick <target> [<reason>]"),
    ("ban", 3, "/ban <player> [<reason>]"),
    ("pardon", 3, "/pardon <player>"),
    ("ban-ip", 3, "/ban-ip <address|player> [<reason>]"),
    ("pardon-ip", 3, "/pardon-ip <address>"),
    ("banlist", 3, "/banlist [ips|players]"),
    (
        "whitelist",
        3,
        "/whitelist on|off|list|reload | /whitelist add|remove <player>",
    ),
    ("op", 3, "/op <player>"),
    ("deop", 3, "/deop <player>"),
    ("stop", 4, "/stop"),
];

/// The longest time `/effect give` takes, in seconds.
pub const MAX_EFFECT_SECONDS: i32 = 1_000_000;

/// The listed name for a command's other names.
fn listed_name(name: &str) -> &str {
    match name {
        "teleport" => "tp",
        "ver" => "version",
        _ => name,
    }
}

/// The permission level `name` requires, after aliases.
pub fn required_level(name: &str) -> Option<u8> {
    let name = listed_name(name);
    COMMANDS
        .iter()
        .find(|(command, _, _)| *command == name)
        .map(|(_, level, _)| *level)
}

/// The argument of a command that clients sign, with its name in the command
/// tree and its text exactly as typed.
pub fn message_argument(line: &str) -> Option<(&'static str, &str)> {
    let (name, rest) = line.split_once(' ')?;
    match listed_name(name) {
        "say" => Some(("message", rest)),
        "kick" | "ban" | "ban-ip" => rest.split_once(' ').map(|(_, reason)| ("reason", reason)),
        _ => None,
    }
}

/// Parses a command line, with or without its leading `/`.
pub fn parse(input: &str) -> Result<Command, String> {
    let input = input.strip_prefix('/').unwrap_or(input).trim();
    let (name, rest) = input.split_once(' ').unwrap_or((input, ""));
    let rest = rest.trim();
    let args = tokenize_command(rest).map_err(|error| error.to_string())?;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let usage = || {
        let name = listed_name(name);
        COMMANDS
            .iter()
            .find(|(command, _, _)| *command == name)
            .map_or_else(
                || format!("Unknown command: {name}"),
                |(_, _, usage)| format!("Usage: {usage}"),
            )
    };
    let selector = |text: &str| TargetSelector::parse(text).map_err(|error| error.to_string());
    Ok(match (name, args.as_slice()) {
        ("help", []) => Command::Help,
        ("version" | "ver", []) => Command::Version,
        ("list", []) => Command::List,
        ("stop", []) => Command::Stop,
        ("say", [_, ..]) => Command::Say(rest.to_owned()),
        ("gamemode", [mode, target @ ..]) if target.len() <= 1 => Command::GameMode {
            mode: game_mode(mode)?,
            target: target.first().map(|t| selector(t)).transpose()?,
        },
        ("tp" | "teleport", [destination]) => Command::Teleport {
            targets: None,
            destination: Destination::Player(selector(destination)?),
        },
        ("tp" | "teleport", [targets, destination]) => Command::Teleport {
            targets: Some(selector(targets)?),
            destination: Destination::Player(selector(destination)?),
        },
        ("tp" | "teleport", [x, y, z]) => Command::Teleport {
            targets: None,
            destination: Destination::Position(coordinates(x, y, z)?),
        },
        ("tp" | "teleport", [targets, x, y, z]) => Command::Teleport {
            targets: Some(selector(targets)?),
            destination: Destination::Position(coordinates(x, y, z)?),
        },
        ("tp" | "teleport", [targets, x, y, z, look @ ..]) => Command::Teleport {
            targets: Some(selector(targets)?),
            destination: Destination::Facing(
                coordinates(x, y, z)?,
                look_of(look)?.ok_or_else(usage)?,
            ),
        },
        ("give", [targets, item]) => give(selector(targets)?, item, None)?,
        ("give", [targets, item, count]) => give(selector(targets)?, item, Some(count))?,
        ("time", ["set", value]) => Command::Time(TimeAction::Set(time_value(value, true)?)),
        ("time", ["add", value]) => Command::Time(TimeAction::Add(time_value(value, false)?)),
        ("time", ["query", what]) => Command::Time(TimeAction::Query(match *what {
            "daytime" => TimeQuery::DayTime,
            "gametime" => TimeQuery::GameTime,
            "day" => TimeQuery::Day,
            _ => return Err(usage()),
        })),
        ("weather", [kind]) => Command::Weather(WeatherKind::parse(kind).ok_or_else(usage)?, None),
        ("weather", [kind, time]) => {
            let kind = WeatherKind::parse(kind).ok_or_else(usage)?;
            Command::Weather(kind, Some(duration(time)?))
        }
        ("gamerule", [name, value @ ..]) if value.len() <= 1 => {
            let rule =
                GameRule::named(name).ok_or_else(|| format!("Unknown game rule '{name}'"))?;
            let value = value.first().map(|text| rule.parse(text)).transpose()?;
            Command::GameRule(rule, value)
        }
        ("difficulty", []) => Command::Difficulty(None),
        ("difficulty", [value]) => {
            Command::Difficulty(Some(Difficulty::parse(value).ok_or_else(usage)?))
        }
        ("summon", [entity]) => Command::Summon {
            entity: normalize_id(entity),
            position: None,
        },
        ("summon", [entity, x, y, z]) => Command::Summon {
            entity: normalize_id(entity),
            position: Some(coordinates(x, y, z)?),
        },
        ("effect", ["give", targets, kind, rest @ ..]) if rest.len() <= 3 => {
            effect_give(selector(targets)?, kind, rest)?
        }
        ("effect", ["clear", rest @ ..]) if rest.len() <= 2 => {
            Command::Effect(EffectAction::Clear {
                targets: rest.first().map(|text| selector(text)).transpose()?,
                kind: rest.get(1).map(|name| effect_kind(name)).transpose()?,
            })
        }
        ("attribute", [target, name, action @ ..]) => Command::Attribute {
            target: selector(target)?,
            attribute: Attribute::named(&normalize_id(name))
                .ok_or_else(|| format!("Unknown attribute '{name}'"))?,
            action: attribute_action(action)?.ok_or_else(usage)?,
        },
        ("kick", [target, reason @ ..]) => Command::Kick {
            target: selector(target)?,
            reason: (!reason.is_empty()).then(|| reason.join(" ")),
        },
        ("ban", [player, reason @ ..]) => Command::Ban {
            player: player_name(player)?,
            reason: (!reason.is_empty()).then(|| reason.join(" ")),
        },
        ("pardon", [player]) => Command::Pardon(player_name(player)?),
        ("ban-ip", [target, reason @ ..]) => Command::BanIp {
            target: (*target).to_owned(),
            reason: (!reason.is_empty()).then(|| reason.join(" ")),
        },
        ("pardon-ip", [address]) => Command::PardonIp((*address).to_owned()),
        ("banlist", []) => Command::BanList(BanKind::All),
        ("banlist", ["players"]) => Command::BanList(BanKind::Players),
        ("banlist", ["ips"]) => Command::BanList(BanKind::Addresses),
        ("whitelist", ["on"]) => Command::Whitelist(WhitelistAction::On),
        ("whitelist", ["off"]) => Command::Whitelist(WhitelistAction::Off),
        ("whitelist", ["list"]) => Command::Whitelist(WhitelistAction::List),
        ("whitelist", ["reload"]) => Command::Whitelist(WhitelistAction::Reload),
        ("whitelist", ["add", player]) => {
            Command::Whitelist(WhitelistAction::Add(player_name(player)?))
        }
        ("whitelist", ["remove", player]) => {
            Command::Whitelist(WhitelistAction::Remove(player_name(player)?))
        }
        ("op", [player]) => Command::Op(player_name(player)?),
        ("deop", [player]) => Command::Deop(player_name(player)?),
        _ => return Err(usage()),
    })
}

fn game_mode(text: &str) -> Result<GameMode, String> {
    Ok(
        match ModeName::parse(text).map_err(|error| error.to_string())? {
            ModeName::Survival => GameMode::Survival,
            ModeName::Creative => GameMode::Creative,
            ModeName::Adventure => GameMode::Adventure,
            ModeName::Spectator => GameMode::Spectator,
        },
    )
}

fn coordinates(x: &str, y: &str, z: &str) -> Result<Coordinates3, String> {
    let coordinates = Coordinates3::parse(x, y, z).map_err(|error| error.to_string())?;
    if coordinates.is_local() {
        return Err("Local coordinates (^) are not supported yet".to_owned());
    }
    Ok(Coordinates3 {
        x: middle_of_block(x, coordinates.x),
        z: middle_of_block(z, coordinates.z),
        ..coordinates
    })
}

/// A whole number for x or z means the middle of that block.
fn middle_of_block(text: &str, coordinate: Coordinate) -> Coordinate {
    match coordinate {
        Coordinate::Absolute(at) if !text.contains('.') => Coordinate::Absolute(at + 0.5),
        other => other,
    }
}

/// What follows the place of a teleport: a rotation, or `facing` something.
/// `None` if the words do not have that form.
fn look_of(words: &[&str]) -> Result<Option<Look>, String> {
    let at_player = |name: &str, eyes| {
        TargetSelector::parse(name)
            .map(|target| Some(Look::Player { target, eyes }))
            .map_err(|error| error.to_string())
    };
    match words {
        ["facing", "entity", name] | ["facing", "entity", name, "feet"] => at_player(name, false),
        ["facing", "entity", name, "eyes"] => at_player(name, true),
        ["facing", x, y, z] => Ok(Some(Look::At(coordinates(x, y, z)?))),
        ["facing", _] => Ok(None),
        [yaw, pitch] => Ok(Some(Look::Rotation(angle(yaw)?, angle(pitch)?))),
        _ => Ok(None),
    }
}

/// One angle in degrees, or `~` and a difference.
fn angle(text: &str) -> Result<Coordinate, String> {
    let angle = Coordinate::parse(text).map_err(|error| error.to_string())?;
    let (Coordinate::Absolute(degrees) | Coordinate::Relative(degrees)) = angle else {
        return Err("A rotation cannot use ^".to_owned());
    };
    // Angles are sent with less precision, which has a smaller range.
    if (degrees as f32).is_finite() {
        Ok(angle)
    } else {
        Err(format!("Invalid rotation '{text}'"))
    }
}

fn normalize_id(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    }
}

fn effect_kind(name: &str) -> Result<EffectKind, String> {
    EffectKind::named(name).ok_or_else(|| {
        let id = normalize_id(name);
        format!("Can't find element '{id}' of type 'minecraft:mob_effect'")
    })
}

/// A whole number of a command that lies between `least` and `most`.
fn whole_number(text: &str, least: i32, most: i32) -> Result<i32, String> {
    let number: i32 = text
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

/// `/effect give` from the time on.
fn effect_give(targets: TargetSelector, kind: &str, rest: &[&str]) -> Result<Command, String> {
    const TICKS_PER_SECOND: i32 = 20;
    const USUAL_SECONDS: i32 = 30;
    let kind = effect_kind(kind)?;
    // Effects that act at once count in ticks.
    let (unit, usual) = if kind.is_instant() {
        (1, 1)
    } else {
        (TICKS_PER_SECOND, USUAL_SECONDS)
    };
    let left = match rest.first() {
        Some(&"infinite") => None,
        Some(text) => Some(whole_number(text, 1, MAX_EFFECT_SECONDS)? * unit),
        None => Some(usual * unit),
    };
    let strength = match rest.get(1) {
        Some(text) => whole_number(text, 0, i32::from(u8::MAX))? as u8,
        None => 0,
    };
    let look = match rest.get(2) {
        None | Some(&"false") => effects::Look::FULL,
        Some(&"true") => effects::Look::HIDDEN,
        Some(text) => {
            return Err(format!(
                "Invalid boolean, expected 'true' or 'false' but found '{text}'"
            ));
        }
    };
    Ok(Command::Effect(EffectAction::Give {
        targets,
        kind,
        effect: Effect {
            strength,
            left: left.map(i32::unsigned_abs),
            look,
        },
    }))
}

/// `/attribute` from what to do on; `None` when there is no such form.
fn attribute_action(words: &[&str]) -> Result<Option<AttributeAction>, String> {
    let number = |text: &str| {
        text.parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .ok_or_else(|| format!("Invalid double '{text}'"))
    };
    let scale = |rest: &[&str]| rest.first().map_or(Ok(1.0), |text| number(text));
    Ok(Some(match words {
        ["get", rest @ ..] if rest.len() <= 1 => AttributeAction::Get(scale(rest)?),
        ["base", "get", rest @ ..] if rest.len() <= 1 => AttributeAction::BaseGet(scale(rest)?),
        ["base", "set", value] => AttributeAction::BaseSet(number(value)?),
        ["base", "reset"] => AttributeAction::BaseReset,
        ["modifier", "add", id, value, operation] => AttributeAction::Add {
            id: modifier_id(id)?,
            amount: number(value)?,
            operation: Operation::named(operation)
                .ok_or_else(|| format!("Unknown operation '{operation}'"))?,
        },
        ["modifier", "remove", id] => AttributeAction::Remove(modifier_id(id)?),
        ["modifier", "value", "get", id, rest @ ..] if rest.len() <= 1 => {
            AttributeAction::ModifierGet(modifier_id(id)?, scale(rest)?)
        }
        _ => return Ok(None),
    }))
}

/// The id of a modifier: lower case letters, digits and a few signs.
fn modifier_id(text: &str) -> Result<String, String> {
    let id = normalize_id(text);
    let is_plain = |c: char| {
        c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.' | '/' | ':')
    };
    if id.chars().all(is_plain) && id.matches(':').count() == 1 {
        Ok(id)
    } else {
        Err(format!("Invalid ID '{text}'"))
    }
}

fn give(targets: TargetSelector, item: &str, count: Option<&&str>) -> Result<Command, String> {
    let count = match count {
        Some(text) => text
            .parse::<u32>()
            .ok()
            .filter(|count| (1..=MAX_GIVE_COUNT).contains(count))
            .ok_or_else(|| format!("Count must be from 1 to {MAX_GIVE_COUNT}"))?,
        None => 1,
    };
    let item = if item.contains(':') {
        item.to_owned()
    } else {
        format!("minecraft:{item}")
    };
    Ok(Command::Give {
        targets,
        item,
        count,
    })
}

/// A `/time` value: ticks, optionally with a `d`, `s` or `t` unit, or for
/// `set` one of the named times.
fn time_value(text: &str, named: bool) -> Result<u64, String> {
    if named {
        match text {
            "day" => return Ok(TIME_DAY),
            "noon" => return Ok(TIME_NOON),
            "night" => return Ok(TIME_NIGHT),
            "midnight" => return Ok(TIME_MIDNIGHT),
            _ => {}
        }
    }
    const TICKS_PER_SECOND: u64 = 20;
    let (number, scale) = match text.as_bytes().last() {
        Some(b'd') => (&text[..text.len() - 1], TICKS_PER_DAY),
        Some(b's') => (&text[..text.len() - 1], TICKS_PER_SECOND),
        Some(b't') => (&text[..text.len() - 1], 1),
        _ => (text, 1),
    };
    number
        .parse::<u64>()
        .ok()
        .and_then(|value| value.checked_mul(scale))
        .ok_or_else(|| format!("Invalid time: {text}"))
}

/// How long something lasts: a time of at least one tick.
fn duration(text: &str) -> Result<u32, String> {
    let ticks = time_value(text, false)?;
    if ticks == 0 {
        return Err("The tick count must not be less than 1: found 0".to_owned());
    }
    // Clients and saved files count ticks in signed 32-bit numbers.
    u32::try_from(ticks)
        .ok()
        .filter(|ticks| i32::try_from(*ticks).is_ok())
        .ok_or_else(|| format!("Invalid time: {text}"))
}

fn player_name(text: &str) -> Result<String, String> {
    match TargetSelector::parse(text).map_err(|error| error.to_string())? {
        TargetSelector::Named(name) => Ok(name),
        _ => Err("A player name is required".to_owned()),
    }
}

#[cfg(test)]
mod tests;
