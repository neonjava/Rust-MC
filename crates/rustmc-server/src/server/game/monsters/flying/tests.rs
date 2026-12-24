//! Flight, circles, dives and files of phantoms.
//!
//! Sources: docs/provenance/phantoms.md.

use super::super::super::falling::tests::test_game;
use super::super::super::fluids::tests::fill_floor;
use super::super::MonsterTypeIds;
use super::*;
use crate::server::game::animals::AnimalKind;
use crate::server::game::harm::{Hazard, Source};

const GROUND: i32 = 70;
const FEET: f64 = GROUND as f64 + 1.0;
const PLAYER: ConnectionId = 7;
/// The tick in which a new one looks around, and the one in which it dives.
const LOOKS: u32 = 21;
const DIVES: u32 = 29;

/// A stone floor of three by three chunks, and a phantom so many blocks above its
/// middle.
fn with_phantom(above: f64) -> (Game, std::path::PathBuf, Monster) {
    let chunks: Vec<_> = (0..3).flat_map(|x| (0..3).map(move |z| (x, z))).collect();
    let (mut game, dir) = test_game(&chunks);
    fill_floor(&mut game, GROUND, 0..48, 0..48);
    game.difficulty = Difficulty::Normal;
    game.monster_types = MonsterTypeIds::all_for_test();
    let at = [24.5, FEET + above, 24.5];
    let id = game.spawn_monster(MonsterKind::Phantom, at);
    let mob = game.monsters.remove(&id.expect("one")).expect("one");
    (game, dir, mob)
}

fn end(game: Game, dir: std::path::PathBuf) {
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

fn flyer(mob: &Monster) -> &Flyer {
    mob.flyer.as_ref().expect("a phantom")
}

fn new_flyer() -> Flyer {
    Flyer::of(MonsterKind::Phantom, &BTreeMap::new()).expect("a phantom")
}

#[test]
fn it_steers_like_one_on_the_official_server() {
    /// Place, speed, yaw and pitch of one that turned as hard as it could, and then
    /// flew on towards the same goal.
    type Seen = ([f64; 3], [f64; 3], f32, f32);
    const TICKS: [Seen; 4] = [
        (
            [341.101194998123, 211.34184666625436, 341.6326542225212],
            [
                -0.045225173458324656,
                -0.007954385696033765,
                0.09250299351829472,
            ],
            41.888947,
            -6.0775666,
        ),
        (
            [341.04254329276046, 211.33492804279663, 341.73290656131877],
            [
                -0.05337305341811035,
                -0.006295947527970859,
                0.09122963093503178,
            ],
            42.776947,
            -6.1115475,
        ),
        (
            [340.973636631599, 211.32923690279893, 341.8357007083791],
            [
                -0.06270506346408733,
                -0.005178937547161009,
                0.09354267652074948,
            ],
            43.158783,
            -6.1878176,
        ),
        (
            [340.8939545862129, 211.32433672608047, 341.9433730614867],
            [
                -0.07251066339107962,
                -0.004459160942304966,
                0.09798184415176053,
            ],
            43.474823,
            -6.3070736,
        ),
    ];
    let mut flyer = new_flyer();
    flyer.goal = [338.4730187765556, 210.95637870039513, 344.4731224216768];
    flyer.speed = SLOW;
    let is_near = |ours: f64, theirs: f64| (ours - theirs).abs() < 1.0e-4;
    for [from, to] in TICKS.array_windows() {
        let (yaw, pitch, velocity) = flyer.steer(from.0, from.1, from.2).expect("a way");
        assert!((yaw - to.2).abs() < 0.001, "{yaw} {}", to.2);
        assert!((pitch - to.3).abs() < 0.001, "{pitch} {}", to.3);
        for (axis, along) in velocity.into_iter().enumerate() {
            assert!(is_near(along, to.0[axis] - from.0[axis]));
            assert!(is_near(along * IN_AIR, to.1[axis]));
        }
    }
}

#[test]
fn circles_have_24_points_and_grow_until_they_turn_round() {
    let mut random = RandomSource::from_world_seed(3);
    let mut flyer = new_flyer();
    flyer.anchor = Some([100, 90, 100]);
    for _ in 0..200 {
        let circle = Circle::new(&mut random);
        flyer.circle = Some(circle);
        assert!((NARROWEST..=WIDEST).contains(&circle.radius));
        assert!((-8.0..=1.0).contains(&circle.height));
        let before = flyer.angle;
        flyer.go_round([0.0; 3]);
        let step = (flyer.angle - before).rem_euclid(360.0);
        assert!((step - 15.0).abs() < 1.0e-9 || (step - 345.0).abs() < 1.0e-9);
        let [x, y, z] = flyer.goal;
        let radius = (x - 100.0).hypot(z - 100.0);
        assert!((radius - circle.radius).abs() < 1.0e-9);
        assert!((y - 90.0 - circle.height).abs() < 1.0e-9);
    }
    let mut circle = Circle {
        radius: 13.5,
        height: 0.0,
        way: 1.0,
    };
    circle.grow();
    assert_eq!((circle.radius, circle.way), (14.5, 1.0));
    circle.grow();
    assert_eq!((circle.radius, circle.way), (NARROWEST, -1.0));
}

#[test]
fn it_dives_bites_and_comes_again_after_three_seconds() {
    let (mut game, dir, mut mob) = with_phantom(15.0);
    assert_eq!(flyer(&mob).anchor, Some([24, GROUND + 21, 24]));
    let players = [(PLAYER, [24.5, FEET, 24.5])];
    let (mut swoops, mut bites) = (Vec::new(), Vec::new());
    for tick in 1..=500 {
        let flown = game.tick_phantom(&mut mob, &players, &Feared::default());
        if flown.swoops.is_some() {
            swoops.push(tick);
            let up = flyer(&mob).anchor.expect("above the player")[1] - GROUND - 1;
            assert!((20..40).contains(&up), "{up}");
        }
        if let Some(hit) = flown.hit {
            assert_eq!(hit, (PLAYER, 2.0));
            bites.push(tick);
        }
    }
    assert_eq!(swoops.first(), Some(&DIVES));
    assert!(
        bites.len() >= 2 && swoops.len() >= 2,
        "{swoops:?} {bites:?}"
    );
    assert_eq!(swoops[1] - bites[0], 72);
    end(game, dir);
}

#[test]
fn a_blow_ends_a_dive() {
    let (mut game, dir, mut mob) = with_phantom(15.0);
    let players = [(PLAYER, [24.5, FEET, 24.5])];
    let wait = |game: &mut Game, mob: &mut Monster, ticks: u32| {
        for _ in 0..ticks {
            game.tick_phantom(mob, &players, &Feared::default());
        }
    };
    wait(&mut game, &mut mob, DIVES + THINKS_EVERY);
    assert!(flyer(&mob).chases);
    mob.protection.take(1.0, &Source::World(Hazard::Spell));
    wait(&mut game, &mut mob, 2 * THINKS_EVERY);
    assert!(!flyer(&mob).chases && mob.hunt.target.is_none());
    end(game, dir);
}

#[test]
fn a_cat_ends_each_dive() {
    let (mut game, dir, mut mob) = with_phantom(15.0);
    game.animal_types.set(AnimalKind::Cat, 1);
    let cat = [24.5, FEET, 26.5];
    game.spawn_animal(AnimalKind::Cat, cat, false, None);
    let players = [(PLAYER, [24.5, FEET, 24.5])];
    let (mut swoops, mut bites) = (0, 0);
    for tick in 0..600 {
        game.tick = tick;
        let cats = game.feared_cats();
        let flown = game.tick_phantom(&mut mob, &players, &cats);
        swoops += u32::from(flown.swoops.is_some());
        bites += u32::from(flown.hit.is_some());
    }
    assert!(swoops >= 3 && bites == 0, "{swoops} {bites}");
    end(game, dir);
}

#[test]
fn it_takes_the_highest_player_near_by() {
    let (mut game, dir, mut mob) = with_phantom(15.0);
    let far = [(PLAYER, [45.5, FEET, 24.5])];
    for _ in 0..LOOKS {
        game.tick_phantom(&mut mob, &far, &Feared::default());
    }
    assert_eq!(mob.hunt.target, None);
    let near = [
        (1, [24.5, FEET, 24.5]),
        (2, [27.5, FEET + 4.0, 27.5]),
        (3, [21.5, FEET + 2.0, 21.5]),
    ];
    for _ in 0..(LOOKS_EVERY + 1) * THINKS_EVERY {
        game.tick_phantom(&mut mob, &near, &Feared::default());
    }
    assert_eq!(mob.hunt.target, Some(2));
    end(game, dir);
}

#[test]
fn it_never_flies_through_the_ground() {
    let (mut game, dir, mut mob) = with_phantom(1.0);
    let mut lowest = f64::INFINITY;
    for _ in 0..600 {
        game.tick_phantom(&mut mob, &[], &Feared::default());
        lowest = lowest.min(mob.position[1]);
    }
    assert!(lowest >= FEET - 1.0e-6, "{lowest}");
    end(game, dir);
}

#[test]
fn size_and_anchor_are_in_its_file() {
    let tags = BTreeMap::from([
        (SIZE.to_owned(), Tag::Int(3)),
        (ANCHOR.to_owned(), Tag::IntArray(vec![1, 80, -2])),
    ]);
    let flyer = Flyer::of(MonsterKind::Phantom, &tags).expect("a phantom");
    let mut written = BTreeMap::new();
    flyer.write(&mut written);
    assert_eq!(written, tags);
    assert!((flyer.times() - 1.45).abs() < 1.0e-9);
    assert_eq!(flyer.damage(Difficulty::Normal), 9.0);

    let odd = BTreeMap::from([
        (SIZE.to_owned(), Tag::Int(-5)),
        (ANCHOR.to_owned(), Tag::IntArray(vec![1])),
    ]);
    let flyer = Flyer::of(MonsterKind::Phantom, &odd).expect("a phantom");
    assert_eq!((flyer.size, flyer.anchor), (0, None));
    let by = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard];
    assert_eq!(by.map(|step| flyer.damage(step)), [2.0, 2.0, 3.0]);
    assert!(Flyer::of(MonsterKind::Zombie, &tags).is_none());
}
