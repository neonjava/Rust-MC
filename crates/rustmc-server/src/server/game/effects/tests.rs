//! Tests of effects.
//!
//! Why: stacked and running effects are easy to get wrong by one tick, and a
//! saved one that comes back wrong stays with its player.
//! Done: stacking, running down and acting against the official server's
//! recorded ticks, packets, particles, saving.
//! Sources: docs/provenance/effects.md.

use super::*;

const SECOND: u32 = 20;

fn effect(seconds: u32, strength: u8) -> Effect {
    Effect {
        strength,
        left: Some(seconds * SECOND),
        look: Look::FULL,
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The strengths and times of all speed effects, the one that counts first.
fn chain(effects: &Effects) -> Vec<(u8, Option<u32>)> {
    effects.active[0]
        .chain
        .iter()
        .map(|effect| (effect.strength, effect.left))
        .collect()
}

#[test]
fn a_second_effect_of_a_kind_does_what_the_official_server_does() {
    let endless = Effect {
        left: None,
        ..effect(0, 0)
    };
    let (long, short) = (effect(60, 0), effect(30, 1));
    for (first, second, changed, left) in [
        (long, short, true, vec![(1, Some(600)), (0, Some(1200))]),
        (short, long, false, vec![(1, Some(600)), (0, Some(1200))]),
        (effect(30, 0), long, true, vec![(0, Some(1200))]),
        (long, effect(30, 0), false, vec![(0, Some(1200))]),
        (effect(60, 1), effect(30, 0), false, vec![(1, Some(1200))]),
        (long, endless, true, vec![(0, None)]),
        (endless, long, false, vec![(0, None)]),
    ] {
        let mut all = Effects::default();
        assert!(all.add(EffectKind::Speed, first));
        assert_eq!(
            all.add(EffectKind::Speed, second),
            changed,
            "{first:?} {second:?}"
        );
        assert_eq!(chain(&all), left);
    }
}

#[test]
fn the_same_effect_again_only_changes_how_it_looks() {
    let mut all = Effects::default();
    all.add(EffectKind::Speed, effect(60, 0));
    let hidden = Effect {
        look: Look::HIDDEN,
        ..effect(30, 0)
    };
    assert!(all.add(EffectKind::Speed, hidden));
    let now = all.get(EffectKind::Speed).expect("speed");
    assert_eq!((now.left, now.look), (Some(1200), Look::HIDDEN));
}

#[test]
fn a_weaker_effect_comes_back_after_a_stronger_one() {
    let mut all = Effects::default();
    all.add(EffectKind::Speed, effect(5, 0));
    all.add(EffectKind::Speed, effect(2, 1));
    let mut seen = Vec::new();
    for tick in 1..=101 {
        let ticked = all.tick(0);
        seen.extend(ticked.changed.iter().map(|_| (tick, "back")));
        seen.extend(ticked.ended.iter().map(|_| (tick, "over")));
    }
    assert_eq!(seen, [(40, "back"), (100, "over")]);
    assert!(all.is_empty());
}

#[test]
fn effects_act_in_the_ticks_the_official_server_does() {
    // Kind, seconds, strength, and the ticks in which it acted there.
    for (kind, seconds, strength, expected) in [
        (EffectKind::Poison, 7, 0, vec![16, 41, 66, 91, 116]),
        (
            EffectKind::Poison,
            11,
            1,
            vec![5, 17, 29, 41, 53, 65, 77, 89, 101, 113, 125],
        ),
        (EffectKind::Wither, 7, 0, vec![21, 61, 101]),
        (EffectKind::Regeneration, 7, 0, vec![41, 91]),
        (EffectKind::Poison, 7, 32, vec![16, 41, 66, 91, 116]),
    ] {
        let mut all = Effects::default();
        all.add(kind, effect(seconds, strength));
        let acted: Vec<u32> = (1..=125).filter(|_| !all.tick(0).acts.is_empty()).collect();
        assert_eq!(acted, expected, "{kind:?} {strength}");
    }
}

#[test]
fn strong_effects_do_not_overflow() {
    for &kind in EffectKind::ALL {
        for strength in 0..=u8::MAX {
            if let Some(Act::Heal(amount) | Act::Harm(amount)) = kind.act(strength, 0) {
                assert!(amount >= 0.0, "{kind:?} {strength}");
            }
        }
    }
    assert_eq!(EffectKind::InstantDamage.act(1, 1), Some(Act::Harm(12.0)));
}

#[test]
fn packets_equal_captured_ones() {
    let packet = |effect: &Effect, new| hex(&update_packet(1, 0, effect, new).body);
    assert_eq!(packet(&effect(60, 0), true), "010000b0090e");
    assert_eq!(packet(&effect(30, 1), false), "010001d80406");
    let hidden = Effect {
        look: Look::HIDDEN,
        ..effect(60, 2)
    };
    assert_eq!(packet(&hidden, true), "010002b00908");
    let endless = Effect {
        left: None,
        ..effect(0, 0)
    };
    assert_eq!(packet(&endless, false), "010000ffffffff0f06");
}

#[test]
fn particles_equal_captured_ones() {
    let particles = |all: &Effects| {
        let mut body = Vec::new();
        let id = |name: &str| match name {
            "minecraft:entity_effect" => Some(28),
            "minecraft:infested" => Some(40),
            _ => None,
        };
        all.shown().put_particles(id, &mut body);
        hex(&body)
    };
    let mut all = Effects::default();
    assert_eq!(particles(&all), "00");
    assert!(!all.shown().faint);
    all.add(EffectKind::Speed, effect(60, 0));
    assert_eq!(particles(&all), "011cff33ebff");
    all.add(EffectKind::Infested, effect(60, 0));
    assert_eq!(particles(&all), "021cff33ebff28");
    let mut hidden = Effects::default();
    let look = Look::HIDDEN;
    let unseen = Effect {
        look,
        ..effect(60, 0)
    };
    hidden.add(EffectKind::Speed, unseen);
    assert!(hidden.shown().faint, "official: without particles, all are");
    hidden.add(EffectKind::Haste, effect(60, 0));
    assert!(!hidden.shown().faint);
    assert_eq!(particles(&hidden), "011cffd9c043");
}

#[test]
fn files_keep_effects_with_those_that_wait() {
    let mut all = Effects::default();
    all.add(EffectKind::Speed, effect(60, 0));
    all.add(EffectKind::Speed, effect(30, 200));
    let endless = Effect {
        left: None,
        look: Look::HIDDEN,
        ..effect(0, 0)
    };
    all.add(EffectKind::NightVision, endless);
    let mut tags = BTreeMap::new();
    all.write(&mut tags);
    assert_eq!(Effects::restored(&tags), all);
    Effects::default().write(&mut tags);
    assert!(tags.is_empty());
}

#[test]
fn broken_files_do_no_harm() {
    let named = |name: &str, tags: &[(&str, Tag)]| {
        let mut all = BTreeMap::from([("id".to_owned(), Tag::String(name.to_owned()))]);
        all.extend(
            tags.iter()
                .map(|(name, tag)| ((*name).to_owned(), tag.clone())),
        );
        Tag::Compound(all)
    };
    let mut deep = Tag::Compound(BTreeMap::new());
    // More would overflow the small stack of a test on Windows.
    for time in 0..200 {
        deep = Tag::Compound(BTreeMap::from([
            ("duration".to_owned(), Tag::Int(3000 - time)),
            ("amplifier".to_owned(), Tag::Byte((time % 100) as i8)),
            (HIDDEN_TAG.to_owned(), deep),
        ]));
    }
    let Tag::Compound(mut deep) = deep else {
        unreachable!()
    };
    deep.insert("id".to_owned(), Tag::String("speed".to_owned()));
    let list = vec![
        named("minecraft:nothing", &[("duration", Tag::Int(5))]),
        named("minecraft:poison", &[("duration", Tag::Int(-7))]),
        named("minecraft:wither", &[]),
        Tag::Int(3),
        Tag::Compound(deep),
    ];
    let tags = BTreeMap::from([(EFFECTS_TAG.to_owned(), Tag::List(list))]);
    let all = Effects::restored(&tags);
    assert_eq!(all.active.len(), 1);
    assert!(all.active[0].chain.len() <= LONGEST_CHAIN);
}

#[test]
fn a_file_with_the_most_waiting_effects_can_be_read_again() {
    let mut all = Effects::default();
    // Each is weaker than the one before and lasts longer.
    for strength in (0..=200).rev() {
        all.add(
            EffectKind::Speed,
            effect(1_000 - u32::from(strength), strength),
        );
    }
    assert_eq!(all.active[0].chain.len(), LONGEST_CHAIN);
    let mut tags = BTreeMap::new();
    all.write(&mut tags);
    let mut file = Vec::new();
    crate::storage::nbt::write_root(&Tag::Compound(tags), &mut file);
    let Ok(Tag::Compound(tags)) = crate::storage::nbt::parse_root(&file) else {
        panic!("not readable");
    };
    assert_eq!(Effects::restored(&tags), all);
}

#[test]
fn every_effect_has_its_own_name() {
    assert_eq!(EffectKind::ALL.len(), 40);
    for &kind in EffectKind::ALL {
        assert_eq!(EffectKind::named(kind.name()), Some(kind));
        assert_eq!(EffectKind::named(kind.short_name()), Some(kind));
    }
    assert_eq!(EffectKind::HeroOfTheVillage.title(), "Hero of the Village");
    assert_eq!(EffectKind::Speed.title(), "Speed");
}

#[test]
fn the_client_hears_of_a_long_effect_again() {
    let mut all = Effects::default();
    all.add(EffectKind::Speed, effect(34, 0));
    let told: Vec<u32> = (1..=680)
        .filter(|_| !all.tick(0).changed.is_empty())
        .collect();
    assert_eq!(told, [80], "official: with 600 ticks left");
}
