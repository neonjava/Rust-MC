//! Game rules: the table, the command, and the file they are kept in.

use super::*;
use crate::server::game::commands::{Command, parse};
use crate::server::game::falling::tests::test_game;

#[test]
fn every_rule_stands_at_its_number() {
    for (at, entry) in RULES.iter().enumerate() {
        assert_eq!(entry.rule as usize, at, "{}", entry.name);
        assert!(entry.name.starts_with(NAMESPACE), "{}", entry.name);
        assert_eq!(GameRule::named(entry.name), Some(entry.rule));
        let default = entry.rule.shown(entry.default);
        assert_eq!(entry.rule.parse(&default), Ok(entry.default));
    }
    assert!(RULES.is_sorted_by_key(|entry| entry.name));
    assert_eq!(GameRule::named("doDaylightCycle"), None);
}

#[test]
fn values_outside_the_limits_are_refused_like_on_the_official_server() {
    let refused = |line: &str| parse(line).expect_err("a refusal");
    let height = "gamerule max_snow_accumulation_height";
    assert_eq!(
        refused(&format!("{height} 9")),
        "Integer must not be more than 8: found 9"
    );
    assert_eq!(
        refused(&format!("{height} -1")),
        "Integer must not be less than 0: found -1"
    );
    assert_eq!(
        refused("gamerule pvp maybe"),
        "Invalid boolean: expected 'true' or 'false' but found 'maybe'"
    );
    assert!(parse("gamerule random_tick_speed 2147483648").is_err());
    assert!(parse("gamerule nope").is_err() && parse("gamerule pvp true true").is_err());
    assert_eq!(
        parse("/gamerule minecraft:pvp false"),
        Ok(Command::GameRule(GameRule::Pvp, Some(0)))
    );
}

#[test]
fn the_command_asks_and_changes() {
    let (mut game, _) = test_game(&[(0, 0)]);
    let mut run = |rule, value| game.game_rule(rule, value);
    let pvp = GameRule::Pvp;
    let is = |text: &str| Ok(format!("Game rule pvp is {text}"));
    assert_eq!(run(pvp, None), is("currently set to true"));
    assert_eq!(run(pvp, Some(0)), is("now set to false"));
    assert_eq!(
        run(pvp, Some(0)),
        Err("Game rule pvp is already set to false".to_owned())
    );
    let raids = run(GameRule::Raids, Some(0)).expect("changed");
    assert!(raids.ends_with("does not act on this rule yet"));
}

#[test]
fn a_change_is_in_the_file_at_once_beside_rules_of_other_versions() {
    let (mut game, _) = test_game(&[(0, 0)]);
    let files = game.source.files.clone();
    let other = "minecraft:max_minecart_speed".to_owned();
    let saved = SavedRules::from([
        (other.clone(), Tag::Int(8)),
        ("minecraft:pvp".to_owned(), Tag::Byte(0)),
        // A height above the limit, and a switch that is not one.
        (
            "minecraft:max_snow_accumulation_height".to_owned(),
            Tag::Int(400),
        ),
        ("minecraft:raids".to_owned(), Tag::String("no".to_owned())),
    ]);
    files.save_game_rules(saved).expect("save");
    game.game_rules = GameRules::of_world(&files);
    assert!(!game.game_rules.is_on(GameRule::Pvp) && game.game_rules.is_on(GameRule::Raids));
    assert_eq!(
        game.game_rules.number(GameRule::MaxSnowAccumulationHeight),
        8
    );

    game.game_rule(GameRule::RandomTickSpeed, Some(20))
        .expect("changed");
    assert_eq!(GameRules::of_world(&files), game.game_rules);
    let saved = files.load_game_rules().expect("load");
    assert_eq!(saved.len(), RULES.len() + 1);
    assert_eq!(saved.get(&other), Some(&Tag::Int(8)));
}

#[test]
fn a_far_spawn_radius_does_not_load_the_world() {
    let (mut game, _) = test_game(&[(0, 0)]);
    game.world_spawn = Some([0, 64, 0]);
    game.game_rules.set(GameRule::RespawnRadius, i32::MAX);
    assert!(game.spawn_chunks().len() < 40);
}
