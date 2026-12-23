//! The 40 status effects and what each does by itself.
//!
//! Why: everything that is fixed about an effect stands here once, so that the
//! rest of the server only asks and never compares names.
//! Done: names, particles, the attributes they change, when and how those act
//! that act over time.
//! TODO: what the effects of raids, trials and the Trial Chambers' potions do
//! (bad omen, raid omen, trial omen, hero of the village, wind charged, weaving,
//! oozing, infested); luck once loot asks for it; the sounds of the omens.
//!
//! Sources: every effect given to a player on the official Java 26.3 server
//! (docs/provenance/effects.md).

use super::super::attributes::{Attribute, Operation};

/// What floats around somebody with an effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Particle {
    /// Swirls of this colour (red, green and blue).
    Swirl(u32),
    /// A particle of its own, by its name.
    Named(&'static str),
}

/// What an effect does at the moment it acts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Heal(f32),
    /// Hurts, but leaves the last point of health.
    Poison(f32),
    Wither(f32),
    Harm(f32),
    Exhaust(f32),
    Feed(u32),
}

macro_rules! effects {
    ($($kind:ident $name:literal $particle:expr;)*) => {
        /// A status effect.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
        pub enum EffectKind { $($kind,)* }

        impl EffectKind {
            pub const ALL: &'static [Self] = &[$(Self::$kind,)*];

            /// The name without `minecraft:`.
            pub fn short_name(self) -> &'static str {
                match self { $(Self::$kind => $name,)* }
            }

            pub fn name(self) -> &'static str {
                match self { $(Self::$kind => concat!("minecraft:", $name),)* }
            }

            /// The name of the modifiers it makes.
            pub fn modifier_id(self) -> &'static str {
                match self { $(Self::$kind => concat!("minecraft:effect.", $name),)* }
            }

            pub fn particle(self) -> Particle {
                use Particle::{Named, Swirl};
                match self { $(Self::$kind => $particle,)* }
            }
        }
    };
}

effects! {
    Speed "speed" Swirl(0x33_EB_FF);
    Slowness "slowness" Swirl(0x8B_AF_E0);
    Haste "haste" Swirl(0xD9_C0_43);
    MiningFatigue "mining_fatigue" Swirl(0x4A_42_17);
    Strength "strength" Swirl(0xFF_C7_00);
    InstantHealth "instant_health" Swirl(0xF8_24_23);
    InstantDamage "instant_damage" Swirl(0xA9_65_6A);
    JumpBoost "jump_boost" Swirl(0xFD_FF_84);
    Nausea "nausea" Swirl(0x55_1D_4A);
    Regeneration "regeneration" Swirl(0xCD_5C_AB);
    Resistance "resistance" Swirl(0x91_46_F0);
    FireResistance "fire_resistance" Swirl(0xFF_99_00);
    WaterBreathing "water_breathing" Swirl(0x98_DA_C0);
    Invisibility "invisibility" Swirl(0xF6_F6_F6);
    Blindness "blindness" Swirl(0x1F_1F_23);
    NightVision "night_vision" Swirl(0xC2_FF_66);
    Hunger "hunger" Swirl(0x58_76_53);
    Weakness "weakness" Swirl(0x48_4D_48);
    Poison "poison" Swirl(0x87_A3_63);
    Wither "wither" Swirl(0x73_61_56);
    HealthBoost "health_boost" Swirl(0xF8_7D_23);
    Absorption "absorption" Swirl(0x25_52_A5);
    Saturation "saturation" Swirl(0xF8_24_23);
    Glowing "glowing" Swirl(0x94_A0_61);
    Levitation "levitation" Swirl(0xCE_FF_FF);
    Luck "luck" Swirl(0x59_C1_06);
    Unluck "unluck" Swirl(0xC0_A4_4D);
    SlowFalling "slow_falling" Swirl(0xF3_CF_B9);
    ConduitPower "conduit_power" Swirl(0x1D_C2_D1);
    DolphinsGrace "dolphins_grace" Swirl(0x88_A3_BE);
    BadOmen "bad_omen" Swirl(0x0B_61_38);
    HeroOfTheVillage "hero_of_the_village" Swirl(0x44_FF_44);
    Darkness "darkness" Swirl(0x29_27_21);
    TrialOmen "trial_omen" Named("minecraft:trial_omen");
    RaidOmen "raid_omen" Named("minecraft:raid_omen");
    WindCharged "wind_charged" Named("minecraft:small_gust");
    Weaving "weaving" Named("minecraft:item_cobweb");
    Oozing "oozing" Named("minecraft:item_slime");
    Infested "infested" Named("minecraft:infested");
    BreathOfTheNautilus "breath_of_the_nautilus" Swirl(0x00_FF_EE);
}

impl EffectKind {
    /// The effect called `name`, with or without `minecraft:`.
    pub fn named(name: &str) -> Option<Self> {
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        Self::ALL
            .iter()
            .copied()
            .find(|kind| kind.short_name() == short)
    }

    /// The English name.
    pub fn title(self) -> String {
        /// These stay small in the middle of a name.
        const SMALL: [&str; 2] = ["of", "the"];
        match self {
            Self::DolphinsGrace => return "Dolphin's Grace".to_owned(),
            Self::Unluck => return "Bad Luck".to_owned(),
            _ => {}
        }
        let words = self.short_name().split('_').map(|word| {
            if SMALL.contains(&word) {
                word.to_owned()
            } else {
                let (first, rest) = word.split_at(1);
                first.to_uppercase() + rest
            }
        });
        words.collect::<Vec<_>>().join(" ")
    }

    /// Acts in every tick it lasts, and commands count its time in ticks.
    pub fn is_instant(self) -> bool {
        matches!(
            self,
            Self::InstantHealth | Self::InstantDamage | Self::Saturation
        )
    }

    /// The attribute it changes, by how much for each level, and how. The
    /// official amounts are 32-bit numbers where they are no whole ones.
    pub fn change(self) -> Option<(Attribute, f64, Operation)> {
        use Attribute::{
            AttackDamage, AttackSpeed, Luck, MaxAbsorption, MaxHealth, MovementSpeed,
            SafeFallDistance,
        };
        use Operation::{Add, Multiply};
        Some(match self {
            Self::Speed => (MovementSpeed, f64::from(0.2_f32), Multiply),
            Self::Slowness => (MovementSpeed, f64::from(-0.15_f32), Multiply),
            Self::Haste => (AttackSpeed, f64::from(0.1_f32), Multiply),
            Self::MiningFatigue => (AttackSpeed, f64::from(-0.1_f32), Multiply),
            Self::Strength => (AttackDamage, 3.0, Add),
            Self::Weakness => (AttackDamage, -4.0, Add),
            Self::JumpBoost => (SafeFallDistance, 1.0, Add),
            Self::HealthBoost => (MaxHealth, 4.0, Add),
            Self::Absorption => (MaxAbsorption, 4.0, Add),
            Self::Luck => (Luck, 1.0, Add),
            Self::Unluck => (Luck, -1.0, Add),
            _ => return None,
        })
    }

    /// Ticks between two times it acts at strength 0.
    fn interval(self) -> Option<u32> {
        Some(match self {
            Self::Poison => 25,
            Self::Wither => 40,
            Self::Regeneration => 50,
            _ => return None,
        })
    }

    /// What it does in a tick at the start of which `count` ticks are left.
    pub fn act(self, strength: u8, count: u64) -> Option<Act> {
        /// Hunger makes this much hungrier per tick and level.
        const EXHAUSTION: f32 = 0.005;
        // Each level halves the time. The official server only looks at the
        // last five bits, so strength 32 is as slow as strength 0.
        let halvings = u32::from(strength) % i32::BITS;
        if let Some(interval) = self.interval() {
            let interval = interval >> halvings;
            if interval > 0 && !count.is_multiple_of(u64::from(interval)) {
                return None;
            }
        }
        let level = u32::from(strength) + 1;
        let doubled = |amount: i32| amount.wrapping_shl(halvings).max(0) as f32;
        Some(match self {
            Self::Poison => Act::Poison(1.0),
            Self::Wither => Act::Wither(1.0),
            Self::Regeneration => Act::Heal(1.0),
            Self::InstantHealth => Act::Heal(doubled(4)),
            Self::InstantDamage => Act::Harm(doubled(6)),
            Self::Hunger => Act::Exhaust(EXHAUSTION * level as f32),
            Self::Saturation => Act::Feed(level),
            _ => return None,
        })
    }
}
