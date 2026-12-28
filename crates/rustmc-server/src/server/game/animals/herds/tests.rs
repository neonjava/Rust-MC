//! Herds on new land, and the few animals that come later.
//!
//! Sources: docs/provenance/natural-spawning.md.

use std::path::PathBuf;

use serde_json::json;

use super::*;
use crate::server::game::entity_files::Kept;
use crate::server::game::falling::tests::test_game;
use crate::server::game::fluids::tests::set_named;
use crate::server::game::monsters::spawning::lists::SpawnLists;

const GROUND: i32 = 70;
const SIDE: i32 = 12;

fn lists(chance: f64) -> SpawnLists {
    let animals = json!([{"type": "minecraft:cow", "weight": 1, "count": 4}]);
    let biome = json!({"attributes": {
        "minecraft:gameplay/creature_world_gen_spawn_probability": chance,
        "minecraft:gameplay/natural_mob_spawns": {
            "argument": {"spawns_by_category": {"creature": animals}}}}});
    SpawnLists::everywhere(0..1_000, &biome)
}

/// A meadow of `SIDE` by `SIDE` chunks without animals.
fn meadow(chance: f64) -> (Game, PathBuf, Vec<ChunkPos>) {
    let chunks: Vec<_> = (0..SIDE)
        .flat_map(|x| (0..SIDE).map(move |z| (x, z)))
        .collect();
    let (mut game, dir) = test_game(&chunks);
    for x in 0..SIDE * CHUNK {
        for z in 0..SIDE * CHUNK {
            set_named(
                &mut game,
                (x, GROUND, z),
                "minecraft:grass_block[snowy=false]",
            );
        }
    }
    for (id, kind) in AnimalKind::ALL.into_iter().enumerate() {
        game.animal_types.set(kind, id as u32);
    }
    game.spawn_lists = Some(lists(chance));
    (game, dir, chunks)
}

fn end(game: Game, dir: PathBuf) {
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn one_chunk_in_ten_gets_a_herd_of_four_and_never_a_second_time() {
    let (mut game, dir, chunks) = meadow(0.1);
    for chunk in &chunks {
        game.settle_herds(*chunk);
    }
    let herds = |game: &Game| {
        let mut herds = std::collections::BTreeMap::<ChunkPos, usize>::new();
        for animal in game.animals.values() {
            *herds.entry(animal.chunk()).or_default() += 1;
        }
        herds
    };
    let settled = herds(&game);
    assert!((6..=24).contains(&settled.len()), "{settled:?}");
    assert!(settled.values().all(|size| size % 4 == 0), "{settled:?}");
    for animal in game.animals.values() {
        assert_eq!(animal.position[1], f64::from(GROUND + 1));
        let (half_width, _) = animal.bounds();
        for along in [animal.position[0], animal.position[2]] {
            let inside = along.rem_euclid(f64::from(CHUNK));
            assert!((half_width..=f64::from(CHUNK) - half_width).contains(&inside));
        }
    }
    // The land is made again, as after a crash.
    for chunk in &chunks {
        game.settle_herds(*chunk);
    }
    assert_eq!(herds(&game), settled);
    end(game, dir);
}

#[test]
fn land_with_a_herd_is_saved() {
    let (mut game, dir, _) = meadow(0.9);
    let changed = game.store.dirty_positions();
    game.store.mark_saved(&changed, |_| Vec::new());
    game.settle_herds((3, 3));
    assert!(!game.animals.is_empty());
    assert_eq!(game.store.dirty_positions(), [(3, 3)]);
    end(game, dir);
}

#[test]
fn no_herds_while_mobs_do_not_appear() {
    let (mut game, dir, chunks) = meadow(0.9);
    game.game_rules.set(GameRule::SpawnMobs, 0);
    for chunk in chunks {
        game.settle_herds(chunk);
    }
    assert!(game.animals.is_empty());
    end(game, dir);
}

#[test]
fn a_herd_needs_its_ground_and_room_for_its_whole_body() {
    let (mut game, dir, _) = meadow(0.1);
    let at = (5, 5);
    let place = |game: &mut Game| game.herd_place(AnimalKind::Cow, (0, 0), at);
    assert_eq!(place(&mut game), Some([5.0, f64::from(GROUND + 1), 5.0]));
    // Its body reaches over the edge of the block.
    set_named(&mut game, (4, GROUND + 1, 5), "minecraft:stone");
    assert_eq!(place(&mut game), None);
    set_named(&mut game, (4, GROUND + 1, 5), "minecraft:air");
    set_named(&mut game, (5, GROUND, 5), "minecraft:stone");
    assert_eq!(place(&mut game), None);
    // At the edge of a chunk it stands further inside.
    let corner = game.herd_place(AnimalKind::Cow, (1, 0), (0, 15));
    assert_eq!(corner, Some([16.9, f64::from(GROUND + 1), 15.0]));
    end(game, dir);
}

#[test]
fn rabbits_of_a_herd_have_one_coat() {
    let (mut game, dir, chunks) = meadow(0.0);
    let mut random = RandomSource::from_world_seed(9);
    for chunk in chunks {
        game.animals.clear();
        assert!(game.settle_herd(AnimalKind::Rabbit, 4, chunk, &mut random));
        let mut coats = game.animals.values().map(|one| {
            let rabbit = one.rabbit.as_ref().expect("a rabbit");
            rabbit.coat
        });
        let first = coats.next();
        assert!(first.is_some() && coats.all(|coat| Some(coat) == first));
    }
    end(game, dir);
}

#[test]
fn the_first_of_a_group_is_grown() {
    let mut random = RandomSource::from_world_seed(5);
    for kind in AnimalKind::ALL {
        assert!(!is_young(kind, 0, &mut random), "{kind:?}");
    }
    let mut young = |kind, others| {
        (0..2_000)
            .filter(|_| is_young(kind, others, &mut random))
            .count()
    };
    assert_eq!(young(AnimalKind::Rabbit, 1), 2_000);
    assert_eq!(
        (young(AnimalKind::Fox, 1), young(AnimalKind::Fox, 2)),
        (0, 2_000)
    );
    assert_eq!(young(AnimalKind::Wolf, 3), 0);
    assert!((60..=140).contains(&young(AnimalKind::Cow, 1)));
}

#[test]
fn those_that_come_later_need_their_ground_too() {
    let (mut game, dir, _) = meadow(0.1);
    let pos = (40, GROUND + 1, 40);
    assert!(game.can_animal_appear(AnimalKind::Cow, pos));
    assert!(
        !game.can_animal_appear(AnimalKind::Wolf, pos),
        "no tag here"
    );
    assert!(!game.can_animal_appear(AnimalKind::Cow, (40, GROUND + 2, 40)));
    end(game, dir);
}
