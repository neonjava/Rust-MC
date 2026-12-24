//! What endermen take, where they put it, and that it is not lost.
//!
//! Sources: docs/provenance/endermen.md.

use super::super::super::falling::tests::test_game;
use super::super::super::fluids::tests::fill_floor;
use super::super::super::harm::{Hazard, Source};
use super::super::despawn::stays_for_good;
use super::super::{Difficulty, MonsterKind, MonsterTypeIds};
use super::*;
use crate::server::items::ItemTable;
use crate::vanilla::feature::BlockTags;

const GROUND: i32 = 70;
const HOME: [f64; 3] = [8.5, GROUND as f64 + 1.0, 8.5];
const SAND: &str = "minecraft:sand";

fn with_enderman() -> (Game, std::path::PathBuf, i32) {
    let (mut game, dir) = test_game(&[(0, 0)]);
    fill_floor(&mut game, GROUND, 0..16, 0..16);
    game.block_tags = BlockTags::from_pairs(&[
        (HOLDABLE, &[SAND]),
        ("minecraft:air", &["minecraft:air"]),
        ("minecraft:blocks_motion", &["minecraft:stone", SAND]),
        ("minecraft:causes_suffocation", &["minecraft:stone", SAND]),
    ]);
    game.items = ItemTable::from_pairs(&[(SAND, 64)]);
    game.difficulty = Difficulty::Normal;
    game.monster_types = MonsterTypeIds::all_for_test();
    let id = game
        .spawn_monster(MonsterKind::Enderman, HOME)
        .expect("one");
    (game, dir, id)
}

fn end(game: Game, dir: std::path::PathBuf) {
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// Lets it carry until it has a block or has none.
fn carry_until(game: &mut Game, mob: &mut Monster, holds: bool) -> bool {
    (0..60_000).any(|_| {
        game.carry(mob);
        mob.ender.as_ref().is_some_and(|ender| ender.load.is_some()) == holds
    })
}

fn count(game: &Game, state: u32) -> usize {
    let cells = (0..16).flat_map(|x| (0..16).map(move |z| (x, z)));
    let at = |(x, z)| {
        (GROUND + 1..GROUND + 5).filter(move |y| game.store.block(x, *y, z) == Some(state))
    };
    cells.flat_map(at).count()
}

#[test]
fn it_takes_a_block_and_puts_it_down_again() {
    let (mut game, dir, id) = with_enderman();
    let sand = game.source.tables.state(SAND).expect("sand").id;
    let mut mob = game.monsters.remove(&id).expect("one");
    game.store.set_block(9, GROUND + 1, 8, sand);
    assert!(!stays_for_good(&mob));
    assert!(carry_until(&mut game, &mut mob, true));
    assert_eq!((count(&game, sand), mob.meta_dirty), (0, true));
    assert!(stays_for_good(&mob));
    assert!(carry_until(&mut game, &mut mob, false));
    assert_eq!(count(&game, sand), 1);
    end(game, dir);
}

#[test]
fn it_leaves_blocks_alone_behind_others_and_by_the_rule() {
    let (mut game, dir, id) = with_enderman();
    let state = |game: &Game, name| game.source.tables.state(name).expect("state").id;
    let (sand, stone) = (state(&game, SAND), state(&game, "minecraft:stone"));
    let mut mob = game.monsters.remove(&id).expect("one");
    game.store.set_block(10, GROUND + 1, 8, sand);
    game.store.set_block(9, GROUND + 1, 8, stone);
    assert!(!carry_until(&mut game, &mut mob, true));
    game.store.set_block(9, GROUND + 1, 8, sand);
    game.game_rules.set(GameRule::MobGriefing, 0);
    assert!(!carry_until(&mut game, &mut mob, true));
    end(game, dir);
}

#[test]
fn a_block_goes_only_where_nobody_stands() {
    let (mut game, dir, id) = with_enderman();
    let sand = game.source.tables.state(SAND).expect("sand").id;
    let mob = game.monsters.remove(&id).expect("one");
    // Everywhere it could put something, somebody stands.
    for x in 7..=9 {
        for z in 7..=9 {
            let at = [f64::from(x) + 0.5, HOME[1], f64::from(z) + 0.5];
            game.spawn_monster(MonsterKind::Zombie, at).expect("zombie");
        }
    }
    assert!((0..2_000).all(|_| !game.put_block(&mob, sand)));
    game.monsters.clear();
    assert!((0..2_000).any(|_| game.put_block(&mob, sand)));
    end(game, dir);
}

#[test]
fn what_it_carries_is_saved_and_falls_when_it_dies() {
    let (mut game, dir, id) = with_enderman();
    let mut mob = game.monsters.remove(&id).expect("one").saved();
    assert!(!mob.other.contains_key(CARRIES));
    mob.other
        .insert(CARRIES.to_owned(), Tag::String(SAND.to_owned()));
    let id = game
        .add_monster(MonsterKind::Enderman, mob, None)
        .expect("one");
    let saved = game.monsters[&id].saved();
    assert_eq!(
        saved.other.get(CARRIES),
        Some(&Tag::String(SAND.to_owned()))
    );
    game.hurt_monster(id, 100.0, Source::World(Hazard::Fall));
    let items: Vec<_> = game
        .drops
        .values()
        .map(|drop| drop.item.stack.item())
        .collect();
    assert_eq!(items, [SAND]);
    end(game, dir);
}

#[test]
fn a_block_that_is_not_known_is_kept_as_it_was() {
    let (mut game, dir, id) = with_enderman();
    let mut mob = game.monsters.remove(&id).expect("one").saved();
    let unknown = Tag::String("minecraft:of_tomorrow".to_owned());
    mob.other.insert(CARRIES.to_owned(), unknown.clone());
    let id = game
        .add_monster(MonsterKind::Enderman, mob, None)
        .expect("one");
    assert_eq!(
        game.monsters[&id].saved().other.get(CARRIES),
        Some(&unknown)
    );
    end(game, dir);
}
