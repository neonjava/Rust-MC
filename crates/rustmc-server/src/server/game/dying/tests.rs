//! Which message a death gets.
//!
//! Sources: docs/provenance/deaths.md.

use super::*;

const ZOMBIE: Who = Who::Mob(Beast {
    kind: "minecraft:zombie",
    uuid: [7; 16],
});

fn player(weapon: Option<ItemStack>) -> Who {
    Who::Player {
        name: "W".to_owned(),
        uuid: [1; 16],
        weapon,
    }
}

/// The key of the message after these wounds, the last of which killed. Each comes with the
/// tick and, for a fall, with how deep it was.
fn key(wounds: &[(u64, Cause, f64)], climbed: Option<&str>) -> (String, bool) {
    let mut fight = Fight::default();
    for (now, cause, fell) in wounds {
        if fight.is_over(*now) {
            fight.end(*now);
        }
        let by = match cause {
            Cause::World(_) => None,
            Cause::By(_, who) => Some(who.clone()),
        };
        fight.fell = *fell;
        fight.climbed = climbed.map(Climbed::on);
        fight.hurt(*now, by, *cause == Cause::World(Hazard::Fall));
    }
    let (now, cause, _) = wounds.last().expect("a wound");
    let (key, who) = fight.message(cause, *now);
    (key, who.is_some())
}

#[test]
fn deaths_are_told_as_on_the_official_server() {
    let world = |now, hazard| (now, Cause::World(hazard), 0.0);
    let fall = |now, distance| (now, Cause::World(Hazard::Fall), distance);
    let blow = |now, who| (now, Cause::By(How::Blow, who), 0.0);
    let struck = blow(0, player(None));
    let alone = |key: &str| (key.to_owned(), false);
    let named = |key: &str| (key.to_owned(), true);
    let cactus = Hazard::Cactus;
    for (wounds, expected) in [
        (vec![world(0, cactus)], alone("death.attack.cactus")),
        (
            vec![world(0, Hazard::Campfire)],
            alone("death.attack.inFire"),
        ),
        (vec![blow(0, ZOMBIE)], named("death.attack.mob")),
        (vec![struck.clone()], named("death.attack.player")),
        (
            vec![struck.clone(), world(95, cactus)],
            named("death.attack.cactus.player"),
        ),
        (
            vec![struck.clone(), world(105, cactus)],
            alone("death.attack.cactus"),
        ),
        (vec![fall(0, 40.0)], alone("death.fell.accident.generic")),
        (
            vec![struck.clone(), fall(40, 40.0)],
            named("death.fell.assist"),
        ),
        (
            vec![world(0, cactus), fall(40, 40.0)],
            alone("death.fell.killer"),
        ),
        (
            vec![struck, world(12, cactus), fall(50, 40.0)],
            alone("death.fell.killer"),
        ),
        (
            vec![world(0, cactus), fall(170, 40.0)],
            alone("death.fell.accident.generic"),
        ),
        (
            vec![world(0, cactus), fall(20, 4.95)],
            alone("death.attack.fall"),
        ),
        (
            vec![fall(0, 22.0), fall(20, 4.6)],
            alone("death.fell.accident.generic"),
        ),
    ] {
        assert_eq!(key(&wounds, None), expected, "{wounds:?}");
    }
    for (block, end) in [
        ("minecraft:ladder", "ladder"),
        ("minecraft:vine", "vines"),
        ("minecraft:cave_vines", "other_climbable"),
    ] {
        let expected = alone(&format!("death.fell.accident.{end}"));
        assert_eq!(key(&[fall(0, 40.0)], Some(block)), expected);
    }
}

#[test]
fn a_fight_is_over_when_nobody_was_hurt_for_a_while() {
    let mut fight = Fight::default();
    assert!(fight.hurt(5, Some(ZOMBIE), false));
    assert!(!fight.hurt(8, Some(ZOMBIE), false));
    assert!(!fight.is_over(308));
    assert!(fight.is_over(309));
    assert_eq!(fight.end(320), Some(315));
    // Wounds by the world are no fight.
    assert!(!fight.hurt(400, None, false));
    assert!(fight.is_over(501));
    assert_eq!(fight.end(501), None);
}

#[test]
fn names_can_be_pointed_at() {
    let tag = ZOMBIE.tag();
    let key = "entity.minecraft.zombie";
    assert_eq!(tag.get("translate").and_then(Tag::as_str), Some(key));
    let shown = tag.get("hover_event").expect("what it shows");
    let kind = shown.get("id").and_then(Tag::as_str);
    assert_eq!(kind, Some("minecraft:zombie"));
    let uuid = Tag::IntArray(vec![0x0707_0707; 4]);
    assert_eq!(shown.get("uuid"), Some(&uuid));

    let name = player(None).tag();
    let click = name.get("click_event").expect("a click");
    let command = click.get("command").and_then(Tag::as_str);
    assert_eq!(command, Some("/tell W "));
}

#[test]
fn a_falling_block_is_named_with_the_block_in_it() {
    let anvil = Who::Block {
        name: "minecraft:anvil".to_owned(),
        uuid: [7; 16],
    };
    let cause = Cause::By(How::Anvil, anvil.clone());
    assert_eq!(Fight::default().message(&cause, 0).0, "death.attack.anvil");
    let tag = anvil.tag();
    let key = tag.get("translate").and_then(Tag::as_str);
    assert_eq!(key, Some("entity.minecraft.falling_block_type"));
    let Some(Tag::List(with)) = tag.get("with") else {
        panic!("no block in {tag:?}");
    };
    let block = with[0].get("translate").and_then(Tag::as_str);
    assert_eq!(block, Some("block.minecraft.anvil"));
}

#[test]
fn only_weapons_with_a_name_are_told() {
    let sword = ItemStack::try_new("minecraft:iron_sword", 1, 1).expect("sword");
    let components = crate::item::ItemComponents::new().with_custom_name("Bob");
    let named = sword.with_components(components).expect("a named sword");
    let weapon = player(Some(named)).weapon().expect("a name");
    let shown = weapon.get("hover_event").expect("what it shows");
    let id = shown.get("id").and_then(Tag::as_str);
    assert_eq!(id, Some("minecraft:iron_sword"));
    assert_eq!(shown.get("count"), None);
    assert!(shown.get("components").is_some());

    // Not all of a weapon that shows too much, and no endless name.
    let story = "x".repeat(MOST_SHOWN);
    let long = |name: &str, item: &str| {
        let components = crate::item::ItemComponents::new();
        let components = components.with_custom_name(name).with_item_name(item);
        let sword = ItemStack::try_new("minecraft:iron_sword", 1, 1).expect("sword");
        player(Some(sword.with_components(components).expect("a sword"))).weapon()
    };
    let weapon = long("Bob", &story).expect("a name");
    let shown = weapon.get("hover_event").expect("what it shows");
    assert_eq!(shown.get("components"), None);
    assert_eq!(long(&story, "a"), None);
    assert_eq!(player(None).weapon(), None);
}

#[test]
fn the_last_death_and_the_last_mode_are_read_from_the_file() {
    let place = |dimension: &str| {
        compound(&[
            ("dimension", text(dimension)),
            ("pos", Tag::IntArray(vec![1, 64, -3])),
        ])
    };
    let file = |death| BTreeMap::from([(LAST_DEATH.to_owned(), death)]);
    assert_eq!(last_death(&file(place(OVERWORLD))), Some([1, 64, -3]));
    assert_eq!(last_death(&file(place("minecraft:the_nether"))), None);
    assert_eq!(last_death(&file(Tag::Int(3))), None);
    let mode = |id| BTreeMap::from([(LAST_MODE.to_owned(), Tag::Int(id))]);
    assert_eq!(previous_mode(&mode(1)), Some(GameMode::Creative));
    assert_eq!(previous_mode(&mode(9)), None);
}

#[test]
fn wounds_by_somebody_cost_food_but_not_by_their_potions() {
    let cost = |cause: Cause| cause.exhaustion();
    for how in [How::Blow, How::Arrow, How::Explosion] {
        assert!((cost(Cause::By(how, ZOMBIE)) - 0.1).abs() < f32::EPSILON);
    }
    for free in [
        Cause::By(How::Spell, ZOMBIE),
        Cause::World(Hazard::Fall),
        Cause::World(Hazard::Drown),
    ] {
        assert!(cost(free).abs() < f32::EPSILON);
    }
    assert!(cost(Cause::World(Hazard::Lava)) > 0.0);
}

#[test]
fn what_is_held_falls_only_when_the_body_goes() {
    use crate::server::game::falling::tests::{add_player, test_game};
    const DEAD: ConnectionId = 1;
    let (mut game, dir) = test_game(&[(0, 0)]);
    let _told = add_player(&mut game, DEAD, [8.5, 70.0, 8.5]);
    let stack = |item| ItemStack::try_new(item, 1, 64).expect("stack");
    let player = game.players.get_mut(&DEAD).expect("player");
    let placed = player.inventory.set_slot(0, Some(stack("minecraft:stone")));
    placed.expect("slot");
    player.held.cursor = Some(stack("minecraft:dirt"));
    player.held.grid[0] = Some(stack("minecraft:oak_log"));
    let chest_height = player.eyes()[1] - 0.3;
    game.damage(DEAD, 100.0, Cause::World(Hazard::Lava));
    let fallen = |game: &Game| {
        let mut names: Vec<_> = game
            .drops
            .values()
            .map(|drop| drop.item.stack.item())
            .collect();
        names.sort_unstable();
        names.join(" ")
    };
    assert_eq!(fallen(&game), "minecraft:stone");
    let drop = game.drops.values().next().expect("the stone");
    assert_eq!(drop.item.position, [8.5, chest_height, 8.5]);
    let [x, up, z] = drop.item.velocity;
    assert!(x.hypot(z) <= 0.5 && up == 0.2, "flies {x} {up} {z}");
    game.tick += 20;
    game.bury_players();
    assert_eq!(
        fallen(&game),
        "minecraft:dirt minecraft:oak_log minecraft:stone"
    );
    assert!(game.players[&DEAD].held.cursor.is_none());
    let dead = &game.players[&DEAD];
    assert!(dead.is_gone() && dead.seen.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}
