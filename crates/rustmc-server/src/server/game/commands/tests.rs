//! Unit tests for command parsing.
//!
//! Why: the help text and what is accepted have to agree.

use super::super::texts::text;
use super::*;
use crate::commands::Coordinate;
use crate::storage::nbt::Tag;

/// Mistakes in the brackets of selectors, in the same way.
#[rustfmt::skip]
const SELECTOR_MISTAKES: [(&str, &str, usize); 60] = [
    ("effect give @a[name=B0,name=C0] speed", "argument.entity.options.inapplicable", 23),
    ("effect give @a[sort=foo] haste", "argument.entity.options.sort.irreversible", 20),
    ("effect give @a[limit=0] haste", "argument.entity.options.limit.toosmall", 21),
    ("effect give @a[limit=-1] haste", "argument.entity.options.limit.toosmall", 21),
    ("effect give @a[limit=x] haste", "parsing.int.expected", 21),
    ("effect give @a[limit=1,limit=2] haste", "argument.entity.options.inapplicable", 23),
    ("effect give @s[limit=1] haste", "argument.entity.options.inapplicable", 15),
    ("effect give @s[sort=nearest] haste", "argument.entity.options.inapplicable", 15),
    ("effect give @a[gamemode=foo] luck", "argument.entity.options.mode.invalid", 24),
    ("effect give @a[gamemode=survival,gamemode=adventure] luck", "argument.entity.options.inapplicable", 33),
    ("effect give @a[level=-1] luck", "argument.entity.options.level.negative", 21),
    ("effect give @a[level=5..1] luck", "argument.range.swapped", 21),
    ("effect give @a[level=] luck", "argument.range.empty", 21),
    ("effect give @a[level=1.5] luck", "parsing.int.invalid", 21),
    ("effect give @a[limit=1", "argument.entity.options.unterminated", 22),
    ("effect give @a[limit=1 sort=nearest] luck", "argument.entity.options.unterminated", 23),
    ("effect give @a[limit", "argument.entity.options.valueless", 15),
    ("effect give @a[limit]", "argument.entity.options.valueless", 15),
    ("effect give @a[limit=", "parsing.int.expected", 21),
    ("effect give @a[", "argument.entity.options.unterminated", 15),
    ("effect give @a[foo=1] luck", "argument.entity.options.unknown", 15),
    ("effect give @a[=1] luck", "argument.entity.options.unknown", 15),
    ("effect give @a[distance=-1] luck", "argument.entity.options.distance.negative", 24),
    ("effect give @a[distance=..-1] luck", "argument.entity.options.distance.negative", 24),
    ("effect give @a[distance=5..1] luck", "argument.range.swapped", 24),
    ("effect give @a[distance=..] luck", "argument.range.empty", 24),
    ("effect give @a[distance=x] luck", "argument.range.empty", 24),
    ("effect give @a[distance=1,distance=2] luck", "argument.entity.options.inapplicable", 26),
    ("effect give @a[x=1,x=2] luck", "argument.entity.options.inapplicable", 19),
    ("effect give @a[x=foo] luck", "parsing.double.expected", 17),
    ("attribute @a[limit=2] max_health get", "argument.entity.toomany", 0),
    ("attribute @a[name=B0] max_health get", "argument.entity.toomany", 0),
    ("attribute @e[type=cow] max_health get", "argument.entity.toomany", 0),
    ("effect give @e[type=foo] speed", "argument.entity.options.type.invalid", 20),
    ("effect give @e[type=cow,type=pig] speed", "argument.entity.options.inapplicable", 24),
    ("gamemode survival @e", "argument.player.entities", 0),
    ("gamemode survival @n", "argument.player.entities", 0),
    ("give @e[type=cow] stone", "argument.player.entities", 0),
    ("attribute @e[type=player] max_health get", "argument.entity.toomany", 0),
    ("effect give @a[name=!B0,name=C0] speed", "argument.entity.options.inapplicable", 29),
    ("effect give @a[name=!B0,name=A0,name=!C0] speed", "argument.entity.options.inapplicable", 29),
    ("effect give @a[gamemode=!creative,gamemode=survival] speed 5", "argument.entity.options.inapplicable", 43),
    ("effect give @a[gamemode=survival,gamemode=!creative] speed 5", "argument.entity.options.inapplicable", 33),
    ("effect give @a[type=!cow,type=player] speed 6", "argument.entity.options.inapplicable", 30),
    ("effect give @a[name=B 0] speed", "argument.entity.options.unterminated", 22),
    ("effect give @a[name=\"B] speed", "parsing.quote.expected.end", 29),
    ("effect give @a[distance=1..x] speed", "argument.entity.options.unterminated", 27),
    ("effect give @a[distance=1...5] speed", "argument.range.swapped", 24),
    ("effect give @a[distance=1.5.2] speed", "parsing.double.invalid", 24),
    ("effect give @a[dx=x] speed", "parsing.double.expected", 18),
    ("effect give @a[level=-5..-1] speed", "argument.entity.options.level.negative", 21),
    ("effect give @a[sort=] speed", "argument.entity.options.sort.irreversible", 20),
    ("effect give @a[gamemode=] speed", "argument.entity.options.mode.invalid", 24),
    ("effect give @a[type=] speed", "argument.entity.options.type.invalid", 20),
    ("effect give @a[team=a,team=b] speed", "argument.entity.options.inapplicable", 22),
    ("effect give @a[team=!a,team=b] speed", "argument.entity.options.inapplicable", 28),
    ("effect give @a[Limit=1] speed", "argument.entity.options.unknown", 15),
    ("effect give @a[limit=1]x speed", "command.expected.separator", 23),
    ("effect give @a[limit=99999999999] speed", "parsing.int.invalid", 21),
    ("effect give @a[limit=1,,sort=nearest] speed", "argument.entity.options.unknown", 23),
];

/// Lines that the official server refuses, with the key of its answer and the character where it
/// says that the mistake is.
#[rustfmt::skip]
const MISTAKES: [(&str, &str, usize); 143] = [
    ("time query daytime", "argument.resource.not_found", 18),
    ("time", "command.unknown.command", 4),
    ("gamemode foo", "argument.gamemode.invalid", 12),
    ("gamemode", "command.unknown.command", 8),
    ("give @s nope", "argument.item.id.invalid", 8),
    ("give @s stone 0", "argument.integer.low", 14),
    ("give @s", "command.unknown.command", 7),
    ("weather foo", "command.unknown.argument", 8),
    ("difficulty foo", "command.unknown.argument", 11),
    ("gamerule nope", "command.unknown.argument", 9),
    ("gamerule keep_inventory 5", "parsing.bool.invalid", 24),
    ("effect give @s nope", "argument.resource.not_found", 19),
    ("attribute @s nope get", "argument.resource.not_found", 17),
    ("summon nope", "argument.resource.not_found", 11),
    ("summon", "command.unknown.command", 6),
    ("say", "command.unknown.command", 3),
    ("nope", "command.unknown.command", 0),
    ("kick", "command.unknown.command", 4),
    ("time set", "command.unknown.command", 8),
    ("time set 5 6", "command.unknown.argument", 11),
    ("time foo", "command.unknown.argument", 5),
    ("time query", "command.unknown.command", 10),
    ("time query foo", "argument.resource.not_found", 14),
    ("time add", "command.unknown.command", 8),
    ("time add x", "parsing.float.expected", 9),
    ("time add 5x", "argument.time.invalid_unit", 11),
    ("gamemode 1", "argument.gamemode.invalid", 10),
    ("gamemode c", "argument.gamemode.invalid", 10),
    ("gamemode Creative", "argument.gamemode.invalid", 17),
    ("gamemode survival A0 x", "command.unknown.argument", 21),
    ("gamemode survival @x", "argument.entity.selector.unknown", 19),
    ("gamemode survival @", "argument.entity.selector.missing", 19),
    ("gamemode survival toolongnametoolongname", "argument.entity.invalid", 18),
    ("gamemode creative @e", "argument.player.entities", 0),
    ("tp", "command.unknown.command", 2),
    ("tp @s x y z", "command.unknown.argument", 6),
    ("tp ~ ~", "command.unknown.argument", 3),
    ("tp ~ ~ ^1", "command.unknown.argument", 3),
    ("tp @s ~ ~ ~ 5", "command.unknown.argument", 6),
    ("tp @s ~ ~ ~ facing", "command.unknown.command", 18),
    ("tp @s ~ ~ ~ facing entity B0 nose", "command.unknown.argument", 6),
    ("tp B0 @a", "command.unknown.argument", 6),
    ("tp @s 1 -60 1 facing 1 2", "command.unknown.argument", 6),
    ("tp @s ~ ~ ~ x y", "command.unknown.argument", 6),
    ("give", "command.unknown.command", 4),
    ("give @s stone x", "parsing.int.expected", 14),
    ("give @s stone -1", "argument.integer.low", 14),
    ("give @s stone 1 2", "command.unknown.argument", 16),
    ("give @s Stone", "argument.item.id.invalid", 8),
    ("give @s minecraft:", "argument.item.id.invalid", 8),
    ("give @e stone", "argument.player.entities", 0),
    ("weather", "command.unknown.command", 7),
    ("weather clear 0", "argument.time.tick_count_too_low", 15),
    ("weather rain 5x", "argument.time.invalid_unit", 15),
    ("weather rain 5 5", "command.unknown.argument", 15),
    ("weather rain -5", "argument.time.tick_count_too_low", 15),
    ("difficulty 1", "command.unknown.argument", 11),
    ("difficulty easy easy", "command.unknown.argument", 16),
    ("difficulty Hard", "command.unknown.argument", 11),
    ("difficulty e", "command.unknown.argument", 11),
    ("gamerule", "command.unknown.command", 8),
    ("gamerule keep_inventory true true", "command.unknown.argument", 29),
    ("gamerule keep_inventory TRUE", "parsing.bool.invalid", 24),
    ("gamerule random_tick_speed -1", "argument.integer.low", 27),
    ("gamerule random_tick_speed abc", "parsing.int.expected", 27),
    ("gamerule random_tick_speed 1.5", "parsing.int.invalid", 27),
    ("gamerule keepInventory", "command.unknown.argument", 9),
    ("gamerule random_tick_speed 99999999999", "parsing.int.invalid", 27),
    ("gamerule a:b:c", "command.unknown.argument", 9),
    ("effect", "command.unknown.command", 6),
    ("effect foo", "command.unknown.argument", 7),
    ("effect give", "command.unknown.command", 11),
    ("effect give @s", "command.unknown.command", 14),
    ("effect give @s speed 0", "argument.integer.low", 21),
    ("effect give @s speed 1000001", "argument.integer.big", 21),
    ("effect give @s speed x", "parsing.int.expected", 21),
    ("effect give @s speed 5 256", "argument.integer.big", 23),
    ("effect give @s speed 5 -1", "argument.integer.low", 23),
    ("effect give @s speed 5 1 x", "parsing.bool.invalid", 25),
    ("effect give @s speed 5 1 true x", "command.unknown.argument", 30),
    ("effect clear @s foo", "argument.resource.not_found", 19),
    ("effect give @s Speed", "argument.resource.not_found", 15),
    ("attribute", "command.unknown.command", 9),
    ("attribute @s", "command.unknown.command", 12),
    ("attribute @s max_health", "command.unknown.command", 23),
    ("attribute @s max_health foo", "command.unknown.argument", 24),
    ("attribute @s max_health base", "command.unknown.command", 28),
    ("attribute @s max_health base foo", "command.unknown.argument", 29),
    ("attribute @s max_health base set", "command.unknown.command", 32),
    ("attribute @s max_health base set x", "parsing.double.expected", 33),
    ("attribute @s max_health get x", "parsing.double.expected", 28),
    ("attribute @s max_health modifier add x 1 foo", "command.unknown.argument", 41),
    ("attribute @s max_health modifier add A 1 add_value", "command.expected.separator", 37),
    ("attribute @s max_health modifier add x y add_value", "parsing.double.expected", 39),
    ("attribute @a max_health get", "argument.entity.toomany", 0),
    ("attribute @s max_health get 1 2", "command.unknown.argument", 30),
    ("attribute @s max_health base set 1e1", "command.expected.separator", 34),
    ("attribute @e max_health get", "argument.entity.toomany", 0),
    ("summon Cow", "argument.resource.not_found", 7),
    ("summon cow 1 2", "argument.pos3d.incomplete", 11),
    ("summon cow x y z", "parsing.double.expected", 11),
    ("summon a:b", "argument.resource.not_found", 10),
    ("kick @x", "argument.entity.selector.unknown", 6),
    ("kick @e", "argument.player.entities", 0),
    ("ban", "command.unknown.command", 3),
    ("ban @x", "argument.entity.selector.unknown", 5),
    ("whitelist", "command.unknown.command", 9),
    ("whitelist foo", "command.unknown.argument", 10),
    ("whitelist add", "command.unknown.command", 13),
    ("whitelist add @x", "argument.entity.selector.unknown", 15),
    ("whitelist add a b", "command.unknown.argument", 16),
    ("whitelist on x", "command.unknown.argument", 13),
    ("op", "command.unknown.command", 2),
    ("op @x", "argument.entity.selector.unknown", 4),
    ("op a b", "command.unknown.argument", 5),
    ("deop", "command.unknown.command", 4),
    ("list foo", "command.unknown.argument", 5),
    ("list uuids x", "command.unknown.argument", 11),
    ("stop now", "command.unknown.argument", 5),
    ("  time   set  5", "command.unknown.command", 0),
    ("time set 5 ", "command.unknown.argument", 10),
    ("TIME set 5", "command.unknown.command", 0),
    ("time  set 5", "command.unknown.argument", 5),
    ("/time set 5", "command.unknown.command", 0),
    ("\"time\" set 5", "command.unknown.command", 0),
    ("gamemode \"creative\"", "argument.gamemode.invalid", 9),
    ("kick \"", "parsing.quote.expected.end", 6),
    ("aaaaaaaaaaaaaaaaaaaaaaa bbbbb", "command.unknown.command", 0),
    ("gamemode survival nobody nobody nobody", "command.unknown.argument", 25),
    ("", "command.unknown.command", 0),
    ("gamemode survival \"a", "parsing.quote.expected.end", 20),
    ("gamemode survival \"a\\b\"", "parsing.quote.escape", 21),
    ("gamemode survival \"\"", "argument.entity.invalid", 18),
    ("tp ~ ^ ~", "command.unknown.argument", 3),
    ("tp ^ ~ ~", "command.unknown.argument", 3),
    ("tp @s 1 2", "command.unknown.argument", 6),
    ("tp @s ~x ~ ~", "command.unknown.argument", 6),
    ("tp B0 A0 x", "command.unknown.argument", 6),
    ("kick a:b", "command.expected.separator", 6),
    ("give @s a:b:c", "argument.id.invalid", 8),
    ("give @s stone:", "argument.item.id.invalid", 8),
    ("give @s mine/craft:stone", "argument.id.invalid", 8),
    ("attribute @s max_health modifier add a:b:c 1 add_value", "argument.id.invalid", 37),
];

/// Reads a line of an operator in a world that has everything but `nope` and `foo`.
pub(in crate::server::game) fn parse(line: &str) -> Result<Command, Mistake> {
    let known = |registry: &str, id: &str| {
        let has = !matches!(
            id,
            "minecraft:nope" | "minecraft:foo" | "minecraft:" | "a:b" | "stone:"
        );
        has && (registry.ends_with(":item")
            || registry.ends_with(":entity_type")
            || super::super::command_run::is_known(registry, id))
    };
    super::parse(line, 4, &known)
}

#[test]
fn mistakes_are_found_where_the_official_server_finds_them() {
    for (line, key, at) in MISTAKES.into_iter().chain(SELECTOR_MISTAKES) {
        let mistake = parse(line).expect_err(line);
        let told = mistake.clone().told(line);
        let words = &told[0].get("extra").and_then(Tag::as_list).expect("a text")[0];
        assert_eq!(words.get("translate"), Some(&text(key)), "{line}");
        assert_eq!(
            told[1],
            Mistake::new("", vec![]).at(at).told(line)[1],
            "{line}"
        );
    }
}

/// Who may not use a command is not told that there is one.
#[test]
fn commands_of_a_higher_level_are_unknown() {
    let known = |_: &str, _: &str| true;
    let unknown = Mistake::new("command.unknown.command", vec![]).at(0);
    for (name, needed, _) in COMMANDS {
        for level in 0..needed {
            assert_eq!(
                super::parse(name, level, &known),
                Err(unknown.clone()),
                "{name}"
            );
        }
    }
}

#[test]
fn simple_commands_parse() {
    assert_eq!(parse("help"), Ok(Command::Help(None)));
    let list = |uuids| Ok(Command::List { uuids });
    assert_eq!(parse("list"), list(false));
    assert_eq!(parse("list uuids"), list(true));
    assert_eq!(parse("stop"), Ok(Command::Stop));
    assert_eq!(
        parse("say hello  world"),
        Ok(Command::Say("hello  world".to_owned()))
    );
}

/// A command that is not in the table can be run by nobody.
#[test]
fn every_usage_line_parses_to_a_command_of_that_table_row() {
    let examples = [
        "help",
        "version",
        "list",
        "say hi",
        "gamemode creative",
        "tp 1 2 3",
        "give Steve stone",
        "time set day",
        "weather thunder 5d",
        "gamerule pvp",
        "difficulty",
        "summon cow",
        "effect give Steve speed",
        "attribute Steve luck get",
        "kick Steve",
        "ban Steve",
        "pardon Steve",
        "ban-ip 10.0.0.7 being rude",
        "pardon-ip 10.0.0.7",
        "banlist",
        "whitelist on",
        "op Steve",
        "deop Steve",
        "stop",
    ];
    assert_eq!(examples.len(), COMMANDS.len());
    for (example, (name, level, _)) in examples.iter().zip(COMMANDS) {
        let command = parse(example).unwrap_or_else(|text| panic!("{example}: {text:?}"));
        assert_eq!(command.name(), name);
        assert_eq!(required_level(command.name()), Some(level));
    }
}

#[test]
fn gamemode_accepts_names_and_ids_and_an_optional_target() {
    assert_eq!(
        parse("gamemode creative"),
        Ok(Command::GameMode {
            mode: GameMode::Creative,
            target: None
        })
    );
    assert_eq!(
        parse("gamemode spectator Alex"),
        Ok(Command::GameMode {
            mode: GameMode::Spectator,
            target: Some(TargetSelector::Named("Alex".to_owned()))
        })
    );
    assert!(parse("gamemode god").is_err());
}

#[test]
fn teleport_takes_positions_players_and_targets() {
    assert_eq!(
        parse("tp 1 ~2 -3.5"),
        Ok(Command::Teleport {
            targets: None,
            destination: Destination::Position(Coordinates3 {
                // A whole number is the middle of the block.
                x: Coordinate::Absolute(1.5),
                y: Coordinate::Relative(2.0),
                z: Coordinate::Absolute(-3.5),
            }),
        })
    );
    assert_eq!(
        parse("teleport @a Steve"),
        Ok(Command::Teleport {
            targets: Some(TargetSelector::AllPlayers),
            destination: Destination::Player(TargetSelector::Named("Steve".to_owned())),
        })
    );
    assert!(parse("tp ^ ^ ^1").is_ok());
    assert!(parse("tp ^ ~ ~").is_err(), "all or none");
}

#[test]
fn teleport_takes_a_direction_after_the_place() {
    let look = |words: &str| match parse(&format!("tp @s 1.0 2 3.0 {words}")) {
        Ok(Command::Teleport {
            destination: Destination::Facing(at, look),
            ..
        }) => {
            assert_eq!(
                at.resolve_with_rotation([0.0; 3], [0.0; 2]),
                [1.0, 2.0, 3.0]
            );
            Some(look)
        }
        _ => None,
    };
    let steve = |eyes| {
        Some(Look::Player {
            target: TargetSelector::Named("Steve".to_owned()),
            eyes,
        })
    };
    assert_eq!(
        look("-90 ~5"),
        Some(Look::Rotation(
            Coordinate::Absolute(-90.0),
            Coordinate::Relative(5.0)
        ))
    );
    let Some(Look::At(at)) = look("facing 0 4 0.0") else {
        panic!("a place to face");
    };
    assert_eq!(
        at.resolve_with_rotation([0.0; 3], [0.0; 2]),
        [0.5, 4.0, 0.0]
    );
    assert_eq!(look("facing entity Steve"), steve(false));
    assert_eq!(look("facing entity Steve feet"), steve(false));
    assert_eq!(look("facing entity Steve eyes"), steve(true));
    for wrong in [
        "90",
        "a b",
        "^ ^",
        "NaN 0",
        "1e300 0",
        "0 inf",
        "facing",
        "facing entity",
        "facing 1 2",
        "facing entity Steve nose",
        "0 0 0",
    ] {
        assert_eq!(look(wrong), None, "{wrong}");
    }
    // As on the official server, only with the players named before the place.
    assert!(parse("tp 1 2 3 -90 0").is_err());
}

#[test]
fn give_namespaces_items_and_bounds_counts() {
    assert_eq!(
        parse("give @s stone 32"),
        Ok(Command::Give {
            targets: TargetSelector::Self_,
            item: "minecraft:stone".to_owned(),
            count: 32,
        })
    );
    assert!(parse("give @s stone 0").is_err());
}

#[test]
fn time_accepts_named_times_and_units() {
    assert_eq!(
        parse("time set noon"),
        Ok(Command::Time(TimeAction::Marker(
            "minecraft:noon".to_owned()
        )))
    );
    assert_eq!(
        parse("time add 2d"),
        Ok(Command::Time(TimeAction::Add(48_000)))
    );
    assert_eq!(parse("time add 3s"), Ok(Command::Time(TimeAction::Add(60))));
    assert_eq!(
        parse("time query gametime"),
        Ok(Command::Time(TimeAction::Query(TimeQuery::GameTime)))
    );
    assert_eq!(
        parse("weather rain 2s"),
        Ok(Command::Weather(WeatherKind::Rain, Some(40)))
    );
    assert_eq!(
        parse("weather clear"),
        Ok(Command::Weather(WeatherKind::Clear, None))
    );
    for wrong in ["weather", "weather snow", "weather rain 0"] {
        assert!(parse(wrong).is_err(), "{wrong}");
    }
    assert!(parse("time add noon").is_err(), "named times only for set");
    // Not a time, but it could be the name of one.
    let name = "minecraft:-5".to_owned();
    assert_eq!(
        parse("time set -5"),
        Ok(Command::Time(TimeAction::Marker(name)))
    );
}

#[test]
fn kick_op_and_deop_name_players() {
    assert_eq!(
        parse("kick Bob being rude"),
        Ok(Command::Kick {
            target: TargetSelector::Named("Bob".to_owned()),
            reason: Some("being rude".to_owned()),
        })
    );
    let alex = TargetSelector::Named("Alex".to_owned());
    assert_eq!(parse("op Alex"), Ok(Command::Op(alex.clone())));
    assert_eq!(parse("op @a"), Ok(Command::Op(TargetSelector::AllPlayers)));
    assert_eq!(parse("deop Alex"), Ok(Command::Deop(alex)));
}

#[test]
fn levels_follow_the_vanilla_command_pages() {
    assert_eq!(required_level("help"), Some(0));
    assert_eq!(required_level("teleport"), Some(2));
    assert_eq!(required_level("kick"), Some(3));
    assert_eq!(required_level("stop"), Some(4));
    assert_eq!(required_level("nope"), None);
}

#[test]
fn every_command_has_the_level_listed_for_its_name() {
    let lines = [
        "help",
        "ver",
        "list",
        "say hi",
        "gamemode creative",
        "teleport 1 2 3",
        "give @s stone",
        "time query day",
        "weather clear",
        "gamerule minecraft:random_tick_speed 20",
        "difficulty hard",
        "summon cow 1 64 2",
        "effect clear",
        "attribute Alex max_health base set 30",
        "kick Alex",
        "ban Alex griefing",
        "pardon Alex",
        "ban-ip Alex",
        "pardon-ip 10.0.0.7",
        "banlist players",
        "whitelist add Alex",
        "op Alex",
        "deop Alex",
        "stop",
    ];
    let names: Vec<&str> = lines
        .iter()
        .map(|line| parse(line).expect(line).name())
        .collect();
    let listed: Vec<&str> = COMMANDS.iter().map(|(name, _, _)| *name).collect();
    assert_eq!(names, listed);
}

#[test]
fn the_ban_list_is_shown_whole_or_by_kind() {
    for (line, kind) in [
        ("banlist", BanKind::All),
        ("banlist players", BanKind::Players),
        ("banlist ips", BanKind::Addresses),
    ] {
        assert_eq!(parse(line), Ok(Command::BanList(kind)));
    }
    assert!(parse("banlist everything").is_err());
}

#[test]
fn the_signed_part_of_a_command_is_its_message() {
    for (line, signed) in [
        ("say hi there", Some(("message", "hi there"))),
        ("kick Steve too loud", Some(("reason", "too loud"))),
        ("ban Steve too loud", Some(("reason", "too loud"))),
        ("ban-ip 10.0.0.7 too loud", Some(("reason", "too loud"))),
        ("ban-ip 10.0.0.7", None),
        ("list", None),
        ("tp @s 1 2 3", None),
    ] {
        assert_eq!(message_argument(line), signed, "{line}");
    }
}

#[test]
fn effect_and_attribute_refuse_what_the_official_server_refuses() {
    for line in [
        "effect give Alex speed 0",
        "effect give Alex speed 1000001",
        "effect give Alex speed 5 256",
        "effect give Alex speed 5 1 maybe",
        "effect give Alex nope",
        "effect give Alex speed 5 1 true more",
        "effect clear Alex speed more",
        "attribute Alex nope get",
        "attribute Alex luck base set NaN",
        "attribute Alex luck base set inf",
        "attribute Alex luck modifier add a:b:c 1 add_value",
        "attribute Alex luck modifier add Boots 1 add_value",
        "attribute Alex luck modifier add boots 1 divide",
        "attribute Alex luck",
    ] {
        assert!(parse(line).is_err(), "{line}");
    }
    let Ok(Command::Effect(EffectAction::Give { effect, .. })) =
        parse("effect give Alex saturation 7 255 true")
    else {
        panic!("a give command");
    };
    assert_eq!((effect.left, effect.strength), (Some(7), 255));
}

impl Command {
    /// The command's name in [`COMMANDS`], so that a new one cannot be left out here.
    fn name(&self) -> &'static str {
        match self {
            Self::Help(_) => "help",
            Self::Version => "version",
            Self::List { .. } => "list",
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
