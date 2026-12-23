//! What monsters leave when they die.
//!
//! Why: rare items and experience are the reward of a fight; a trap that kills
//! without a player must not give them.
//! Sources: docs/provenance/animals-and-monsters.md, minecraft.wiki `Drops`.

use super::super::falling::tests::test_game;
use super::super::harm::Hazard;
use super::*;
use crate::loot::LootTables;
use crate::server::items::ItemTable;

const ZOMBIE: &str = r#"{"pools":[
    {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:sand"}]},
    {"rolls":1,"condition":{"type":"minecraft:killed_by_player"},
     "entries":[{"type":"minecraft:item","name":"minecraft:gravel"}]}]}"#;

/// The items and whether there is experience after a zombie died, `wait`
/// ticks after a player's blow if there was one.
fn after_death(wait: Option<u32>) -> (Vec<String>, bool) {
    let (mut game, dir) = test_game(&[(0, 0)]);
    game.difficulty = Difficulty::Easy;
    game.items = ItemTable::from_pairs(&[("minecraft:sand", 64), ("minecraft:gravel", 64)]);
    game.monster_types.zombie = Some(1);
    game.xp_orb_entity_type = Some(2);
    game.loot = Some(LootTables::from_json("minecraft:zombie", ZOMBIE).expect("table"));
    let at = [8.5, 70.0, 8.5];
    let id = game.spawn_monster(MonsterKind::Zombie, at).expect("zombie");
    if let Some(wait) = wait {
        assert!(game.strike_monster(id, 1.0, (99, at), PUNCH, true));
        let mob = game.monsters.get_mut(&id).expect("zombie");
        mob.provoked_ticks -= wait;
        mob.protection = Protection::default();
    }
    let killed = game.hurt_monster(id, 100.0, Source::World(Hazard::Fall));
    assert_eq!(killed, Some(true));
    let mut items: Vec<_> = game
        .drops
        .values()
        .map(|drop| drop.item.stack.item().to_owned())
        .collect();
    items.sort();
    let has_xp = !game.xp_orbs.is_empty();
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
    (items, has_xp)
}

#[test]
fn a_fall_soon_after_a_blow_is_the_players_kill() {
    let both = vec!["minecraft:gravel".to_owned(), "minecraft:sand".to_owned()];
    let plain = vec!["minecraft:sand".to_owned()];
    assert_eq!(after_death(None), (plain.clone(), false));
    assert_eq!(after_death(Some(REMEMBERED_TICKS - 1)), (both, true));
    assert_eq!(after_death(Some(REMEMBERED_TICKS)), (plain, false));
}
