//! Tests of attributes.
//!
//! Why: one wrong number here changes every blow, step and block of a player.
//! Done: the three ways a modifier counts, limits, captured packets, saving.

use super::super::harm::freeze::slow_down;
use super::super::hunger::speed_up;
use super::*;

fn modifier(id: &'static str, amount: f64, operation: Operation) -> Modifier {
    Modifier {
        id: Cow::Borrowed(id),
        amount,
        operation,
        passing: false,
    }
}

/// The bytes of a captured packet.
fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).expect("hex"))
        .collect()
}

#[test]
fn modifiers_count_in_three_ways() {
    let mut all = Attributes::default();
    all.set(Attribute::AttackDamage, modifier("a", 3.0, Operation::Add));
    all.set(
        Attribute::AttackDamage,
        modifier("b", 0.5, Operation::AddShare),
    );
    all.set(
        Attribute::AttackDamage,
        modifier("c", 0.5, Operation::AddShare),
    );
    all.set(
        Attribute::AttackDamage,
        modifier("d", 1.0, Operation::Multiply),
    );
    // (1 + 3) * (1 + 0.5 + 0.5) * (1 + 1)
    assert_eq!(all.value(Attribute::AttackDamage), 16.0);
    assert!(all.remove(Attribute::AttackDamage, "a"));
    assert!(!all.remove(Attribute::AttackDamage, "a"));
    assert_eq!(all.value(Attribute::AttackDamage), 4.0);
}

#[test]
fn blows_reach_six_blocks_and_eight_in_creative() {
    let mut all = Attributes::default();
    assert_eq!(all.creature_reach(), 6.0);
    let range = Attribute::EntityInteractionRange;
    all.set_while(true, range, "a", CREATIVE_ENTITY_RANGE, Operation::Add);
    assert_eq!(all.creature_reach(), 8.0);
}

#[test]
fn values_stay_within_their_limits() {
    let mut all = Attributes::default();
    all.set(Attribute::Armor, modifier("a", 1.0e300, Operation::Add));
    assert_eq!(all.value(Attribute::Armor), 30.0);
    all.set(
        Attribute::Armor,
        modifier("b", 1.0e300, Operation::Multiply),
    );
    all.set(Attribute::Armor, modifier("c", -1.0, Operation::Multiply));
    let value = all.value(Attribute::Armor);
    assert!((0.0..=30.0).contains(&value), "{value}");
    all.set_base(Attribute::MaxHealth, Some(-5.0));
    assert_eq!(all.value(Attribute::MaxHealth), 1.0);
    all.set_base(Attribute::MaxHealth, Some(f64::NAN));
    assert_eq!(all.value(Attribute::MaxHealth), 20.0);
    for number in 0..1000 {
        let modifier = Modifier {
            id: number.to_string().into(),
            ..modifier("", 1.0, Operation::Add)
        };
        all.set(Attribute::Luck, modifier);
    }
    assert_eq!(all.value(Attribute::Luck), MOST_MODIFIERS as f64);
}

#[test]
fn speed_packets_equal_captured_ones() {
    let packet = |frozen, sprinting| {
        let mut all = Attributes::default();
        // A change and back again, so that a player without modifiers is told.
        slow_down(&mut all, 1);
        slow_down(&mut all, 0);
        speed_up(&mut all, sprinting);
        slow_down(&mut all, frozen);
        all.changes(1, |_| Some(26)).expect("a change").body
    };
    let snow = "156d696e6563726166743a706f776465725f736e6f77";
    let start = "01011a3fb99999a0000000";
    // Official 26.3: the first ticks, and the packet after thawing.
    for (frozen, amount) in [
        (1, "bf3767dce0000000"),
        (2, "bf4767dce0000000"),
        (3, "bf518de5c0000000"),
        (4, "bf5767dce0000000"),
        (140, "bfa99999a0000000"),
    ] {
        let captured = format!("{start}01{snow}{amount}00");
        assert_eq!(packet(frozen, false), hex(&captured), "{frozen}");
    }
    assert_eq!(packet(0, false), hex(&format!("{start}00")));
    let sprint = "136d696e6563726166743a737072696e74696e673fd333334000000002";
    let captured = format!("{start}02{sprint}{snow}bf518de5c000000000");
    assert_eq!(packet(3, true), hex(&captured), "sprinting in the snow");
}

#[test]
fn only_changes_are_sent_and_the_damage_of_blows_never() {
    let mut all = Attributes::default();
    assert!(all.changes(1, |_| Some(5)).is_none());
    all.set(Attribute::AttackDamage, modifier("a", 6.0, Operation::Add));
    assert!(all.changes(1, |_| Some(5)).is_none());
    all.set(Attribute::Armor, modifier("a", 2.0, Operation::Add));
    assert!(all.changes(1, |_| Some(5)).is_some());
    all.set(Attribute::Armor, modifier("a", 2.0, Operation::Add));
    assert!(all.changes(1, |_| Some(5)).is_none());
    assert!(all.whole(1, |_| Some(5)).is_some(), "for a new viewer");
}

#[test]
fn files_keep_what_was_set_and_not_what_comes_back_by_itself() {
    let unknown = compound([("id", Tag::String("minecraft:gravity".into()))]);
    let effect = compound([
        ("id", Tag::String("minecraft:effect.speed".into())),
        ("amount", Tag::Double(0.2)),
        ("operation", Tag::String("add_multiplied_total".into())),
    ]);
    let own = compound([
        ("id", Tag::String("map:boots".into())),
        ("amount", Tag::Double(0.05)),
        ("operation", Tag::String("add_value".into())),
    ]);
    let speed = compound([
        ("id", Tag::String("minecraft:movement_speed".into())),
        ("base", Tag::Double(0.2)),
        ("modifiers", Tag::List(vec![effect, own.clone()])),
    ]);
    let mut tags = BTreeMap::from([(
        ATTRIBUTES_TAG.to_owned(),
        Tag::List(vec![unknown.clone(), speed]),
    )]);
    let mut all = Attributes::restored(&tags);
    // The base speed is set back, as the official server does on joining.
    let base = Attribute::MovementSpeed.facts().base;
    assert_eq!(all.value(Attribute::MovementSpeed), base + 0.05);
    speed_up(&mut all, true);
    all.write(&mut tags);
    let saved = compound([
        ("id", Tag::String("minecraft:movement_speed".into())),
        ("base", Tag::Double(base)),
        ("modifiers", Tag::List(vec![own])),
    ]);
    assert_eq!(tags[ATTRIBUTES_TAG], Tag::List(vec![unknown, saved]));
}

#[test]
fn death_takes_modifiers_and_leaves_what_was_set() {
    let mut all = Attributes::default();
    all.set_base(Attribute::MaxHealth, Some(30.0));
    all.set(Attribute::MaxHealth, modifier("a", 4.0, Operation::Add));
    assert!(all.changes(1, |_| Some(5)).is_some());
    all.after_death();
    assert_eq!(all.value(Attribute::MaxHealth), 30.0);
    assert!(all.changes(1, |_| Some(5)).is_some(), "told again");
}
