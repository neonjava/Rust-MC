//! The potions there are, and what each does.
//!
//! Why: bottles, arrows and food only name a potion; its effects stand here once.
//! Done: what each of the 46 does to who drinks it.
//! TODO: brewing, throwing by players, colours and effects that stand in the item (0.8);
//! `wind_charged`, `weaving`, `oozing` and `infested` do nothing yet.
//!
//! Sources: every potion drunk, bottles that witches threw and drank, and summoned ones, on
//! the official Java 26.3 server (docs/provenance/effects.md and witches.md).

use super::effects::{EffectKind, Particle, SOLID};
use crate::item::{ItemComponents, ItemStack};
use crate::server::items::ItemTable;

macro_rules! potions {
    ($($potion:ident $name:literal [$($effect:ident $strength:literal $ticks:literal),*];)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Potion { $($potion,)* }

        impl Potion {
            pub const ALL: &'static [Self] = &[$(Self::$potion,)*];

            pub fn name(self) -> &'static str {
                match self { $(Self::$potion => concat!("minecraft:", $name),)* }
            }

            /// Its effects: which, how strong from 0 on, and for how many ticks.
            pub fn effects(self) -> &'static [(EffectKind, u8, u32)] {
                match self {
                    $(Self::$potion => &[$((EffectKind::$effect, $strength, $ticks)),*],)*
                }
            }
        }
    };
}

potions! {
    Water "water" [];
    Mundane "mundane" [];
    Thick "thick" [];
    Awkward "awkward" [];
    NightVision "night_vision" [NightVision 0 3_600];
    LongNightVision "long_night_vision" [NightVision 0 9_600];
    Invisibility "invisibility" [Invisibility 0 3_600];
    LongInvisibility "long_invisibility" [Invisibility 0 9_600];
    Leaping "leaping" [JumpBoost 0 3_600];
    LongLeaping "long_leaping" [JumpBoost 0 9_600];
    StrongLeaping "strong_leaping" [JumpBoost 1 1_800];
    FireResistance "fire_resistance" [FireResistance 0 3_600];
    LongFireResistance "long_fire_resistance" [FireResistance 0 9_600];
    Swiftness "swiftness" [Speed 0 3_600];
    LongSwiftness "long_swiftness" [Speed 0 9_600];
    StrongSwiftness "strong_swiftness" [Speed 1 1_800];
    Slowness "slowness" [Slowness 0 1_800];
    LongSlowness "long_slowness" [Slowness 0 4_800];
    StrongSlowness "strong_slowness" [Slowness 3 400];
    TurtleMaster "turtle_master" [Slowness 3 400, Resistance 2 400];
    LongTurtleMaster "long_turtle_master" [Slowness 3 800, Resistance 2 800];
    StrongTurtleMaster "strong_turtle_master" [Slowness 5 400, Resistance 3 400];
    WaterBreathing "water_breathing" [WaterBreathing 0 3_600];
    LongWaterBreathing "long_water_breathing" [WaterBreathing 0 9_600];
    Healing "healing" [InstantHealth 0 1];
    StrongHealing "strong_healing" [InstantHealth 1 1];
    Harming "harming" [InstantDamage 0 1];
    StrongHarming "strong_harming" [InstantDamage 1 1];
    Poison "poison" [Poison 0 900];
    LongPoison "long_poison" [Poison 0 1_800];
    StrongPoison "strong_poison" [Poison 1 432];
    Regeneration "regeneration" [Regeneration 0 900];
    LongRegeneration "long_regeneration" [Regeneration 0 1_800];
    StrongRegeneration "strong_regeneration" [Regeneration 1 450];
    Strength "strength" [Strength 0 3_600];
    LongStrength "long_strength" [Strength 0 9_600];
    StrongStrength "strong_strength" [Strength 1 1_800];
    Weakness "weakness" [Weakness 0 1_800];
    LongWeakness "long_weakness" [Weakness 0 4_800];
    Luck "luck" [Luck 0 6_000];
    SlowFalling "slow_falling" [SlowFalling 0 1_800];
    LongSlowFalling "long_slow_falling" [SlowFalling 0 4_800];
    WindCharged "wind_charged" [WindCharged 0 3_600];
    Weaving "weaving" [Weaving 0 3_600];
    Oozing "oozing" [Oozing 0 3_600];
    Infested "infested" [Infested 0 3_600];
}

impl Potion {
    /// The colour of its swirls, as clients are told it.
    pub fn color(self) -> u32 {
        match self.effects().first().map(|(kind, ..)| kind.particle()) {
            Some(Particle::Swirl(color)) => SOLID | color,
            _ => SOLID,
        }
    }

    /// The potion called `name`, with its namespace.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|potion| potion.name() == name)
    }
}

/// One bottle of the kind `item` with `potion` in it.
pub(super) fn bottle_of(items: &ItemTable, item: &str, potion: Potion) -> Option<ItemStack> {
    let stack = ItemStack::try_new(item, 1, items.max_stack(item)?).ok()?;
    let components = ItemComponents::new().with_potion(potion.name()).ok()?;
    stack.with_components(components).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_and_effects_are_those_of_the_official_bottles() {
        // As level events showed them for thrown bottles.
        let shown = [
            (Potion::Poison, 0xff87_a363),
            (Potion::Harming, 0xffa9_656a),
            (Potion::Healing, 0xfff8_2423),
            (Potion::Swiftness, 0xff33_ebff),
        ];
        for (potion, color) in shown {
            assert_eq!(potion.color(), color, "{potion:?}");
        }
        for &potion in Potion::ALL {
            for (effect, _, ticks) in potion.effects() {
                assert_eq!(effect.is_instant(), *ticks == 1, "{potion:?}");
            }
            assert_eq!(Potion::named(potion.name()), Some(potion));
            assert!(ItemComponents::new().with_potion(potion.name()).is_ok());
        }
    }
}
