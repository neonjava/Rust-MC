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
use super::command_tree::{self, Node};
use super::effects::{self, Effect, EffectKind};
use super::game_rules::GameRule;
use super::hunger::Difficulty;
use super::texts::Mistake;
use crate::commands::{Coordinate, Coordinates3, TargetSelector};
use crate::server::join::GameMode;
use reading::{Known, Part, Part::*};

mod reading;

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
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimeQuery {
    /// All ticks of the clock.
    Time,
    /// The age of the world.
    GameTime,
    /// The time in a day, a month and so on.
    Timeline(String),
}

/// A change to the day clock or a question about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimeAction {
    Set(u64),
    /// Goes on to the next time of this name, such as noon.
    Marker(String),
    Add(i64),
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
    Get,
    BaseGet,
    BaseSet(f64),
    BaseReset,
    Add {
        id: String,
        amount: f64,
        operation: Operation,
    },
    Remove(String),
    ModifierGet(String),
}

/// A subcommand of `/whitelist`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhitelistAction {
    On,
    Off,
    List,
    Reload,
    Add(TargetSelector),
    Remove(TargetSelector),
}

/// A parsed command.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// All commands, or how one is used.
    Help(Option<String>),
    Version,
    List {
        uuids: bool,
    },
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
        player: TargetSelector,
        reason: Option<String>,
    },
    Pardon(TargetSelector),
    /// An address, or a player who is on.
    BanIp {
        target: String,
        reason: Option<String>,
    },
    PardonIp(String),
    BanList(BanKind),
    Whitelist(WhitelistAction),
    Op(TargetSelector),
    Deop(TargetSelector),
    Stop,
}

/// Which bans `banlist` shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BanKind {
    All,
    Players,
    Addresses,
}

/// Every command name with its required permission level and usage, in the
/// order `help` lists them. Levels follow the vanilla command pages.
pub const COMMANDS: [(&str, u8, &str); 24] = [
    ("help", 0, "/help [<command>]"),
    ("version", 0, "/version"),
    ("list", 0, "/list [uuids]"),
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
        "/time set <time>|<marker> | /time add <time> | /time query time|gametime|<timeline>",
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

/// The command of a line without its slash, for a sender with `level`. Commands that need more
/// are as unknown to them as those that do not exist.
pub(super) fn parse(line: &str, level: u8, known: Known<'_>) -> Result<Command, Mistake> {
    let may = |node: &&Node| required_level(node.name).is_some_and(|needed| level >= needed);
    let commands: Vec<&Node> = command_tree::all().iter().filter(may).collect();
    let parts = reading::read(line, &commands, known)?;
    // The tree has nothing that is not here; `every_way_through_the_tree_is_a_command` tests it.
    command_of(&parts).ok_or_else(|| Mistake::new("command.unknown.command", vec![]))
}

/// The one player or the players that a part names.
fn who(part: &Part) -> Option<TargetSelector> {
    match part {
        Part::Who(selector) => Some(selector.clone()),
        _ => None,
    }
}

/// The reason at the end of a command, if there is one.
fn reason(rest: &[Part]) -> Option<Option<String>> {
    match rest {
        [] => Some(None),
        [Words(reason)] => Some(Some(reason.clone())),
        _ => None,
    }
}

fn command_of(parts: &[Part]) -> Option<Command> {
    let [Word(name), rest @ ..] = parts else {
        return None;
    };
    Some(match (listed_name(name), rest) {
        ("help", []) => Command::Help(None),
        ("help", [Words(name)]) => Command::Help(Some(name.clone())),
        ("version", []) => Command::Version,
        ("list", []) => Command::List { uuids: false },
        ("list", [Word("uuids")]) => Command::List { uuids: true },
        ("stop", []) => Command::Stop,
        ("say", [Words(text)]) => Command::Say(text.clone()),
        ("gamemode", [Mode(mode), target @ ..]) => Command::GameMode {
            mode: *mode,
            target: target.first().and_then(who),
        },
        ("tp", rest) => teleport(rest)?,
        ("give", [Who(targets), Id(item), count @ ..]) => Command::Give {
            targets: targets.clone(),
            item: item.clone(),
            count: match count {
                [Number(count)] => count.unsigned_abs(),
                _ => 1,
            },
        },
        ("time", [Word("set"), Ticks(time)]) => {
            Command::Time(TimeAction::Set(u64::from(time.unsigned_abs())))
        }
        ("time", [Word("set"), Id(marker)]) => Command::Time(TimeAction::Marker(marker.clone())),
        ("time", [Word("add"), Ticks(time)]) => Command::Time(TimeAction::Add(i64::from(*time))),
        ("time", [Word("query"), Word("time")]) => {
            Command::Time(TimeAction::Query(TimeQuery::Time))
        }
        ("time", [Word("query"), Word("gametime")]) => {
            Command::Time(TimeAction::Query(TimeQuery::GameTime))
        }
        ("time", [Word("query"), Id(line)]) => {
            Command::Time(TimeAction::Query(TimeQuery::Timeline(line.clone())))
        }
        ("weather", [Word(kind), time @ ..]) => Command::Weather(
            WeatherKind::parse(kind)?,
            match time {
                [Ticks(ticks)] => Some(ticks.unsigned_abs()),
                _ => None,
            },
        ),
        ("gamerule", [Word(rule), value @ ..]) => Command::GameRule(
            GameRule::named(rule)?,
            match value {
                [Number(number)] => Some(*number),
                [Switch(is_on)] => Some(i32::from(*is_on)),
                _ => None,
            },
        ),
        ("difficulty", []) => Command::Difficulty(None),
        ("difficulty", [Word(name)]) => Command::Difficulty(Some(Difficulty::parse(name)?)),
        ("summon", [Id(entity), place @ ..]) => Command::Summon {
            entity: entity.clone(),
            position: match place {
                [Place(place)] => Some(*place),
                _ => None,
            },
        },
        ("effect", [Word("give"), Who(targets), Id(kind), rest @ ..]) => {
            effect_give(targets.clone(), EffectKind::named(kind)?, rest)
        }
        ("effect", [Word("clear"), rest @ ..]) => Command::Effect(EffectAction::Clear {
            targets: rest.first().and_then(who),
            kind: match rest.get(1) {
                Some(Id(kind)) => Some(EffectKind::named(kind)?),
                _ => None,
            },
        }),
        ("attribute", [Who(target), Id(name), action @ ..]) => Command::Attribute {
            target: target.clone(),
            attribute: Attribute::named(name)?,
            action: attribute_action(action)?,
        },
        ("kick", [Who(target), rest @ ..]) => Command::Kick {
            target: target.clone(),
            reason: reason(rest)?,
        },
        ("ban", [Who(player), rest @ ..]) => Command::Ban {
            player: player.clone(),
            reason: reason(rest)?,
        },
        ("pardon", [Who(player)]) => Command::Pardon(player.clone()),
        ("ban-ip", [Words(target), rest @ ..]) => Command::BanIp {
            target: target.clone(),
            reason: reason(rest)?,
        },
        ("pardon-ip", [Words(address)]) => Command::PardonIp(address.clone()),
        ("banlist", []) => Command::BanList(BanKind::All),
        ("banlist", [Word("players")]) => Command::BanList(BanKind::Players),
        ("banlist", [Word("ips")]) => Command::BanList(BanKind::Addresses),
        ("whitelist", rest) => Command::Whitelist(match rest {
            [Word("on")] => WhitelistAction::On,
            [Word("off")] => WhitelistAction::Off,
            [Word("list")] => WhitelistAction::List,
            [Word("reload")] => WhitelistAction::Reload,
            [Word("add"), Who(player)] => WhitelistAction::Add(player.clone()),
            [Word("remove"), Who(player)] => WhitelistAction::Remove(player.clone()),
            _ => return None,
        }),
        ("op", [Who(player)]) => Command::Op(player.clone()),
        ("deop", [Who(player)]) => Command::Deop(player.clone()),
        _ => return None,
    })
}

fn teleport(parts: &[Part]) -> Option<Command> {
    let (targets, destination) = match parts {
        [Who(to)] => (None, Destination::Player(to.clone())),
        [Place(at)] => (None, Destination::Position(*at)),
        [Who(targets), Who(to)] => (Some(targets), Destination::Player(to.clone())),
        [Who(targets), Place(at)] => (Some(targets), Destination::Position(*at)),
        [Who(targets), Place(at), look @ ..] => {
            let look = match look {
                [Angles(yaw, pitch)] => Look::Rotation(*yaw, *pitch),
                [Word("facing"), Place(at)] => Look::At(*at),
                [Word("facing"), Word("entity"), Who(target), eyes @ ..] => Look::Player {
                    target: target.clone(),
                    eyes: matches!(eyes, [Eyes(true)]),
                },
                _ => return None,
            };
            (Some(targets), Destination::Facing(*at, look))
        }
        _ => return None,
    };
    Some(Command::Teleport {
        targets: targets.cloned(),
        destination,
    })
}

/// `effect give` after the effect: seconds or `infinite`, the strength, and whether to hide it.
fn effect_give(targets: TargetSelector, kind: EffectKind, rest: &[Part]) -> Command {
    const TICKS_PER_SECOND: u32 = 20;
    const USUAL_SECONDS: u32 = 30;
    let (unit, usual) = if kind.is_instant() {
        (1, 1)
    } else {
        (TICKS_PER_SECOND, USUAL_SECONDS)
    };
    let left = match rest.first() {
        Some(Word(_)) => None,
        Some(Number(seconds)) => Some(seconds.unsigned_abs() * unit),
        _ => Some(usual * unit),
    };
    let strength = match rest.get(1) {
        Some(Number(strength)) => u8::try_from(*strength).unwrap_or(u8::MAX),
        _ => 0,
    };
    let look = match rest.get(2) {
        Some(Switch(true)) => effects::Look::HIDDEN,
        _ => effects::Look::FULL,
    };
    Command::Effect(EffectAction::Give {
        targets,
        kind,
        effect: Effect {
            strength,
            left,
            look,
        },
    })
}

/// What follows the player and the attribute in `/attribute`.
fn attribute_action(parts: &[Part]) -> Option<AttributeAction> {
    // The scale behind `get` is for `/execute store`; the answer does not show it.
    Some(match parts {
        [Word("get"), ..] => AttributeAction::Get,
        [Word("base"), Word("get"), ..] => AttributeAction::BaseGet,
        [Word("base"), Word("set"), Real(value)] => AttributeAction::BaseSet(*value),
        [Word("base"), Word("reset")] => AttributeAction::BaseReset,
        [
            Word("modifier"),
            Word("add"),
            Id(id),
            Real(amount),
            Word(way),
        ] => AttributeAction::Add {
            id: id.clone(),
            amount: *amount,
            operation: Operation::named(way)?,
        },
        [Word("modifier"), Word("remove"), Id(id)] => AttributeAction::Remove(id.clone()),
        [Word("modifier"), Word("value"), Word("get"), Id(id), ..] => {
            AttributeAction::ModifierGet(id.clone())
        }
        _ => return None,
    })
}

#[cfg(test)]
pub(super) mod tests;
