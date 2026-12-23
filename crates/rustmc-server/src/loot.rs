//! Loot tables: what a broken block or a dead mob drops, from the official
//! 26.3 data.
//!
//! Why: drops differ per block, per tool (Silk Touch, shears, Fortune) and
//! per block state; vanilla defines all of it in data, so RustMC evaluates
//! that data rather than keeping its own lists.
//! Done: the entry, condition and modifier types the 1,201 vanilla block
//! tables use: `item` and `alternatives` entries; `survives_explosion`,
//! `match_block`, `location_check` (a neighbouring block),
//! `match_tool` (items, item tags, enchantments), predicate
//! references such as `minecraft:tool/can_silk_touch`, `table_bonus`,
//! `random_chance`, `inverted`, `any_of`, `all_of` and `entity_properties`
//! conditions; `set_count`, `limit_count`, `apply_bonus` (all three
//! formulas) and `explosion_decay` modifiers; constant, uniform and binomial
//! numbers. For mobs also weighted entries, tables inside tables,
//! `killed_by_player`, `random_chance_with_enchanted_bonus`, whether the mob
//! burns and how large it is, `furnace_smelt` and `set_potion`.
//! TODO: what a mob rides, who killed it, its colour and size: such entries
//! drop nothing. Looting adds nothing yet (`enchanted_count_increase`).
//! TODO: `copy_components` and `copy_state` (block-entity data and states
//! copied into the item) are skipped, so such drops are plain items; the
//! `dynamic` entry (block-entity contents) drops nothing (though its conditions
//! still gate `alternatives` fallthrough). Tool harvest gating is applied by
//! `server::game::digging` before rolling the table.
//!
//! Sources: minecraft.wiki `Loot table`, `Predicate` and `Item modifier`;
//! the official data in `data/minecraft/loot_table/blocks` and `entities`,
//! `data/minecraft/predicate` and `data/minecraft/tags/item`.

mod load;

use std::collections::{BTreeMap, HashSet};

use crate::vanilla::random::RandomSource;

pub use load::LootTables;

/// A number provider.
#[derive(Debug, Clone, PartialEq)]
pub enum Number {
    Constant(f32),
    Uniform { min: f32, max: f32 },
    Binomial { n: u32, p: f32 },
}

impl Number {
    fn roll(&self, random: &mut RandomSource) -> f32 {
        match *self {
            Self::Constant(value) => value,
            Self::Uniform { min, max } => min + random.next_float() * (max - min),
            Self::Binomial { n, p } => (0..n).filter(|_| random.next_float() < p).count() as f32,
        }
    }

    /// Rolled and rounded down, as vanilla's integer numbers are.
    fn roll_int(&self, random: &mut RandomSource) -> i32 {
        match self {
            // A uniform integer includes both ends.
            Self::Uniform { min, max } => {
                let (low, high) = (min.floor() as i32, max.floor() as i32);
                if high <= low {
                    low
                } else {
                    low + random.next_int_bounded((high - low + 1) as u32) as i32
                }
            }
            other => other.roll(random).floor() as i32,
        }
    }
}

/// A test on the tool that broke the block.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ToolPredicate {
    /// Item names the tool must be one of; `None` for any.
    pub items: Option<HashSet<String>>,
    /// Enchantments with the minimum level each needs.
    pub enchantments: Vec<(String, u8)>,
}

/// A loot condition.
#[derive(Debug, Clone, PartialEq)]
pub enum Condition {
    SurvivesExplosion,
    MatchBlock {
        block: String,
        state: BTreeMap<String, String>,
    },
    MatchTool(ToolPredicate),
    /// The block at an offset from the broken one has this name and state.
    LocationBlock {
        offset: (i32, i32, i32),
        block: String,
        state: BTreeMap<String, String>,
    },
    TableBonus {
        enchantment: String,
        chances: Vec<f32>,
    },
    RandomChance(f32),
    /// An entity is breaking the block.
    EntityPresent,
    /// A player hurt the mob shortly before it died.
    KilledByPlayer,
    /// The mob burns.
    VictimBurns,
    /// The mob had this size.
    VictimSize(u8),
    /// About something RustMC does not know of a mob yet: never true.
    Unknown,
    Inverted(Box<Condition>),
    AnyOf(Vec<Condition>),
    AllOf(Vec<Condition>),
}

/// An item modifier.
#[derive(Debug, Clone, PartialEq)]
pub enum Modifier {
    SetCount {
        count: Number,
        add: bool,
    },
    LimitCount {
        min: Option<i32>,
        max: Option<i32>,
    },
    Bonus {
        enchantment: String,
        formula: Bonus,
    },
    ExplosionDecay,
    /// Turns the item into what a furnace makes of it.
    Smelt,
    /// Fills an arrow or a bottle with this potion.
    SetPotion(String),
    /// A modifier with its own conditions.
    Conditional {
        conditions: Vec<Condition>,
        modifier: Box<Modifier>,
    },
    /// Copies data RustMC does not model yet (`copy_components`,
    /// `copy_state`), or needs Looting; the item is dropped without it.
    Skipped,
}

/// The three `apply_bonus` formulas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bonus {
    OreDrops,
    UniformBonusCount { multiplier: f32 },
    BinomialWithBonusCount { extra: u32, probability: f32 },
}

/// A loot entry.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Item {
        name: String,
        conditions: Vec<Condition>,
        modifiers: Vec<Modifier>,
    },
    /// The first child whose conditions pass.
    Alternatives {
        children: Vec<Entry>,
        conditions: Vec<Condition>,
    },
    /// Block-entity contents, not modelled: drops nothing, though its
    /// conditions still gate whether `alternatives` falls through to a
    /// following child (as in `decorated_pot`).
    Dynamic { conditions: Vec<Condition> },
    /// Another table.
    Table {
        table: Table,
        conditions: Vec<Condition>,
    },
}

/// A pool: some rolls, each choosing among entries.
#[derive(Debug, Clone, PartialEq)]
pub struct Pool {
    pub rolls: Number,
    pub conditions: Vec<Condition>,
    /// Each with its weight.
    pub entries: Vec<(u32, Entry)>,
}

/// The loot table of a block or a mob.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Table {
    pub pools: Vec<Pool>,
}

/// A block's name and state properties.
pub type BlockState = (String, BTreeMap<String, String>);
/// Looks up the block at an offset from the broken one.
pub type Neighbour<'a> = dyn Fn((i32, i32, i32)) -> Option<BlockState> + 'a;

/// How a mob died.
#[derive(Debug, Clone, Copy)]
pub struct Death {
    pub by_player: bool,
    pub burns: bool,
    /// How large it was, if it comes in sizes.
    pub size: Option<u8>,
}

/// Items that a table drops.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Loot {
    pub item: String,
    pub count: u32,
    pub potion: Option<String>,
    /// Whether it is what a furnace makes of `item`.
    pub is_smelted: bool,
}

/// What a drop depends on.
pub struct Context<'a> {
    /// The broken block's name and state properties.
    pub block: &'a str,
    pub state: &'a BTreeMap<String, String>,
    /// The tool's item name and enchantment levels; `None` for an empty hand.
    pub tool: Option<(&'a str, &'a BTreeMap<String, u8>)>,
    /// Whether a player or mob broke the block, itself or with an explosion,
    /// and it did not just fall or wash away.
    pub by_entity: bool,
    /// The power of the explosion that broke the block, if one did.
    pub explosion: Option<f32>,
    pub random: &'a mut RandomSource,
    /// The name and state of the block at an offset from the broken one.
    pub neighbour: &'a Neighbour<'a>,
    /// How the mob died, if this is not about a block.
    pub death: Option<Death>,
}

/// No block has properties here.
static NO_STATE: BTreeMap<String, String> = BTreeMap::new();

impl<'a> Context<'a> {
    /// For what a mob leaves.
    pub fn of_death(death: Death, random: &'a mut RandomSource) -> Self {
        Self {
            block: "",
            state: &NO_STATE,
            tool: None,
            by_entity: false,
            explosion: None,
            random,
            neighbour: &|_| None,
            death: Some(death),
        }
    }
}

impl Context<'_> {
    fn enchantment(&self, name: &str) -> u8 {
        self.tool
            .and_then(|(_, levels)| levels.get(name).copied())
            .unwrap_or(0)
    }

    /// Whether one thing lasts: always, or with a chance of one in the power
    /// of the explosion.
    fn survives_explosion(&mut self) -> bool {
        self.explosion
            .is_none_or(|power| self.random.next_float() <= 1.0 / power)
    }
}

impl Condition {
    fn test(&self, context: &mut Context<'_>) -> bool {
        match self {
            Self::SurvivesExplosion => context.survives_explosion(),
            Self::EntityPresent => context.by_entity,
            Self::KilledByPlayer => context.death.is_some_and(|death| death.by_player),
            Self::VictimBurns => context.death.is_some_and(|death| death.burns),
            Self::VictimSize(size) => context.death.and_then(|death| death.size) == Some(*size),
            Self::Unknown => false,
            Self::MatchBlock { block, state } => {
                block == context.block
                    && state
                        .iter()
                        .all(|(key, value)| context.state.get(key) == Some(value))
            }
            Self::LocationBlock {
                offset,
                block,
                state,
            } => (context.neighbour)(*offset).is_some_and(|(name, properties)| {
                name == *block
                    && state
                        .iter()
                        .all(|(key, value)| properties.get(key) == Some(value))
            }),
            Self::MatchTool(predicate) => {
                let Some((item, levels)) = context.tool else {
                    return false;
                };
                predicate
                    .items
                    .as_ref()
                    .is_none_or(|items| items.contains(item))
                    && predicate
                        .enchantments
                        .iter()
                        .all(|(name, min)| levels.get(name).is_some_and(|level| level >= min))
            }
            Self::TableBonus {
                enchantment,
                chances,
            } => {
                let level = usize::from(context.enchantment(enchantment));
                let chance = chances
                    .get(level)
                    .or(chances.last())
                    .copied()
                    .unwrap_or(0.0);
                context.random.next_float() < chance
            }
            Self::RandomChance(chance) => context.random.next_float() < *chance,
            Self::Inverted(inner) => !inner.test(context),
            Self::AnyOf(terms) => terms.iter().any(|term| term.test(context)),
            Self::AllOf(terms) => terms.iter().all(|term| term.test(context)),
        }
    }
}

fn all_pass(conditions: &[Condition], context: &mut Context<'_>) -> bool {
    conditions.iter().all(|condition| condition.test(context))
}

impl Modifier {
    /// Changes `drop`, whose count is `count` so far, and returns the new count.
    fn apply(&self, count: i32, drop: &mut Loot, context: &mut Context<'_>) -> i32 {
        match self {
            Self::SetCount { count: number, add } => {
                let value = number.roll_int(context.random);
                if *add { count + value } else { value }
            }
            Self::LimitCount { min, max } => {
                let low = min.map_or(count, |min| count.max(min));
                max.map_or(low, |max| low.min(max))
            }
            Self::Bonus {
                enchantment,
                formula,
            } => {
                let level = i32::from(context.enchantment(enchantment));
                if level == 0 {
                    return count;
                }
                match *formula {
                    Bonus::OreDrops => {
                        let extra = context.random.next_int_bounded((level + 2) as u32) as i32 - 1;
                        count * (extra.max(0) + 1)
                    }
                    Bonus::UniformBonusCount { multiplier } => {
                        let bound = (level as f32 * multiplier).round() as u32;
                        count + context.random.next_int_bounded(bound + 1) as i32
                    }
                    Bonus::BinomialWithBonusCount { extra, probability } => {
                        let trials = level as u32 + extra;
                        count
                            + (0..trials)
                                .filter(|_| context.random.next_float() < probability)
                                .count() as i32
                    }
                }
            }
            Self::Conditional {
                conditions,
                modifier,
            } => {
                if all_pass(conditions, context) {
                    modifier.apply(count, drop, context)
                } else {
                    count
                }
            }
            Self::ExplosionDecay => (0..count)
                .map(|_| i32::from(context.survives_explosion()))
                .sum(),
            Self::Smelt => {
                drop.is_smelted = true;
                count
            }
            Self::SetPotion(potion) => {
                drop.potion = Some(potion.clone());
                count
            }
            Self::Skipped => count,
        }
    }
}

impl Entry {
    fn conditions(&self) -> &[Condition] {
        match self {
            Self::Item { conditions, .. }
            | Self::Alternatives { conditions, .. }
            | Self::Dynamic { conditions }
            | Self::Table { conditions, .. } => conditions,
        }
    }

    /// Adds the drops of an entry whose conditions passed. `false` if none of its
    /// children pass, which lets `alternatives` around it try the next one.
    fn expand(&self, context: &mut Context<'_>, drops: &mut Vec<Loot>) -> bool {
        match self {
            Self::Item {
                name, modifiers, ..
            } => {
                let mut drop = Loot {
                    item: name.clone(),
                    ..Loot::default()
                };
                let count = modifiers.iter().fold(1, |count, modifier| {
                    modifier.apply(count, &mut drop, context)
                });
                if let Ok(count) = u32::try_from(count)
                    && count > 0
                {
                    drops.push(Loot { count, ..drop });
                }
                true
            }
            Self::Alternatives { children, .. } => children
                .iter()
                .any(|child| all_pass(child.conditions(), context) && child.expand(context, drops)),
            Self::Dynamic { .. } => true,
            Self::Table { table, .. } => {
                table.roll_into(context, drops);
                true
            }
        }
    }
}

impl Pool {
    /// One of the entries whose conditions pass, by weight.
    fn choose(&self, context: &mut Context<'_>) -> Option<&Entry> {
        let mut passing = Vec::new();
        for (weight, entry) in &self.entries {
            if all_pass(entry.conditions(), context) {
                passing.push((*weight, entry));
            }
        }
        if let [(_, only)] = passing[..] {
            return Some(only);
        }
        let all: u32 = passing.iter().map(|(weight, _)| weight).sum();
        if all == 0 {
            return None;
        }
        let mut left = context.random.next_int_bounded(all);
        passing.into_iter().find_map(|(weight, entry)| {
            let is_it = left < weight;
            left = left.saturating_sub(weight);
            is_it.then_some(entry)
        })
    }
}

impl Table {
    /// The items (name and count) this table drops in `context`.
    pub fn roll(&self, context: &mut Context<'_>) -> Vec<(String, u32)> {
        let drops = self.roll_drops(context).into_iter();
        drops.map(|drop| (drop.item, drop.count)).collect()
    }

    /// The same with all that is known of the items.
    pub fn roll_drops(&self, context: &mut Context<'_>) -> Vec<Loot> {
        let mut drops = Vec::new();
        self.roll_into(context, &mut drops);
        drops
    }

    fn roll_into(&self, context: &mut Context<'_>, drops: &mut Vec<Loot>) {
        for pool in &self.pools {
            if !all_pass(&pool.conditions, context) {
                continue;
            }
            for _ in 0..pool.rolls.roll_int(context.random).max(0) {
                if let Some(entry) = pool.choose(context) {
                    entry.expand(context, drops);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
