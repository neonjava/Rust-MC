//! Bolts in a small world, without the official data.
//!
//! Why: lightning is made of chances and is rare. These tests check what must
//! hold for every bolt, such as whom it reaches and what it leaves.

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::copper::{as_new, one_stage_back};
use super::*;
use crate::server::game::animals::AnimalKind;
use crate::server::game::fluids::tests::{make_game, set_named};
use crate::server::game::game_rules::GameRule;
use crate::vanilla::feature::BlockTags;

/// High above the flat ground, so that nothing else is near.
const HEIGHT: i32 = 100;
const CHUNKS: [(i32, i32); 4] = [(-1, -1), (0, -1), (-1, 0), (0, 0)];
const ROD: &str = "lightning_rod[facing=up,powered=false,waterlogged=false]";
const LOWER: &str =
    "oxidized_copper_door[facing=north,half=lower,hinge=left,open=false,powered=false]";

fn tables() -> Arc<RegistryTables> {
    let mut names = vec!["minecraft:fire".to_owned()];
    let fire = "minecraft:fire[age=0,east=false,north=false,south=false,up=false,west=false]";
    names.push(fire.to_owned());
    for wax in ["", "waxed_"] {
        names.push(format!("minecraft:{wax}copper_block"));
        for stage in ["", "exposed_", "weathered_", "oxidized_"] {
            if !stage.is_empty() {
                names.push(format!("minecraft:{wax}{stage}copper"));
            }
            for powered in ["false", "true"] {
                let rod = ROD.replace("powered=false", &format!("powered={powered}"));
                names.push(format!("minecraft:{wax}{stage}{rod}"));
            }
            let door = LOWER.replace("oxidized_", stage);
            names.push(format!("minecraft:{wax}{door}"));
            names.push(format!(
                "minecraft:{wax}{}",
                door.replace("half=lower", "half=upper")
            ));
        }
    }
    let mut states = crate::server::world::flat::state_ids();
    for name in names {
        let id = states.len() as u32;
        states.entry(name).or_insert_with(|| id.into());
    }
    let biomes = crate::server::world::flat::biome_ids();
    let json = serde_json::json!({
        "version": crate::chunk_adapter::SUPPORTED_VERSION,
        "protocol": crate::chunk_adapter::SUPPORTED_PROTOCOL,
        "block_state_count": states.len(),
        "block_states": states,
        "biome_count": biomes.len(),
        "biomes": biomes,
    });
    Arc::new(RegistryTables::from_provisioned(&json.to_string()).expect("tables"))
}

fn world() -> (Game, PathBuf) {
    let doors: Vec<String> = ["", "exposed_", "weathered_", "oxidized_"]
        .iter()
        .map(|stage| format!("minecraft:{stage}copper_door"))
        .collect();
    let doors: Vec<&str> = doors.iter().map(String::as_str).collect();
    let tags = BlockTags::from_pairs(&[
        ("minecraft:doors", doors.as_slice()),
        ("minecraft:causes_suffocation", &["minecraft:stone"]),
    ]);
    let (mut game, dir) = make_game(tables(), tags, &CHUNKS);
    game.lightning_type = Some(0);
    game.animal_types.set(AnimalKind::Cow, 0);
    game.game_rules
        .set(GameRule::FireSpreadRadiusAroundPlayer, -1);
    for x in -8..8 {
        for z in -8..8 {
            set_named(&mut game, (x, HEIGHT, z), "minecraft:stone");
        }
    }
    (game, dir)
}

/// A new bolt on top of the block at `(x, y, z)`.
fn strike(game: &mut Game, (x, y, z): Pos) {
    assert!(game.add_bolt([f64::from(x) + 0.5, f64::from(y + 1), f64::from(z) + 0.5]));
}

fn body(feet: [f64; 3]) -> Body {
    Body {
        feet,
        width: 1.0,
        height: 1.0,
        eye_height: 0.5,
    }
}

#[test]
fn a_bolt_flashes_two_to_four_times_for_two_ticks() {
    let mut random = RandomSource::from_world_seed(7);
    let mut lives = BTreeMap::new();
    for _ in 0..4_000 {
        let mut bolt = Bolt::new([0; 16], [0.0; 3], &mut random);
        let mut turns = Vec::new();
        while turns.last() != Some(&Turn::Ends) {
            turns.push(bolt.turn(&mut random));
        }
        let bright = turns.iter().filter(|turn| **turn == Turn::Strikes).count();
        assert!(matches!(bright, 4 | 6 | 8), "{turns:?}");
        assert_eq!(turns[..2], [Turn::Strikes; 2]);
        *lives.entry(turns.len()).or_insert(0) += 1;
    }
    // It is gone in the fifth tick at the earliest, and hardly ever later than
    // in the thirtieth, as on the official server.
    assert_eq!(lives.keys().next(), Some(&5));
    assert!(lives.range(31..).map(|(_, count)| count).sum::<i32>() < 20);
}

#[test]
fn a_bolt_reaches_three_blocks_aside_and_below_and_nine_up() {
    let mut random = RandomSource::from_world_seed(7);
    let bolt = Bolt::new([0; 16], [0.5, 10.0, 0.5], &mut random);
    for (feet, is_hit) in [
        ([3.9, 10.0, 0.5], true),
        ([4.1, 10.0, 0.5], false),
        ([0.5, 10.0, -2.9], true),
        ([0.5, 10.0, -3.1], false),
        ([0.5, 18.9, 0.5], true),
        ([0.5, 19.1, 0.5], false),
        ([0.5, 6.1, 0.5], true),
        ([0.5, 5.9, 0.5], false),
    ] {
        assert_eq!(bolt.reaches(&body(feet)), is_hit, "{feet:?}");
    }
}

#[test]
fn a_bolt_lights_more_fires_on_normal_than_on_easy() {
    let (mut game, dir) = world();
    let mut fires_after = |difficulty| {
        game.difficulty = difficulty;
        let mut fires = Vec::new();
        for _ in 0..40 {
            strike(&mut game, (0, HEIGHT, 0));
            game.tick_bolts();
            let mut lit = 0;
            for x in -2..=2 {
                for z in -2..=2 {
                    let at = (x, HEIGHT + 1, z);
                    if game.key_at(at).is_some_and(|key| key.contains("fire")) {
                        lit += 1;
                        set_named(&mut game, at, "minecraft:air");
                    }
                }
            }
            fires.push(lit);
        }
        fires
    };
    assert!(fires_after(Difficulty::Easy).iter().all(|lit| *lit == 1));
    let normal = fires_after(Difficulty::Normal);
    assert!(normal.iter().all(|lit| (1..=5).contains(lit)));
    assert!(normal.iter().any(|lit| *lit > 1));
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn copper_loses_a_stage_at_a_time() {
    for (old, new) in [
        ("oxidized_copper", Some("weathered_copper")),
        ("exposed_copper", Some("copper_block")),
        ("exposed_cut_copper_slab", Some("cut_copper_slab")),
        ("weathered_lightning_rod", Some("exposed_lightning_rod")),
        ("copper_block", None),
        ("waxed_oxidized_copper", None),
        ("stone", None),
    ] {
        let new = new.map(|name| format!("minecraft:{name}"));
        assert_eq!(one_stage_back(&format!("minecraft:{old}")), new, "{old}");
    }
    assert_eq!(
        as_new("minecraft:oxidized_copper"),
        "minecraft:copper_block"
    );
}

#[test]
fn a_struck_block_is_as_new_and_a_door_keeps_both_halves() {
    let (mut game, dir) = world();
    let block = (0, HEIGHT, 0);
    set_named(&mut game, block, "minecraft:oxidized_copper");
    game.strike_copper(block);
    assert_eq!(game.key_at(block), Some("minecraft:copper_block"));

    set_named(&mut game, block, "minecraft:waxed_oxidized_copper");
    game.strike_copper(block);
    assert_eq!(game.key_at(block), Some("minecraft:waxed_oxidized_copper"));

    let (lower, upper) = ((4, HEIGHT + 1, 4), (4, HEIGHT + 2, 4));
    set_named(&mut game, lower, &format!("minecraft:{LOWER}"));
    let high = LOWER.replace("half=lower", "half=upper");
    set_named(&mut game, upper, &format!("minecraft:{high}"));
    game.strike_copper(upper);
    for (at, half) in [(lower, "lower"), (upper, "upper")] {
        let key = game.key_at(at).expect("a block");
        assert_eq!(split_state(key).0, "minecraft:copper_door", "{key}");
        assert!(key.contains(&format!("half={half}")), "{key}");
    }
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_nearest_open_rod_draws_lightning_and_is_powered_for_eight_ticks() {
    let (mut game, dir) = world();
    let (near, far) = ((2, HEIGHT + 1, 2), (-7, HEIGHT + 1, -7));
    let ground = (0, HEIGHT + 1, 0);
    assert_eq!(game.nearest_rod(ground), None);
    set_named(&mut game, far, &format!("minecraft:oxidized_{ROD}"));
    assert_eq!(game.nearest_rod(ground), Some(far));
    set_named(&mut game, near, &format!("minecraft:{ROD}"));
    assert_eq!(game.nearest_rod(ground), Some(near));
    // One under a roof draws nothing, and neither does one out of reach.
    set_named(&mut game, (2, HEIGHT + 9, 2), "minecraft:stone");
    assert_eq!(game.nearest_rod(ground), Some(far));
    assert_eq!(game.nearest_rod((0, HEIGHT + 200, 0)), None);

    let powered = |game: &Game| game.key_at(far).expect("a rod").contains("powered=true");
    strike(&mut game, far);
    game.tick_bolts();
    let key = game.key_at(far).expect("a rod");
    assert_eq!(split_state(key).0, "minecraft:lightning_rod");
    for _ in 0..8 {
        assert!(powered(&game));
        game.tick();
    }
    assert!(!powered(&game));
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn lightning_goes_to_someone_in_the_open() {
    let (mut game, dir) = world();
    let feet = [3.5, f64::from(HEIGHT + 1), 0.5];
    let animal = game.spawn_animal(AnimalKind::Cow, feet, false, None);
    let cow = animal.expect("a cow");
    let ground = (0, HEIGHT + 1, 0);
    assert_eq!(game.someone_near(ground), Some((3, HEIGHT + 1, 0)));
    assert_eq!(game.someone_near((-1, HEIGHT + 1, 0)), None);
    assert_eq!(
        game.someone_near((0, HEIGHT - 20, 0)),
        Some((3, HEIGHT + 1, 0))
    );
    set_named(&mut game, (3, HEIGHT + 9, 0), "minecraft:stone");
    assert_eq!(game.someone_near(ground), None);

    let before = game.animals[&cow].health;
    strike(&mut game, (0, HEIGHT, 0));
    game.tick_bolts();
    assert_eq!(game.animals[&cow].health, before - DAMAGE);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}
