//! Wolves: coats, armor, their bytes and their files.
//!
//! Sources: docs/provenance/wolves.md.

use super::super::pets::{DROP_CHANCES, EQUIPMENT};
use super::*;
use crate::server::game::animals::cats::tests::{FEET, OWNER, end, with_one};
use crate::server::game::animals::packets::animal_metadata_packet;
use crate::server::game::animals::species::VoiceType;
use crate::server::game::harm::Striker;

fn armor(wear: u32) -> ItemStack {
    let mut armor = ItemStack::try_new(ARMOR, 1, 1).expect("armor");
    armor.components_mut().set_damage(Some(wear));
    armor
}

#[test]
fn the_biome_gives_the_coat() {
    let coat = |biome| COATS[usize::from(coat_of(biome))];
    assert_eq!(
        coat("minecraft:old_growth_spruce_taiga"),
        "minecraft:chestnut"
    );
    assert_eq!(coat("minecraft:sparse_jungle"), "minecraft:rusty");
    assert_eq!(coat("minecraft:forest"), "minecraft:woods");
    assert_eq!(coat("minecraft:plains"), "minecraft:pale");
}

#[test]
fn armor_cracks_three_times() {
    let worn = [0, 5, 9, 15, 21, 29, 39, 47, 55, 59];
    let seen = worn.map(|wear| cracks(wear, 64));
    assert_eq!(seen, [0, 1, 1, 1, 2, 2, 2, 3, 3, 3]);
}

#[test]
fn armor_takes_blows_until_it_breaks_but_no_magic() {
    let (mut game, dir, mut pet) = with_one(AnimalKind::Wolf);
    let id = pet.entity_id;
    pet.wolf.as_mut().expect("a wolf").armor = Some(armor(50));
    game.animals.insert(id, pet);
    let bite = Source::Creature(Striker::mob(99, [20.0, FEET, 24.5]));
    let worn = |game: &Game| {
        let wolf = game.animals[&id].wolf.as_ref().expect("a wolf");
        wolf.armor
            .as_ref()
            .and_then(|armor| armor.components().damage())
    };
    assert!(!game.wear_wolf_armor(id, 4.0, &Source::World(Hazard::Magic)));
    if game.items.max_damage(ARMOR).is_some() {
        assert!(game.wear_wolf_armor(id, 3.5, &bite));
        assert_eq!(worn(&game), Some(54));
        assert!(game.wear_wolf_armor(id, 30.0, &bite));
        assert_eq!(worn(&game), None);
        assert_eq!(game.animals[&id].health, 8.0);
    }
    assert!(!game.wear_wolf_armor(id, 1.0, &bite));
    end(game, dir);
}

#[test]
fn a_wolf_looks_as_on_the_official_server() {
    let mut wolf = Animal::new_for_test(AnimalKind::Wolf, 1, [0.0; 3], 0, 0, false);
    wolf.voice_type = VoiceType::Angry;
    wolf.wolf = Some(Wolf {
        coat: 0,
        ..Wolf::default()
    });
    let pet = &mut wolf.wolf.as_mut().expect("a wolf").pet;
    (pet.owner, pet.collar) = (Some(OWNER), 3);
    let mut bytes = vec![0x12, 0x00, 0x04, 0x13, 0x0d, 0x01];
    bytes.extend(OWNER);
    bytes.extend([0x15, 0x01, 0x03, 0x17, 0x19, 0x00, 0x18, 0x1a, 0x00, 0xff]);
    assert_eq!(animal_metadata_packet(&wolf).body[7..], bytes);
}

#[test]
fn files_keep_a_wolf() {
    let mut wolf = Wolf {
        coat: 5,
        armor: Some(armor(12)),
        ..Wolf::default()
    };
    (wolf.pet.owner, wolf.pet.collar, wolf.pet.sits) = (Some(OWNER), 11, true);
    let mut tags = BTreeMap::new();
    wolf.write(&mut tags);
    assert_eq!(tags[ANGRY_UNTIL], Tag::Long(-1));
    // Written twice, its health is there once.
    wolf.write(&mut tags);
    let attributes = tags[ATTRIBUTES].as_list().expect("a list");
    assert_eq!(attributes.len(), 1);
    assert_eq!(attributes[0].get("base"), Some(&Tag::Double(40.0)));
    let read = |tags: &BTreeMap<String, Tag>| Wolf::read(AnimalKind::Wolf, tags, |_| Some(1));
    assert_eq!(read(&tags), Some(wolf.clone()));
    // Armor that is gone leaves nothing behind.
    wolf.armor = None;
    wolf.write(&mut tags);
    assert!(!tags.contains_key(EQUIPMENT) && !tags.contains_key(DROP_CHANCES));
    // What RustMC cannot read stays as it is.
    let odd = Tag::Compound([(BODY.to_owned(), Tag::Int(7))].into());
    tags.insert(EQUIPMENT.to_owned(), odd.clone());
    read(&tags).expect("a wolf").write(&mut tags);
    assert_eq!(tags[EQUIPMENT], odd);
    assert_eq!(read(&BTreeMap::new()).expect("a wolf").coat, PLAIN_COAT);
}
