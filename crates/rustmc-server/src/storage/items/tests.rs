//! Unit tests for `storage::items`. The tags are those the official 26.3
//! server wrote for the same items.
//!
//! Why: an item saved incompletely loses its name or enchantments for good.

use super::*;

fn sizes(item: &str) -> Option<u16> {
    match item {
        "minecraft:stone" => Some(64),
        "minecraft:diamond_sword" | "minecraft:potion" | "minecraft:enchanted_book" => Some(1),
        "minecraft:suspicious_stew" | "minecraft:goat_horn" | "minecraft:iron_chestplate" => {
            Some(1)
        }
        "minecraft:ominous_bottle"
        | "minecraft:filled_map"
        | "minecraft:firework_star"
        | "minecraft:firework_rocket" => Some(64),
        "minecraft:written_book" => Some(16),
        _ => None,
    }
}

fn stack(id: &str, count: i32, components: &[(&str, Tag)]) -> Tag {
    let mut pairs = vec![("id", string(id)), ("count", Tag::Int(count))];
    if !components.is_empty() {
        pairs.push(("components", compound(components)));
    }
    compound(&pairs)
}

#[test]
fn stacks_keep_every_component_the_official_server_wrote() {
    let sword = stack(
        "minecraft:diamond_sword",
        1,
        &[
            (
                ENCHANTMENTS,
                compound(&[
                    ("minecraft:sharpness", Tag::Int(3)),
                    ("minecraft:unbreaking", Tag::Int(1)),
                ]),
            ),
            (DAMAGE, Tag::Int(5)),
            (CUSTOM_NAME, string("Blade")),
            (REPAIR_COST, Tag::Int(3)),
        ],
    );
    let read = read_stack(&sword, sizes).expect("sword");
    assert_eq!(read.components().damage(), Some(5));
    assert_eq!(read.components().custom_name(), Some("Blade"));
    assert_eq!(
        read.components().enchantments().get("minecraft:sharpness"),
        Some(&3)
    );
    assert_eq!(stack_tag(&read), sword);

    let others = [
        stack("minecraft:stone", 64, &[]),
        stack(
            "minecraft:potion",
            1,
            &[(
                POTION_CONTENTS,
                compound(&[("potion", string("minecraft:swiftness"))]),
            )],
        ),
        stack(
            "minecraft:enchanted_book",
            1,
            &[(
                STORED_ENCHANTMENTS,
                compound(&[("minecraft:mending", Tag::Int(1))]),
            )],
        ),
        stack(
            "minecraft:suspicious_stew",
            1,
            &[(
                STEW_EFFECTS,
                Tag::List(vec![compound(&[
                    ("id", string("minecraft:speed")),
                    ("duration", Tag::Int(120)),
                ])]),
            )],
        ),
        stack(
            "minecraft:goat_horn",
            1,
            &[(INSTRUMENT, string("minecraft:seek_goat_horn"))],
        ),
        stack(
            "minecraft:iron_chestplate",
            1,
            &[(
                TRIM,
                compound(&[
                    ("pattern", string("minecraft:coast")),
                    ("material", string("minecraft:gold")),
                ]),
            )],
        ),
        stack(
            "minecraft:ominous_bottle",
            2,
            &[(OMINOUS_AMPLIFIER, Tag::Int(2))],
        ),
        stack(
            "minecraft:iron_chestplate",
            1,
            &[(DYED_COLOR, Tag::Int(255))],
        ),
        stack(
            "minecraft:stone",
            1,
            &[(ITEM_NAME, compound(&[("translate", string("block.x"))]))],
        ),
    ];
    for tag in others {
        let read = read_stack(&tag, sizes).expect("readable");
        assert_eq!(stack_tag(&read), tag);
    }
}

#[test]
fn what_cannot_be_kept_exactly_is_not_read() {
    let unread = [
        stack("minecraft:no_such_item", 1, &[]),
        stack("minecraft:stone", 0, &[]),
        stack("minecraft:stone", 65, &[]),
        stack(
            "minecraft:stone",
            1,
            &[("minecraft:lore", Tag::List(vec![]))],
        ),
        stack("minecraft:stone", 1, &[(DAMAGE, Tag::Int(-1))]),
        stack(
            "minecraft:potion",
            1,
            &[(
                POTION_CONTENTS,
                compound(&[
                    ("potion", string("minecraft:swiftness")),
                    ("custom_color", Tag::Int(255)),
                ]),
            )],
        ),
        stack(
            "minecraft:stone",
            1,
            &[(
                CUSTOM_NAME,
                compound(&[("text", string("a")), ("color", string("red"))]),
            )],
        ),
        compound(&[("count", Tag::Int(1))]),
    ];
    for tag in unread {
        assert_eq!(read_stack(&tag, sizes), Err(Unread), "{tag:?}");
    }
}

/// A stored stack of one, with one component.
fn with(id: &str, component: &str, tag: Tag) -> Tag {
    stack(id, 1, &[(component, tag)])
}

#[test]
fn maps_fireworks_and_signed_books_come_back_as_they_were() {
    let ints = |values: &[i32]| Tag::List(values.iter().copied().map(Tag::Int).collect());
    let plain = compound(&[
        ("shape", string("small_ball")),
        ("colors", ints(&[11_743_532])),
    ]);
    let full = compound(&[
        ("shape", string("star")),
        ("colors", ints(&[11_743_532, 2_437_522])),
        ("fade_colors", ints(&[1_973_019])),
        ("has_trail", Tag::Byte(1)),
        ("has_twinkle", Tag::Byte(1)),
    ]);
    let rocket = compound(&[
        ("flight_duration", Tag::Byte(3)),
        ("explosions", Tag::List(vec![plain.clone(), full.clone()])),
    ]);
    let stone = compound(&[("translate", string("block.minecraft.stone"))]);
    let book = compound(&[
        (
            "title",
            compound(&[("raw", string("A")), ("filtered", string("C"))]),
        ),
        ("author", string("B")),
        ("generation", Tag::Int(2)),
        ("resolved", Tag::Byte(1)),
        (
            "pages",
            Tag::List(vec![
                compound(&[("raw", string("x")), ("filtered", string("y"))]),
                compound(&[("raw", stone)]),
            ]),
        ),
    ]);
    let short = compound(&[
        ("title", compound(&[("raw", string("E"))])),
        ("author", string("B")),
    ]);
    for tag in [
        with("minecraft:filled_map", MAP_ID, Tag::Int(0)),
        with("minecraft:firework_star", FIREWORK_EXPLOSION, plain),
        with("minecraft:firework_star", FIREWORK_EXPLOSION, full),
        with("minecraft:firework_rocket", FIREWORKS, rocket),
        with("minecraft:firework_rocket", FIREWORKS, compound(&[])),
        // 200 as a byte with a sign.
        with(
            "minecraft:firework_rocket",
            FIREWORKS,
            compound(&[("flight_duration", Tag::Byte(-56))]),
        ),
        with("minecraft:written_book", WRITTEN_BOOK, book),
        with("minecraft:written_book", WRITTEN_BOOK, short),
    ] {
        let read = read_stack(&tag, sizes).unwrap_or_else(|_| panic!("unread: {tag:?}"));
        assert_eq!(stack_tag(&read), tag);
    }
}

#[test]
fn fireworks_and_books_that_would_lose_something_are_not_read() {
    let red = compound(&[("text", string("a")), ("color", string("red"))]);
    let book = |pages: Vec<Tag>, generation: i32| {
        compound(&[
            ("title", compound(&[("raw", string("A"))])),
            ("author", string("B")),
            ("generation", Tag::Int(generation)),
            ("pages", Tag::List(pages)),
        ])
    };
    for (id, component, tag) in [
        (
            "minecraft:written_book",
            WRITTEN_BOOK,
            book(vec![compound(&[("raw", red)])], 0),
        ),
        ("minecraft:written_book", WRITTEN_BOOK, book(vec![], 4)),
        (
            "minecraft:firework_star",
            FIREWORK_EXPLOSION,
            compound(&[("shape", string("cube"))]),
        ),
        (
            "minecraft:firework_star",
            FIREWORK_EXPLOSION,
            compound(&[("shape", string("star")), ("sound", string("bang"))]),
        ),
        (
            "minecraft:firework_rocket",
            FIREWORKS,
            compound(&[("flight_duration", Tag::Int(256))]),
        ),
    ] {
        let tag = with(id, component, tag);
        assert_eq!(read_stack(&tag, sizes), Err(Unread), "{tag:?}");
    }
}
