//! Checks the pushes between a player and a mob against those on the official server.
//!
//! Sources: docs/provenance/mob-behaviour.md.

use super::*;
use crate::server::game::combat::{Push, Told};
use crate::server::game::falling::tests::{add_player, test_game};
use crate::server::game::fluids::tests::fill_floor;
use crate::server::game::monsters::{MonsterKind, MonsterTypeIds};

const GROUND: i32 = 70;
const FEET: f64 = GROUND as f64 + 1.0;
const PLAYER: ConnectionId = 1;
const AT: [f64; 3] = [8.5, FEET, 8.5];
/// How far away the cave spider is, along z.
const GAP: f64 = 0.45;

/// A player on stone, and a cave spider next to them.
fn beside() -> (Game, std::path::PathBuf, i32) {
    let (mut game, dir) = test_game(&[(0, 0)]);
    fill_floor(&mut game, GROUND, 0..16, 0..16);
    game.monster_types = MonsterTypeIds::all_for_test();
    let _told = add_player(&mut game, PLAYER, AT);
    let player = game.players.get_mut(&PLAYER).expect("player");
    (player.position, player.on_ground) = (AT, true);
    let at = [AT[0], FEET, AT[2] + GAP];
    let id = game
        .spawn_monster(MonsterKind::CaveSpider, at)
        .expect("one");
    (game, dir, id)
}

/// How hard the spider is pushed in one tick in which it stays where it is.
fn push(game: &mut Game, id: i32) -> f64 {
    game.monsters.get_mut(&id).expect("one").velocity = [0.0; 3];
    game.push_mobs_apart();
    game.monsters[&id].velocity[2]
}

#[test]
fn a_mob_is_pushed_again_from_where_the_player_would_be() {
    let (mut game, dir, id) = beside();
    let pushes: Vec<_> = (0..30).map(|_| push(&mut game, id)).collect();
    // 0.05 × √0.45, and then the same from 0.16 blocks farther away.
    assert!((pushes[29] - 0.0726).abs() < 0.0005, "{}", pushes[29]);
    let speed = game.players[&PLAYER].speed();
    // With the first push of the next tick these are the 0.16 blocks.
    assert!((speed[2] + 0.127).abs() < 0.002, "{speed:?}");
    assert_eq!(
        game.players[&PLAYER].position, AT,
        "only the client moves them"
    );
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_hit_takes_the_player_out_of_reach_for_a_while() {
    let (mut game, dir, id) = beside();
    let both = (0..30).map(|_| push(&mut game, id)).last().expect("a push");
    let from = game.monsters[&id].position;
    game.push_player(PLAYER, from, Push::ByMob);
    let single = 0.05 * GAP.sqrt();
    let pushes: Vec<_> = (0..20).map(|_| push(&mut game, id)).collect();
    let alone = pushes
        .iter()
        .take_while(|push| (**push - single).abs() < 1e-6);
    let alone = alone.count();
    assert!((5..=11).contains(&alone), "{alone}: {pushes:?}");
    assert!((pushes[19] - both).abs() < 0.002);
    game.tell_pushes(Told::Next);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_player_at_a_wall_cannot_drift_away() {
    let (mut game, dir, id) = beside();
    let stone = game
        .source
        .tables
        .state("minecraft:stone")
        .expect("stone")
        .id;
    for y in [GROUND + 1, GROUND + 2] {
        game.store.set_block(8, y, 7, stone);
    }
    let player = game.players.get_mut(&PLAYER).expect("player");
    player.position[2] = 8.3;
    game.monsters.get_mut(&id).expect("one").position[2] = 8.3 + GAP;
    let last = (0..30).map(|_| push(&mut game, id)).last().expect("a push");
    assert!((last - 2.0 * 0.05 * GAP.sqrt()).abs() < 1e-6, "{last}");
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}
