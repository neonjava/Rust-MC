//! Wolves: the pack, fights for the owner, prey, and monsters that bite back.
//!
//! Sources: docs/provenance/wolves.md.

use super::*;
use crate::server::game::animals::cats::tests::{FEET, OWNER, end, person, with_one};
use crate::server::game::harm::Striker;
use crate::server::game::mobs::Mind;
use crate::server::game::monsters::MonsterTypeIds;
use crate::server::game::paths::{Aim, Route};

/// A game with wolves at these `places`, all of `owner`.
fn pack(places: &[f64], owner: Option<[u8; 16]>) -> (Game, std::path::PathBuf, Vec<i32>) {
    let (mut game, dir, _) = with_one(AnimalKind::Wolf);
    let spawned = places.iter().map(|x| {
        let id = game.spawn_animal(AnimalKind::Wolf, [*x, FEET, 24.5], false, None);
        let id = id.expect("a wolf");
        wolf(&mut game, id).pet.owner = owner;
        id
    });
    let ids = spawned.collect();
    (game, dir, ids)
}

fn wolf(game: &mut Game, id: i32) -> &mut Wolf {
    let animal = game.animals.get_mut(&id).expect("an animal");
    animal.wolf.as_mut().expect("a wolf")
}

fn monster(game: &mut Game, kind: MonsterKind, x: f64) -> i32 {
    game.monster_types = MonsterTypeIds::all_for_test();
    let id = game.spawn_monster(kind, [x, FEET, 24.5]);
    id.expect("a monster")
}

#[test]
fn a_blow_brings_the_pack() {
    let (mut game, dir, ids) = pack(&[24.5, 32.5, 39.5, 43.5], None);
    let zombie = monster(&mut game, MonsterKind::Zombie, 23.0);
    game.note_blow(zombie, ids[0]);
    game.hear_blows();
    let foes: Vec<_> = ids.iter().map(|id| wolf(&mut game, *id).foe).collect();
    let foe = Some(Foe::Monster(zombie));
    assert_eq!(foes, [foe, foe, foe, None]);
    end(game, dir);
}

#[test]
fn a_pet_that_sits_leaves_the_fight_to_others() {
    let (mut game, dir, ids) = pack(&[24.5, 26.5], Some(OWNER));
    wolf(&mut game, ids[1]).pet.sits = true;
    let zombie = monster(&mut game, MonsterKind::Zombie, 23.0);
    game.note_blow(zombie, ids[0]);
    game.hear_blows();
    assert!(wolf(&mut game, ids[0]).foe.is_some());
    assert_eq!(wolf(&mut game, ids[1]).foe, None);
    // One that is struck itself gets up.
    game.note_blow(zombie, ids[1]);
    game.hear_blows();
    assert!(wolf(&mut game, ids[1]).foe.is_some() && !wolf(&mut game, ids[1]).pet.sits);
    end(game, dir);
}

#[test]
fn wolves_spare_creepers_and_the_pets_of_their_owner() {
    let (mut game, dir, ids) = pack(&[24.5, 26.5], Some(OWNER));
    let creeper = monster(&mut game, MonsterKind::Creeper, 23.0);
    let zombie = monster(&mut game, MonsterKind::Zombie, 22.0);
    let is_enemy = |foe| game.is_enemy(Some(OWNER), foe);
    assert!(!is_enemy(Foe::Monster(creeper)) && is_enemy(Foe::Monster(zombie)));
    assert!(!is_enemy(Foe::Animal(ids[1])));
    assert!(game.is_enemy(Some([1; 16]), Foe::Animal(ids[1])));
    end(game, dir);
}

#[test]
fn a_wolf_bites_and_the_zombie_turns_on_it() {
    let (mut game, dir, ids) = pack(&[24.5], None);
    let zombie = monster(&mut game, MonsterKind::Zombie, 25.5);
    let mut animal = game.animals.remove(&ids[0]).expect("a wolf");
    animal.on_ground = true;
    animal.wolf.as_mut().expect("a wolf").foe = Some(Foe::Monster(zombie));
    let health = game.monsters[&zombie].health;
    for _ in 0..BITES_EVERY {
        assert!(game.wolf_errand(&mut animal, &[]).is_some());
    }
    let left = game.monsters[&zombie].health;
    assert!(left < health && left > health - 2.0 * DAMAGE, "{left}");
    game.animals.insert(ids[0], animal);
    let mut mob = game.monsters.remove(&zombie).expect("a zombie");
    let prey = game.biter_of(&mut mob).expect("the wolf");
    assert_eq!(prey.id, Foe::Animal(ids[0]));
    // It forgets a wolf that is gone.
    game.animals.remove(&ids[0]);
    assert_eq!(game.biter_of(&mut mob), None);
    end(game, dir);
}

#[test]
fn a_struck_wolf_turns_back_after_a_moment() {
    let (mut game, dir, ids) = pack(&[24.5], None);
    let zombie = monster(&mut game, MonsterKind::Zombie, 36.5);
    game.strike_animal(
        ids[0],
        1.0,
        Striker::mob(zombie, [25.5, FEET, 24.5]),
        0.4,
        false,
    );
    let mut animal = game.animals.remove(&ids[0]).expect("a wolf");
    animal.on_ground = true;
    animal.wolf.as_mut().expect("a wolf").foe = Some(Foe::Monster(zombie));
    let mut ticks = 0..;
    let waited = ticks.find(|_| {
        let (goal, watches, _) = game.wolf_errand(&mut animal, &[]).expect("a fight").parts();
        assert_eq!(goal.is_some(), watches.is_some(), "it does not look back");
        goal.is_some()
    });
    assert!(TURNS_AFTER.contains(&waited.expect("it turns back")));
    // One that leapt before that goes on when it lands.
    (animal.halts, animal.mind.lands) = (TURNS_AFTER[0], true);
    let errand = game.wolf_errand(&mut animal, &[]).expect("a fight");
    assert!(errand.parts().0.is_some() && animal.halts == 0);
    end(game, dir);
}

#[test]
fn a_wolf_that_leapt_to_its_foe_looks_again_whether_it_can_come_nearer() {
    let (mut game, dir, ids) = pack(&[24.5], None);
    let zombie = monster(&mut game, MonsterKind::Zombie, 24.9);
    let mut animal = game.animals.remove(&ids[0]).expect("a wolf");
    animal.on_ground = true;
    animal.wolf.as_mut().expect("a wolf").foe = Some(Foe::Monster(zombie));
    // It is in the block of its foe, so its way is no way.
    let who = animal.traveller(0.2, Aim::WHOLE_WAY);
    let feet = game.monsters[&zombie].position;
    game.step_towards(&mut animal.route, &who, feet);
    assert!(animal.route.as_ref().is_some_and(Route::leads_nowhere));
    assert!(game.wolf_errand(&mut animal, &[]).is_some());
    assert!(animal.route.is_none() && animal.halts == STEPS_UP_AFTER);
    end(game, dir);
}

#[test]
fn a_wolf_that_waits_at_its_foe_does_not_leap() {
    let (mut game, dir, ids) = pack(&[24.5], None);
    let zombie = monster(&mut game, MonsterKind::Zombie, 27.5);
    let mut animal = game.animals.remove(&ids[0]).expect("a wolf");
    animal.on_ground = true;
    let body = game.body_of(Foe::Monster(zombie)).expect("a body");
    let mut leaps = |goes_on: bool| {
        let who = (Foe::Monster(zombie), body, 0.0);
        animal.mind.leaps = false;
        (0..200).any(|_| {
            game.fight(&mut 0, &mut animal, who, (None, goes_on));
            animal.mind.leaps
        })
    };
    assert!(!leaps(false) && leaps(true));
    end(game, dir);
}

#[test]
fn a_mob_that_landed_bites_before_it_walks() {
    let mut mind = Mind {
        leaps: true,
        ..Mind::default()
    };
    mind.has_stepped(false);
    assert!(!mind.steers() && mind.leaps);
    mind.has_stepped(true);
    assert!(!mind.steers() && !mind.leaps);
    mind.has_stepped(true);
    assert!(mind.steers());
}

#[test]
fn a_wolf_does_not_bite_in_a_leap() {
    let (mut game, dir, ids) = pack(&[24.5], None);
    let zombie = monster(&mut game, MonsterKind::Zombie, 25.5);
    let mut animal = game.animals.remove(&ids[0]).expect("a wolf");
    animal.wolf.as_mut().expect("a wolf").foe = Some(Foe::Monster(zombie));
    animal.mind.leaps = true;
    let health = game.monsters[&zombie].health;
    for _ in 0..BITES_EVERY {
        assert!(game.wolf_errand(&mut animal, &[]).is_some());
    }
    assert_eq!(game.monsters[&zombie].health, health);
    animal.mind.leaps = false;
    game.wolf_errand(&mut animal, &[]);
    assert!(game.monsters[&zombie].health < health);
    end(game, dir);
}

#[test]
fn tame_wolves_leave_sheep_alone() {
    let (mut game, dir, ids) = pack(&[24.5], None);
    let sheep = game.spawn_animal(AnimalKind::Sheep, [28.5, FEET, 24.5], false, None);
    let animal = game.animals.remove(&ids[0]).expect("a wolf");
    let mut found = |wolf: &Wolf| (0..200).find_map(|_| game.look_for_game(wolf, &animal));
    let mut hunter = animal.wolf.clone().expect("a wolf");
    assert_eq!(found(&hunter), sheep.map(Foe::Animal));
    hunter.pet.owner = Some(OWNER);
    assert_eq!(found(&hunter), None);
    end(game, dir);
}

#[test]
fn a_wolf_begs_for_treats_and_stops() {
    let (mut game, dir, ids) = pack(&[24.5], None);
    let mut animal = game.animals.remove(&ids[0]).expect("a wolf");
    let mut holder = person(27.5, false);
    holder.has_treat = true;
    let people = [holder.clone()];
    let begs = (0..=NOTICES).position(|_| {
        game.wolf_errand(&mut animal, &people);
        animal.wolf.as_ref().is_some_and(|wolf| wolf.begs)
    });
    assert!(begs.is_some());
    holder.has_treat = false;
    game.wolf_errand(&mut animal, &[holder]);
    assert!(!animal.wolf.as_ref().expect("a wolf").begs);
    end(game, dir);
}

#[test]
fn bites_hurt_players_by_difficulty() {
    let all = [
        Difficulty::Peaceful,
        Difficulty::Easy,
        Difficulty::Normal,
        Difficulty::Hard,
    ];
    let of = |damage| all.map(|difficulty| bite(damage, difficulty));
    assert_eq!(of(DAMAGE), [0.0, 3.0, 4.0, 6.0]);
    // One of a fox is no worse where it is easy.
    assert_eq!(of(2.0), [0.0, 2.0, 2.0, 3.0]);
}
