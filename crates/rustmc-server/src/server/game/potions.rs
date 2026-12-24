//! The potions there are, and what each does.
//!
//! Why: bottles, arrows and food only name a potion; its effects stand here once.
//! Done: those that witches throw and drink.
//! TODO: the others, with brewing, drinking and throwing by players (0.8).
//!
//! Sources: bottles that witches threw and drank, and summoned ones, on the official
//! Java 26.3 server (docs/provenance/witches.md).

use super::effects::{EffectKind, Particle, SOLID};
use crate::item::{ItemComponents, ItemStack};
use crate::server::items::ItemTable;

macro_rules! potions {
    ($($potion:ident $name:literal $effect:ident $ticks:literal;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Potion { $($potion,)* }

        impl Potion {
            #[cfg(test)]
            pub const ALL: &'static [Self] = &[$(Self::$potion,)*];

            pub fn name(self) -> &'static str {
                match self { $(Self::$potion => concat!("minecraft:", $name),)* }
            }

            /// Its effect, and for how many ticks.
            pub fn effect(self) -> (EffectKind, u32) {
                match self { $(Self::$potion => (EffectKind::$effect, $ticks),)* }
            }
        }
    };
}

potions! {
    Poison "poison" Poison 900;
    Slowness "slowness" Slowness 1_800;
    Weakness "weakness" Weakness 1_800;
    Harming "harming" InstantDamage 1;
    Healing "healing" InstantHealth 1;
    FireResistance "fire_resistance" FireResistance 3_600;
    WaterBreathing "water_breathing" WaterBreathing 3_600;
    Swiftness "swiftness" Speed 3_600;
}

impl Potion {
    /// The colour of its swirls, as clients are told it.
    pub fn color(self) -> u32 {
        match self.effect().0.particle() {
            Particle::Swirl(color) => SOLID | color,
            Particle::Named(_) => SOLID,
        }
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
            let (effect, ticks) = potion.effect();
            assert_eq!(effect.is_instant(), ticks == 1, "{potion:?}");
            assert!(ItemComponents::new().with_potion(potion.name()).is_ok());
        }
    }
}
