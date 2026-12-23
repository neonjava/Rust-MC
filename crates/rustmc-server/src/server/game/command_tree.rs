//! The command list each client gets, so that it knows what can be typed.
//!
//! Why: without it the client paints every command red and offers no
//! suggestions, although the server would run it.
//! Done: every command in `commands` with its arguments, only the ones the
//! player may use, sent on joining and when their level changes.
//! TODO: suggestions that only the server could give; the client completes
//! player names, items and game modes itself.
//!
//! Sources: minecraft.wiki `Java Edition protocol/Command data` (node layout,
//! parsers and their properties); the Commands packet of the official 26.3
//! server, read as bytes; argument type ids from the official registries
//! report.

use super::attributes::Operation;
use super::commands::{MAX_EFFECT_SECONDS, required_level};
use super::game_rules::{self, Kind};
use crate::commands::MAX_GIVE_COUNT;
use crate::java_packets::play::clientbound;
use crate::java_wire::{put_string, put_varint};
use crate::net::framing::Packet;

/// Node flag bits: the two kinds that have names, and "can be run as it is".
const LITERAL: u8 = 0x01;
const ARGUMENT: u8 = 0x02;
const EXECUTABLE: u8 = 0x04;

/// What an argument accepts; the client checks it while the player types.
#[derive(Debug, Clone, Copy)]
enum Parser {
    Integer {
        min: i32,
        max: i32,
    },
    /// Text without spaces.
    Word,
    Players,
    OnePlayer,
    Profile,
    Location,
    Rotation,
    Anchor,
    Item,
    Message,
    GameMode,
    /// Ticks, at least this many.
    Time(i32),
    Bool,
    Double,
    /// A name with or without a namespace.
    Id,
    /// An entry of a registry.
    Entry(&'static str),
}

impl Parser {
    fn put(self, body: &mut Vec<u8>) {
        const MIN_AND_MAX: u8 = 0b11;
        const SINGLE_WORD: u8 = 0;
        const SINGLE: u8 = 0b01;
        const PLAYERS_ONLY: u8 = 0b10;
        let id = match self {
            Self::Integer { .. } => 3,
            Self::Word => 5,
            Self::Players | Self::OnePlayer => 6,
            Self::Profile => 7,
            Self::Location => 10,
            Self::Rotation => 29,
            Self::Anchor => 38,
            Self::Item => 14,
            Self::Message => 20,
            Self::GameMode => 42,
            Self::Time(_) => 43,
            Self::Bool => 0,
            Self::Double => 2,
            Self::Id => 36,
            Self::Entry(_) => 46,
        };
        put_varint(id, body);
        match self {
            Self::Integer { min, max } => {
                body.push(MIN_AND_MAX);
                body.extend(min.to_be_bytes());
                body.extend(max.to_be_bytes());
            }
            Self::Word => body.push(SINGLE_WORD),
            Self::Players => body.push(PLAYERS_ONLY),
            Self::OnePlayer => body.push(PLAYERS_ONLY | SINGLE),
            // Without limits.
            Self::Double => body.push(0),
            Self::Entry(registry) => put_string(registry, body),
            Self::Time(least) => body.extend(least.to_be_bytes()),
            Self::Profile
            | Self::Location
            | Self::Rotation
            | Self::Anchor
            | Self::Item
            | Self::Message
            | Self::Bool
            | Self::Id
            | Self::GameMode => {}
        }
    }
}

/// A word or an argument and what may follow it.
#[derive(Debug)]
struct Node {
    name: &'static str,
    parser: Option<Parser>,
    runs: bool,
    next: Vec<Node>,
}

/// A fixed word.
fn word(name: &'static str, next: Vec<Node>) -> Node {
    Node {
        name,
        parser: None,
        runs: next.is_empty(),
        next,
    }
}

fn argument(name: &'static str, parser: Parser, next: Vec<Node>) -> Node {
    Node {
        parser: Some(parser),
        ..word(name, next)
    }
}

impl Node {
    /// The command may also end here.
    fn or_end(mut self) -> Self {
        self.runs = true;
        self
    }
}

fn teleport(name: &'static str) -> Node {
    let destination = || argument("destination", Parser::OnePlayer, vec![]);
    let anchor = argument("facingAnchor", Parser::Anchor, vec![]);
    let entity = argument("facingEntity", Parser::OnePlayer, vec![anchor]).or_end();
    let facing = vec![
        word("entity", vec![entity]),
        argument("facingLocation", Parser::Location, vec![]),
    ];
    let look = vec![
        argument("rotation", Parser::Rotation, vec![]),
        word("facing", facing),
    ];
    let place = argument("location", Parser::Location, look).or_end();
    let targets = argument("targets", Parser::Players, vec![place, destination()]);
    word(
        name,
        vec![
            argument("location", Parser::Location, vec![]),
            destination(),
            targets,
        ],
    )
}

/// `effect give` and `effect clear`.
fn effect() -> Node {
    let kind = |next| argument("effect", Parser::Entry("minecraft:mob_effect"), next);
    let players = |next| argument("targets", Parser::Players, next);
    let limits = |min, max| Parser::Integer { min, max };
    let strength = || {
        let hide = argument("hideParticles", Parser::Bool, vec![]);
        vec![argument("amplifier", limits(0, u8::MAX.into()), vec![hide]).or_end()]
    };
    let timed = argument("seconds", limits(1, MAX_EFFECT_SECONDS), strength()).or_end();
    let endless = word("infinite", strength()).or_end();
    let given = kind(vec![timed, endless]).or_end();
    let cleared = players(vec![kind(vec![])]).or_end();
    word(
        "effect",
        vec![
            word("give", vec![players(vec![given])]),
            word("clear", vec![cleared]).or_end(),
        ],
    )
}

fn attribute() -> Node {
    let scale = || vec![argument("scale", Parser::Double, vec![])];
    let id = |next| argument("id", Parser::Id, next);
    let ways = Operation::ALL.map(|operation| word(operation.name(), vec![]));
    let base = vec![
        word("get", scale()).or_end(),
        word("set", vec![argument("value", Parser::Double, vec![])]),
        word("reset", vec![]),
    ];
    let added = argument("value", Parser::Double, ways.into());
    let asked = id(scale()).or_end();
    let modifier = vec![
        word("add", vec![id(vec![added])]),
        word("remove", vec![id(vec![])]),
        word("value", vec![word("get", vec![asked])]),
    ];
    let actions = vec![
        word("get", scale()).or_end(),
        word("base", base),
        word("modifier", modifier),
    ];
    let name = argument("attribute", Parser::Entry("minecraft:attribute"), actions);
    let target = argument("target", Parser::OnePlayer, vec![name]);
    word("attribute", vec![target])
}

/// `gamerule` with a word for each rule, as the values depend on it.
fn game_rule() -> Node {
    let rules = game_rules::all().map(|rule| {
        let value = match rule.kind() {
            Kind::Switch => Parser::Bool,
            Kind::Number(min, max) => Parser::Integer { min, max },
        };
        word(rule.name(), vec![argument("value", value, vec![])]).or_end()
    });
    word("gamerule", rules.collect())
}

/// Every command, in the order `help` lists them.
fn all() -> Vec<Node> {
    use Parser::{GameMode, Item, Location, Message, OnePlayer, Players, Profile, Time, Word};
    let time_of_day = ["day", "noon", "night", "midnight"].map(|name| word(name, vec![]));
    let questions = ["daytime", "gametime", "day"].map(|name| word(name, vec![]));
    let mut set: Vec<Node> = time_of_day.into();
    set.push(argument("time", Time(0), vec![]));
    let count = Parser::Integer {
        min: 1,
        max: MAX_GIVE_COUNT as i32,
    };
    let item = argument("item", Item, vec![argument("count", count, vec![])]).or_end();
    vec![
        word("help", vec![]),
        word("version", vec![]),
        word("ver", vec![]),
        word("list", vec![]),
        word("say", vec![argument("message", Message, vec![])]),
        word(
            "gamemode",
            vec![
                argument(
                    "gamemode",
                    GameMode,
                    vec![argument("target", Players, vec![])],
                )
                .or_end(),
            ],
        ),
        teleport("tp"),
        teleport("teleport"),
        word("give", vec![argument("targets", Players, vec![item])]),
        word(
            "time",
            vec![
                word("set", set),
                word("add", vec![argument("time", Time(0), vec![])]),
                word("query", questions.into()),
            ],
        ),
        word(
            "weather",
            ["clear", "rain", "thunder"]
                .map(|kind| word(kind, vec![argument("duration", Time(1), vec![])]).or_end())
                .into(),
        ),
        game_rule(),
        word(
            "difficulty",
            vec![
                word("peaceful", vec![]),
                word("easy", vec![]),
                word("normal", vec![]),
                word("hard", vec![]),
            ],
        )
        .or_end(),
        word(
            "summon",
            vec![
                word("cow", vec![argument("pos", Location, vec![])]).or_end(),
                word("minecraft:cow", vec![argument("pos", Location, vec![])]).or_end(),
                word("pig", vec![argument("pos", Location, vec![])]).or_end(),
                word("minecraft:pig", vec![argument("pos", Location, vec![])]).or_end(),
                word("sheep", vec![argument("pos", Location, vec![])]).or_end(),
                word("minecraft:sheep", vec![argument("pos", Location, vec![])]).or_end(),
                word("chicken", vec![argument("pos", Location, vec![])]).or_end(),
                word("minecraft:chicken", vec![argument("pos", Location, vec![])]).or_end(),
                word("zombie", vec![argument("pos", Location, vec![])]).or_end(),
                word("minecraft:zombie", vec![argument("pos", Location, vec![])]).or_end(),
                word("skeleton", vec![argument("pos", Location, vec![])]).or_end(),
                word(
                    "minecraft:skeleton",
                    vec![argument("pos", Location, vec![])],
                )
                .or_end(),
                word("spider", vec![argument("pos", Location, vec![])]).or_end(),
                word("minecraft:spider", vec![argument("pos", Location, vec![])]).or_end(),
                word("creeper", vec![argument("pos", Location, vec![])]).or_end(),
                word("minecraft:creeper", vec![argument("pos", Location, vec![])]).or_end(),
                word("lightning_bolt", vec![argument("pos", Location, vec![])]).or_end(),
                word(
                    "minecraft:lightning_bolt",
                    vec![argument("pos", Location, vec![])],
                )
                .or_end(),
            ],
        ),
        effect(),
        attribute(),
        word(
            "kick",
            vec![
                argument(
                    "target",
                    OnePlayer,
                    vec![argument("reason", Message, vec![])],
                )
                .or_end(),
            ],
        ),
        word(
            "ban",
            vec![
                argument(
                    "targets",
                    Profile,
                    vec![argument("reason", Message, vec![])],
                )
                .or_end(),
            ],
        ),
        word("pardon", vec![argument("targets", Profile, vec![])]),
        word(
            "ban-ip",
            vec![argument("target", Word, vec![argument("reason", Message, vec![])]).or_end()],
        ),
        word("pardon-ip", vec![argument("target", Word, vec![])]),
        word(
            "banlist",
            vec![word("ips", vec![]), word("players", vec![])],
        )
        .or_end(),
        word(
            "whitelist",
            vec![
                word("on", vec![]),
                word("off", vec![]),
                word("list", vec![]),
                word("reload", vec![]),
                word("add", vec![argument("targets", Profile, vec![])]),
                word("remove", vec![argument("targets", Profile, vec![])]),
            ],
        ),
        word("op", vec![argument("player", Profile, vec![])]),
        word("deop", vec![argument("player", Profile, vec![])]),
        word("stop", vec![]),
    ]
}

/// The Commands packet for a player with permission `level`.
pub(super) fn commands_packet(level: u8) -> Packet {
    let allowed: Vec<Node> = all()
        .into_iter()
        .filter(|node| required_level(node.name).is_some_and(|required| level >= required))
        .collect();
    let root = Node {
        name: "",
        parser: None,
        runs: false,
        next: allowed,
    };
    // Breadth first, so a node's children have consecutive numbers.
    let mut nodes = vec![&root];
    let mut encoded = Vec::new();
    let mut at = 0;
    while let Some(node) = nodes.get(at).copied() {
        let kind = match (at, node.parser) {
            (0, _) => 0,
            (_, None) => LITERAL,
            (_, Some(_)) => ARGUMENT,
        };
        encoded.push(kind | if node.runs { EXECUTABLE } else { 0 });
        put_varint(node.next.len() as u32, &mut encoded);
        for child in &node.next {
            put_varint(nodes.len() as u32, &mut encoded);
            nodes.push(child);
        }
        if at > 0 {
            put_string(node.name, &mut encoded);
        }
        if let Some(parser) = node.parser {
            parser.put(&mut encoded);
        }
        at += 1;
    }
    let mut body = Vec::new();
    put_varint(nodes.len() as u32, &mut body);
    body.extend(encoded);
    put_varint(0, &mut body); // the root's number
    Packet {
        id: clientbound::COMMANDS,
        body,
    }
}

#[cfg(test)]
mod tests {
    use super::super::commands::{COMMANDS, parse};
    use super::*;

    #[test]
    fn a_player_without_permissions_gets_only_the_open_commands() {
        let body = commands_packet(0).body;
        let mut expected = vec![5, 0, 4, 1, 2, 3, 4];
        for name in ["help", "version", "ver", "list"] {
            expected.extend([LITERAL | EXECUTABLE, 0, name.len() as u8]);
            expected.extend(name.as_bytes());
        }
        expected.push(0);
        assert_eq!(body, expected);
    }

    #[test]
    fn every_command_of_the_server_is_listed() {
        let names: Vec<&str> = all().iter().map(|node| node.name).collect();
        for (name, _, _) in COMMANDS {
            assert!(names.contains(&name), "{name}");
        }
    }

    /// An example of each way through the tree, as a player would type it.
    fn lines(node: &Node, typed: &str, out: &mut Vec<String>) {
        let example = match node.parser {
            Some(Parser::Word) => "10.0.0.7",
            None => node.name,
            Some(Parser::Integer { .. }) => "2",
            Some(Parser::Players | Parser::OnePlayer) => "@s",
            Some(Parser::Profile) => "Alex",
            Some(Parser::Location) => "1 ~2 -3",
            Some(Parser::Item) => "stone",
            Some(Parser::Message) => "some words",
            Some(Parser::GameMode) => "creative",
            Some(Parser::Time(_)) => "5d",
            Some(Parser::Rotation) => "~ -30.5",
            Some(Parser::Anchor) => "eyes",
            Some(Parser::Bool) => "true",
            Some(Parser::Double) => "0.5",
            Some(Parser::Id) => "map:boots",
            Some(Parser::Entry("minecraft:attribute")) => "max_health",
            Some(Parser::Entry(_)) => "minecraft:speed",
        };
        let typed = format!("{typed} {example}");
        if node.runs {
            out.push(typed.trim().to_owned());
        }
        for next in &node.next {
            lines(next, &typed, out);
        }
    }

    #[test]
    fn the_server_accepts_everything_the_list_allows() {
        let mut typed = Vec::new();
        for node in all() {
            lines(&node, "", &mut typed);
        }
        assert!(typed.len() > 25);
        for line in typed {
            assert!(parse(&line).is_ok(), "{line}: {:?}", parse(&line));
        }
    }
}
