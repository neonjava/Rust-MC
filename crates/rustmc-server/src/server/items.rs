//! The item facts the server needs from the official data reports: stack sizes,
//! durability, wearable slots, tool mining rules, food values, and consumables.
//!
//! Why: commands, digging, durability, and eating must match vanilla's per-item
//! components from the official 26.3 reports rather than hard-coded guesses.
//! Done: `max_stack_size`, `max_damage`, `equippable`, `tool`, `food`,
//! `consumable`, `blocks_attacks`, how long a weapon takes a shield down, and
//! `use_remainder` from every per-item component report.
//! TODO: weapon attributes, and the effects of potions and other items that are
//! not food. Fuel burn times are in `recipes::fuels`.
//!
//! Source: the official 26.3 data generator's
//! `reports/minecraft/components/item/<name>.json`.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

use super::game::attributes::{Attribute, Modifier, Operation};
use super::game::effects::{Effect, EffectKind, Look};
use crate::vanilla::feature::BlockTags;
use crate::world::container::EquipmentSlot;

/// Default consume duration in seconds when `minecraft:consumable` omits
/// `consume_seconds` (1.6 seconds = 32 ticks).
const DEFAULT_CONSUME_SECONDS: f32 = 1.6;
/// Game ticks per second used to convert `consume_seconds` to ticks.
const TICKS_PER_SECOND: f32 = 20.0;

/// Why the item reports could not be loaded.
#[derive(Debug)]
pub enum ItemTableError {
    Io(PathBuf, std::io::Error),
    Malformed(PathBuf, &'static str),
    Empty(PathBuf),
}

impl fmt::Display for ItemTableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(path, error) => write!(f, "{}: {error}", path.display()),
            Self::Malformed(path, what) => write!(f, "{}: no valid {what}", path.display()),
            Self::Empty(path) => write!(f, "{}: no item reports", path.display()),
        }
    }
}

/// What an item sounds like when it is put on, if its data do not say.
const EQUIP_SOUND: &str = "minecraft:item.armor.equip_generic";

/// Where an item is worn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Worn {
    pub slot: EquipmentSlot,
    /// Whether using the item in hand puts it on.
    pub by_use: bool,
}

/// What an item changes about who holds or wears it, from
/// `minecraft:attribute_modifiers`.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemModifier {
    pub attribute: Attribute,
    pub modifier: Modifier,
    /// Where the item has to be; `None` for the main hand.
    pub slot: Option<EquipmentSlot>,
}

/// Block matcher inside a `minecraft:tool` rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockSelector {
    /// Block tag without the leading `#` (e.g. `minecraft:mineable/pickaxe`).
    Tag(String),
    /// One or more literal block identifiers.
    Blocks(Vec<String>),
}

impl BlockSelector {
    fn matches(&self, block: &str, tags: &BlockTags) -> bool {
        match self {
            Self::Tag(tag) => tags.contains(tag, block),
            Self::Blocks(list) => list.iter().any(|entry| entry == block),
        }
    }
}

/// One rule inside `minecraft:tool.rules`.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolRule {
    pub blocks: BlockSelector,
    pub speed: Option<f32>,
    pub correct_for_drops: Option<bool>,
}

/// Mining behavior loaded from the `minecraft:tool` item component.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolInfo {
    pub rules: Vec<ToolRule>,
    pub default_mining_speed: f32,
    pub damage_per_block: u32,
    pub can_destroy_blocks_in_creative: bool,
}

impl ToolInfo {
    /// Mining speed multiplier of this tool on `block` (first matching rule with
    /// a `speed`, or `default_mining_speed`).
    pub fn mining_speed(&self, block: &str, tags: &BlockTags) -> f32 {
        for rule in &self.rules {
            if let Some(speed) = rule.speed
                && rule.blocks.matches(block, tags)
            {
                return speed;
            }
        }
        self.default_mining_speed
    }

    /// Whether this tool satisfies `correct_for_drops` on `block` (first
    /// matching rule with `correct_for_drops`, or `false`).
    pub fn is_correct_for_drops(&self, block: &str, tags: &BlockTags) -> bool {
        for rule in &self.rules {
            if let Some(correct) = rule.correct_for_drops
                && rule.blocks.matches(block, tags)
            {
                return correct;
            }
        }
        false
    }
}

/// Food stats loaded from the `minecraft:food` item component.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoodInfo {
    pub nutrition: u32,
    pub saturation: f32,
    pub can_always_eat: bool,
}

/// Consumable properties loaded from `minecraft:consumable`.
#[derive(Debug, Clone, PartialEq)]
pub struct ConsumableInfo {
    pub consume_ticks: u32,
    pub animation: String,
    pub sound: String,
    pub has_consume_particles: bool,
    pub on_consume: Vec<OnConsume>,
}

/// What happens to somebody who ate or drank an item, from its
/// `on_consume_effects`.
#[derive(Debug, Clone, PartialEq)]
pub enum OnConsume {
    /// Gives all of these, or with a `chance` below 1 perhaps none.
    Give {
        effects: Vec<(EffectKind, Effect)>,
        chance: f32,
    },
    Take(EffectKind),
    TakeAll,
    /// Teleports to somewhere around, at most so far away along each axis.
    Teleport(f64),
    Play(String),
}

impl OnConsume {
    /// `None` for what RustMC does not know.
    fn parse(entry: &serde_json::Value) -> Option<Self> {
        match entry.get("type")?.as_str()? {
            "minecraft:apply_effects" => Some(Self::Give {
                effects: entry
                    .get("effects")?
                    .as_array()?
                    .iter()
                    .filter_map(parse_effect)
                    .collect(),
                chance: entry
                    .get("probability")
                    .and_then(serde_json::Value::as_f64)
                    .map_or(1.0, |chance| chance as f32),
            }),
            "minecraft:remove_effects" => {
                EffectKind::named(entry.get("effects")?.as_str()?).map(Self::Take)
            }
            "minecraft:clear_all_effects" => Some(Self::TakeAll),
            "minecraft:teleport_randomly" => {
                /// How wide the room is without a `diameter`.
                const WIDE: f64 = 16.0;
                let wide = entry.get("diameter").and_then(serde_json::Value::as_f64);
                Some(Self::Teleport(wide.unwrap_or(WIDE) / 2.0))
            }
            "minecraft:play_sound" => Some(Self::Play(entry.get("sound")?.as_str()?.to_owned())),
            _ => None,
        }
    }
}

fn parse_effect(effect: &serde_json::Value) -> Option<(EffectKind, Effect)> {
    let number = |key| effect.get(key).and_then(serde_json::Value::as_u64);
    let flag = |key, otherwise| {
        let flag = effect.get(key).and_then(serde_json::Value::as_bool);
        flag.unwrap_or(otherwise)
    };
    let particles = flag("show_particles", true);
    Some((
        EffectKind::named(effect.get("id")?.as_str()?)?,
        Effect {
            strength: u8::try_from(number("amplifier").unwrap_or(0)).ok()?,
            left: Some(u32::try_from(number("duration")?).ok()?),
            look: Look {
                faint: flag("ambient", false),
                particles,
                icon: flag("show_icon", particles),
            },
        },
    ))
}

/// How an arm swing with an item looks: the `minecraft:attack_animation`
/// (attacking or punching) and `minecraft:interact_animation` (using or
/// placing) components, sent in `Swing Animation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwingAnimation {
    /// Wire id of the animation type.
    pub kind: u32,
    /// Length of the swing in ticks.
    pub duration: u32,
}

impl SwingAnimation {
    /// What an empty component (`{}`, every item but the spears) swings
    /// like: measured on official 26.3 as type 1 for 6 ticks with an empty
    /// hand, a diamond sword and stone (docs/PROVENANCE.md).
    pub const DEFAULT: Self = Self {
        kind: 1,
        duration: 6,
    };

    /// Animation type names in the item reports and their wire ids,
    /// measured on official 26.3 (a wooden spear, `stab` for 13 ticks,
    /// swings as type 2 for 13 ticks).
    const TYPES: [(&'static str, u32); 1] = [("stab", 2)];

    /// Reads one animation component; fields it leaves out take the
    /// defaults. `None` for a type name or duration RustMC cannot send.
    fn parse(component: Option<&serde_json::Value>) -> Option<Self> {
        let Some(component) = component else {
            return Some(Self::DEFAULT);
        };
        let fields = component.as_object()?;
        let kind = match fields.get("type") {
            None => Self::DEFAULT.kind,
            Some(name) => {
                let name = name.as_str()?;
                Self::TYPES
                    .iter()
                    .find(|(known, _)| *known == name)
                    .map(|(_, id)| *id)?
            }
        };
        let duration = match fields.get("duration") {
            None => Self::DEFAULT.duration,
            Some(ticks) => u32::try_from(ticks.as_u64()?).ok()?,
        };
        Some(Self { kind, duration })
    }
}

/// What the server knows about one item.
#[derive(Debug, Clone, PartialEq)]
struct Item {
    /// The key of its name.
    title: String,
    /// The color of its name, by how rare it is.
    color: &'static str,
    max_stack: u16,
    max_damage: Option<u32>,
    worn: Option<Worn>,
    /// The sound with which it is put on, unless that is [`EQUIP_SOUND`].
    equip_sound: Option<Box<str>>,
    tool: Option<ToolInfo>,
    food: Option<FoodInfo>,
    consumable: Option<ConsumableInfo>,
    blocking: Option<BlockingInfo>,
    /// Ticks for which a blow of it takes a shield down.
    disables_blocking: u64,
    /// What a blow with it wears it.
    wear_of_blow: u32,
    /// Whether hits wear it when it is worn.
    wears_when_hit: bool,
    use_remainder: Option<String>,
    /// Ticks until it can be used again.
    use_cooldown: u64,
    /// The burn time and speed providers of `minecraft:cooking_fuel`.
    cooking_fuel: Option<(String, String)>,
    attack_animation: SwingAnimation,
    interact_animation: SwingAnimation,
    modifiers: Vec<ItemModifier>,
}

#[cfg(test)]
impl Item {
    /// An item with only a stack size, for tests.
    fn with_stack(max_stack: u16) -> Self {
        Self {
            title: String::new(),
            color: "white",
            max_stack,
            max_damage: None,
            worn: None,
            equip_sound: None,
            tool: None,
            food: None,
            consumable: None,
            blocking: None,
            disables_blocking: 0,
            wear_of_blow: 0,
            wears_when_hit: true,
            use_remainder: None,
            use_cooldown: 0,
            cooking_fuel: None,
            attack_animation: SwingAnimation::DEFAULT,
            interact_animation: SwingAnimation::DEFAULT,
            modifiers: Vec::new(),
        }
    }
}

/// Item facts by namespaced item name.
#[derive(Debug, Default)]
pub struct ItemTable {
    items: HashMap<String, Item>,
}

impl ItemTable {
    /// Loads every `<name>.json` in the component report directory.
    pub fn load(directory: &Path) -> Result<Self, ItemTableError> {
        let io = |error| ItemTableError::Io(directory.to_path_buf(), error);
        let mut items = HashMap::new();
        for entry in std::fs::read_dir(directory).map_err(io)? {
            let path = entry.map_err(io)?.path();
            let Some(name) = path
                .extension()
                .filter(|extension| *extension == "json")
                .and(path.file_stem())
                .and_then(|stem| stem.to_str())
            else {
                continue;
            };
            let text = std::fs::read_to_string(&path)
                .map_err(|error| ItemTableError::Io(path.clone(), error))?;
            let item =
                parse_item(&text).map_err(|what| ItemTableError::Malformed(path.clone(), what))?;
            items.insert(format!("minecraft:{name}"), item);
        }
        if items.is_empty() {
            return Err(ItemTableError::Empty(directory.to_path_buf()));
        }
        Ok(Self { items })
    }

    /// The stack size of `item`, accepting names with or without the
    /// `minecraft:` namespace; `None` for an unknown item.
    pub fn max_stack(&self, item: &str) -> Option<u16> {
        self.lookup(item).map(|item| item.max_stack)
    }

    /// The key of the name that the client shows for `item`.
    pub fn title(&self, item: &str) -> &str {
        self.lookup(item).map_or("", |item| &item.title)
    }

    /// The color of the name of `item`.
    pub fn color(&self, item: &str) -> &'static str {
        self.lookup(item).map_or("white", |item| item.color)
    }

    /// The durability (`minecraft:max_damage`) of `item`, if it can take damage.
    pub fn max_damage(&self, item: &str) -> Option<u32> {
        self.lookup(item)?.max_damage
    }

    /// Where `item` is worn by players, if it is.
    pub fn worn(&self, item: &str) -> Option<Worn> {
        self.items.get(item)?.worn
    }

    /// What `item` sounds like when somebody puts it on.
    pub fn equip_sound(&self, item: &str) -> &str {
        let own = self
            .items
            .get(item)
            .and_then(|data| data.equip_sound.as_deref());
        own.unwrap_or(EQUIP_SOUND)
    }

    /// The `minecraft:tool` component of `item`, if it is a tool.
    pub fn tool(&self, item: &str) -> Option<&ToolInfo> {
        self.lookup(item)?.tool.as_ref()
    }

    /// The `minecraft:food` component of `item`, if it is food.
    pub fn food(&self, item: &str) -> Option<FoodInfo> {
        self.lookup(item)?.food
    }

    /// The `minecraft:consumable` component of `item`, if it can be consumed.
    pub fn consumable(&self, item: &str) -> Option<&ConsumableInfo> {
        self.lookup(item)?.consumable.as_ref()
    }

    /// What `item` changes about who holds or wears it.
    pub fn modifiers(&self, item: &str) -> &[ItemModifier] {
        self.lookup(item).map_or(&[], |item| &item.modifiers)
    }

    /// How `item` stops blows, if it does.
    pub fn blocking(&self, item: &str) -> Option<&BlockingInfo> {
        self.lookup(item)?.blocking.as_ref()
    }

    /// Ticks for which a blow with `item` takes a shield down.
    pub fn disables_blocking(&self, item: &str) -> u64 {
        self.lookup(item).map_or(0, |item| item.disables_blocking)
    }

    /// What a blow with `item` wears it.
    pub fn wear_of_blow(&self, item: &str) -> u32 {
        self.lookup(item).map_or(0, |item| item.wear_of_blow)
    }

    /// Whether hits wear `item` when somebody has it on.
    pub fn wears_when_hit(&self, item: &str) -> bool {
        self.lookup(item).is_some_and(|item| item.wears_when_hit)
    }

    /// Ticks until somebody who used `item` can use it again (`minecraft:use_cooldown`).
    pub fn use_cooldown(&self, item: &str) -> u64 {
        self.lookup(item).map_or(0, |item| item.use_cooldown)
    }

    /// The item left behind when consuming `item` (`minecraft:use_remainder`),
    /// such as `minecraft:bowl` or `minecraft:glass_bottle`.
    pub fn use_remainder(&self, item: &str) -> Option<&str> {
        self.lookup(item)?.use_remainder.as_deref()
    }

    /// Every item that burns, with its burn time and speed providers.
    pub fn cooking_fuels(&self) -> impl Iterator<Item = (&str, (&str, &str))> {
        self.items.iter().filter_map(|(name, item)| {
            let (time, speed) = item.cooking_fuel.as_ref()?;
            Some((name.as_str(), (time.as_str(), speed.as_str())))
        })
    }

    /// A table with one fuel item, for tests.
    #[cfg(test)]
    pub fn with_cooking_fuel(name: &str, time: &str, speed: &str) -> Self {
        let item = Item {
            cooking_fuel: Some((time.to_owned(), speed.to_owned())),
            ..Item::with_stack(64)
        };
        Self {
            items: HashMap::from([(name.to_owned(), item)]),
        }
    }

    /// How an attack or punch with `item` swings; an empty hand or an
    /// unknown item swings with the default.
    pub fn attack_animation(&self, item: Option<&str>) -> SwingAnimation {
        item.and_then(|item| self.lookup(item))
            .map_or(SwingAnimation::DEFAULT, |item| item.attack_animation)
    }

    /// How using or placing `item` swings; an empty hand or an unknown item
    /// swings with the default.
    pub fn interact_animation(&self, item: Option<&str>) -> SwingAnimation {
        item.and_then(|item| self.lookup(item))
            .map_or(SwingAnimation::DEFAULT, |item| item.interact_animation)
    }

    fn lookup(&self, item: &str) -> Option<&Item> {
        match item.split_once(':') {
            Some(_) => self.items.get(item),
            None => self.items.get(&format!("minecraft:{item}")),
        }
    }

    /// A table for tests from item reports, each without its folder and ending.
    #[cfg(test)]
    pub fn from_reports(reports: &[(&str, &str)]) -> Self {
        let read = |(name, text): &(&str, &str)| {
            let item = parse_item(text).expect("an item report");
            (format!("minecraft:{name}"), item)
        };
        Self {
            items: reports.iter().map(read).collect(),
        }
    }

    /// Builds a table from `(name, size)` pairs, for tests.
    #[cfg(test)]
    pub fn from_pairs(pairs: &[(&str, u16)]) -> Self {
        Self {
            items: pairs
                .iter()
                .map(|(name, max_stack)| {
                    let item = Item::with_stack(*max_stack);
                    ((*name).to_owned(), item)
                })
                .collect(),
        }
    }

    /// Builds a table from `(name, max_stack, max_damage)` triples, for tests.
    #[cfg(test)]
    pub fn from_damage_triples(triples: &[(&str, u16, Option<u32>)]) -> Self {
        Self {
            items: triples
                .iter()
                .map(|(name, max_stack, max_damage)| {
                    let item = Item {
                        max_damage: *max_damage,
                        ..Item::with_stack(*max_stack)
                    };
                    ((*name).to_owned(), item)
                })
                .collect(),
        }
    }
}

fn parse_tool(tool: &serde_json::Value) -> Option<ToolInfo> {
    let mut rules = Vec::new();
    if let Some(arr) = tool.get("rules").and_then(serde_json::Value::as_array) {
        for r in arr {
            let blocks = match r.get("blocks")? {
                serde_json::Value::String(s) => {
                    if let Some(tag) = s.strip_prefix('#') {
                        BlockSelector::Tag(tag.to_owned())
                    } else {
                        BlockSelector::Blocks(vec![s.clone()])
                    }
                }
                serde_json::Value::Array(list) => BlockSelector::Blocks(
                    list.iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(str::to_owned)
                        .collect(),
                ),
                _ => continue,
            };
            let speed = r
                .get("speed")
                .and_then(serde_json::Value::as_f64)
                .map(|v| v as f32);
            let correct_for_drops = r
                .get("correct_for_drops")
                .and_then(serde_json::Value::as_bool);
            rules.push(ToolRule {
                blocks,
                speed,
                correct_for_drops,
            });
        }
    }
    let default_mining_speed = tool
        .get("default_mining_speed")
        .and_then(serde_json::Value::as_f64)
        .map_or(1.0, |v| v as f32);
    let damage_per_block = tool
        .get("damage_per_block")
        .and_then(serde_json::Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(1);
    let can_destroy_blocks_in_creative = tool
        .get("can_destroy_blocks_in_creative")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    Some(ToolInfo {
        rules,
        default_mining_speed,
        damage_per_block,
        can_destroy_blocks_in_creative,
    })
}

fn parse_food(food: &serde_json::Value) -> Option<FoodInfo> {
    let nutrition = u32::try_from(food.get("nutrition")?.as_u64()?).ok()?;
    let saturation = food.get("saturation")?.as_f64()? as f32;
    let can_always_eat = food
        .get("can_always_eat")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    Some(FoodInfo {
        nutrition,
        saturation,
        can_always_eat,
    })
}

fn parse_consumable(cons: &serde_json::Value) -> ConsumableInfo {
    let seconds = cons
        .get("consume_seconds")
        .and_then(serde_json::Value::as_f64)
        .map_or(DEFAULT_CONSUME_SECONDS, |v| v as f32);
    let consume_ticks = (seconds * TICKS_PER_SECOND).round().max(0.0) as u32;
    let animation = cons
        .get("animation")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("eat")
        .to_owned();
    let sound = cons
        .get("sound")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("minecraft:entity.generic.eat")
        .to_owned();
    let has_consume_particles = cons
        .get("has_consume_particles")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    let on_consume = cons
        .get("on_consume_effects")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(OnConsume::parse)
        .collect();
    ConsumableInfo {
        consume_ticks,
        animation,
        sound,
        has_consume_particles,
        on_consume,
    }
}

/// What an item that blocks blows does, from `minecraft:blocks_attacks`.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockingInfo {
    /// Ticks from raising it to the first blow it stops.
    pub delay_ticks: u64,
    pub sound: Option<String>,
    /// Heard when somebody knocks it down.
    pub disabled_sound: Option<String>,
    /// A weaker blow does not wear it; a stronger one by `wear_base` and
    /// `wear_factor` for each point of damage.
    pub wear_threshold: f32,
    pub wear_base: f32,
    pub wear_factor: f32,
}

impl BlockingInfo {
    /// How much a blow of `damage` wears it.
    pub fn wear(&self, damage: f32) -> u32 {
        if damage < self.wear_threshold {
            return 0;
        }
        (self.wear_base + self.wear_factor * damage).floor() as u32
    }
}

/// Ticks of a time in seconds; reports round some of them.
fn ticks(value: &serde_json::Value, key: &str) -> u64 {
    let seconds = value.get(key).and_then(serde_json::Value::as_f64);
    (seconds.unwrap_or(0.0) * 20.0).round().max(0.0) as u64
}

fn parse_blocking(value: &serde_json::Value) -> BlockingInfo {
    let text = |key| value.get(key)?.as_str().map(str::to_owned);
    let wear = value.get("item_damage");
    let part = |key, normal: f32| {
        let part = wear.and_then(|wear| wear.get(key)?.as_f64());
        part.map_or(normal, |part| part as f32)
    };
    BlockingInfo {
        delay_ticks: ticks(value, "block_delay_seconds"),
        sound: text("block_sound"),
        disabled_sound: text("disabled_sound"),
        wear_threshold: part("threshold", 1.0),
        wear_base: part("base", 0.0),
        wear_factor: part("factor", 1.0),
    }
}

/// Reads one item report; the error names the component that is missing
/// or malformed.
/// The modifiers of an item. Those of attributes that RustMC does not read and
/// those for animals (`body`) are left out.
fn parse_modifiers(components: &serde_json::Value) -> Vec<ItemModifier> {
    let list = components
        .get("minecraft:attribute_modifiers")
        .and_then(serde_json::Value::as_array);
    list.into_iter()
        .flatten()
        .filter_map(|modifier| {
            let text = |key| modifier.get(key).and_then(serde_json::Value::as_str);
            let slot = match text("slot")? {
                "mainhand" => None,
                name => Some(EquipmentSlot::from_name(name)?),
            };
            Some(ItemModifier {
                attribute: Attribute::named(text("type")?)?,
                modifier: Modifier {
                    id: text("id")?.to_owned().into(),
                    amount: modifier.get("amount")?.as_f64()?,
                    operation: Operation::named(text("operation")?)?,
                    passing: true,
                },
                slot,
            })
        })
        .collect()
}

fn parse_item(text: &str) -> Result<Item, &'static str> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| "JSON")?;
    let components = value.get("components").ok_or("components")?;
    let max_stack = components
        .get("minecraft:max_stack_size")
        .and_then(serde_json::Value::as_u64)
        .and_then(|size| u16::try_from(size).ok())
        .filter(|size| *size > 0)
        .ok_or("max_stack_size")?;
    let title = components
        .get("minecraft:item_name")
        .and_then(|name| name.get("translate"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    // Those without a potion in them have a name of their own.
    let is_empty = components.get("minecraft:potion_contents").is_some();
    let title = if is_empty {
        format!("{title}.effect.empty")
    } else {
        title.to_owned()
    };
    let rarity = components.get("minecraft:rarity");
    let color = match rarity.and_then(serde_json::Value::as_str) {
        Some("uncommon") => "yellow",
        Some("rare") => "aqua",
        Some("epic") => "light_purple",
        _ => "white",
    };
    let max_damage = components
        .get("minecraft:max_damage")
        .and_then(serde_json::Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .filter(|v| *v > 0);
    let worn = components.get("minecraft:equippable").and_then(|worn| {
        Some(Worn {
            slot: EquipmentSlot::from_name(worn.get("slot")?.as_str()?)?,
            by_use: worn.get("swappable").and_then(serde_json::Value::as_bool) != Some(false),
        })
    });
    let equip_sound = components
        .get("minecraft:equippable")
        .and_then(|worn| worn.get("equip_sound")?.as_str())
        .map(Box::from);
    let tool = components.get("minecraft:tool").and_then(parse_tool);
    let food = components.get("minecraft:food").and_then(parse_food);
    let consumable = components.get("minecraft:consumable").map(parse_consumable);
    let blocking = components
        .get("minecraft:blocks_attacks")
        .map(parse_blocking);
    let disables_blocking = components
        .get("minecraft:weapon")
        .map_or(0, |weapon| ticks(weapon, "disable_blocking_for_seconds"));
    let wear_of_blow = components.get("minecraft:weapon").map_or(0, |weapon| {
        let wear = weapon.get("item_damage_per_attack");
        wear.and_then(serde_json::Value::as_u64)
            .and_then(|wear| u32::try_from(wear).ok())
            .unwrap_or(1)
    });
    let wears_when_hit = components
        .get("minecraft:equippable")
        .and_then(|worn| worn.get("damage_on_hurt"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    let use_remainder = components
        .get("minecraft:use_remainder")
        .and_then(|r| r.get("id"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let use_cooldown = components
        .get("minecraft:use_cooldown")
        .map_or(0, |cooldown| ticks(cooldown, "seconds"));
    let cooking_fuel = components.get("minecraft:cooking_fuel").and_then(|fuel| {
        let provider = |key| fuel.get(key)?.as_str().map(str::to_owned);
        Some((provider("burn_time")?, provider("speed_multiplier")?))
    });
    let attack_animation = SwingAnimation::parse(components.get("minecraft:attack_animation"))
        .ok_or("attack_animation")?;
    let interact_animation = SwingAnimation::parse(components.get("minecraft:interact_animation"))
        .ok_or("interact_animation")?;
    Ok(Item {
        title,
        color,
        max_stack,
        max_damage,
        worn,
        equip_sound,
        tool,
        food,
        consumable,
        blocking,
        disables_blocking,
        wear_of_blow,
        wears_when_hit,
        use_remainder,
        use_cooldown,
        cooking_fuel,
        attack_animation,
        interact_animation,
        modifiers: parse_modifiers(components),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_stack_size_component_and_rejects_reports_without_it() {
        let size = |text| parse_item(text).ok().map(|item| item.max_stack);
        assert_eq!(
            size(r#"{"components":{"minecraft:max_stack_size":16}}"#),
            Some(16)
        );
        assert_eq!(size(r#"{"components":{}}"#), None);
        assert_eq!(
            size(r#"{"components":{"minecraft:max_stack_size":0}}"#),
            None
        );
        assert_eq!(size("not json"), None);
    }

    #[test]
    fn reads_where_an_item_is_worn_and_its_sound() {
        let sound = |equippable: &str| {
            let text = format!(
                r#"{{"components":{{"minecraft:max_stack_size":1,"minecraft:equippable":{equippable}}}}}"#
            );
            parse_item(&text).expect("item").equip_sound
        };
        let iron = sound(r#"{"slot":"head","equip_sound":"minecraft:item.armor.equip_iron"}"#);
        assert_eq!(iron.as_deref(), Some("minecraft:item.armor.equip_iron"));
        assert_eq!(sound(r#"{"slot":"offhand"}"#), None);
        let worn = |equippable: &str| {
            let text = format!(
                r#"{{"components":{{"minecraft:max_stack_size":1,"minecraft:equippable":{equippable}}}}}"#
            );
            parse_item(&text).expect("item").worn
        };
        assert_eq!(
            worn(r#"{"slot":"head"}"#),
            Some(Worn {
                slot: EquipmentSlot::Head,
                by_use: true
            })
        );
        assert_eq!(
            worn(r#"{"slot":"offhand","swappable":false}"#),
            Some(Worn {
                slot: EquipmentSlot::OffHand,
                by_use: false
            })
        );
        assert_eq!(worn(r#"{"slot":"saddle"}"#), None, "not for players");
    }

    #[test]
    fn names_resolve_with_or_without_the_namespace() {
        let table = ItemTable::from_pairs(&[("minecraft:diamond_sword", 1)]);
        assert_eq!(table.max_stack("diamond_sword"), Some(1));
        assert_eq!(table.max_stack("minecraft:diamond_sword"), Some(1));
        assert_eq!(table.max_stack("minecraft:unknown"), None);
    }

    #[test]
    fn a_shield_wears_as_on_the_official_server() {
        let shield = parse_item(
            r#"{"components":{"minecraft:max_stack_size":1,"minecraft:blocks_attacks":{
                "block_delay_seconds":0.25,"item_damage":{"base":1.0,"factor":1.0,"threshold":3.0}}}}"#,
        );
        let shield = shield.unwrap().blocking.unwrap();
        assert_eq!(shield.delay_ticks, 5);
        for (damage, wear) in [(2.9, 0), (3.0, 4), (3.5, 4), (4.0, 5), (7.6, 8), (12.0, 13)] {
            assert_eq!(shield.wear(damage), wear, "{damage}");
        }
        let axe = r#"{"components":{"minecraft:max_stack_size":1,
            "minecraft:weapon":{"disable_blocking_for_seconds":5.0}}}"#;
        assert_eq!(parse_item(axe).unwrap().disables_blocking, 100);
    }

    #[test]
    fn loads_a_report_directory() {
        let dir = std::env::temp_dir().join(format!("rustmc-items-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(
            dir.join("ender_pearl.json"),
            r#"{"components":{"minecraft:max_stack_size":16}}"#,
        )
        .expect("write");
        std::fs::write(dir.join("notes.txt"), "ignored").expect("write");
        let table = ItemTable::load(&dir).expect("load");
        assert_eq!(table.max_stack("ender_pearl"), Some(16));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn swing_animations_come_from_the_item_report() {
        let item = |components: &str| {
            parse_item(&format!(
                r#"{{"components":{{"minecraft:max_stack_size":1{components}}}}}"#
            ))
        };
        // Every item but the spears has empty components: the default.
        let plain = item(r#","minecraft:attack_animation":{},"minecraft:interact_animation":{}"#)
            .expect("plain");
        assert_eq!(plain.attack_animation, SwingAnimation::DEFAULT);
        assert_eq!(plain.interact_animation, SwingAnimation::DEFAULT);
        // The official iron spear report; measured as type 2 for 19 ticks.
        let spear =
            item(r#","minecraft:attack_animation":{"duration":19,"type":"stab"}"#).expect("spear");
        assert_eq!(
            spear.attack_animation,
            SwingAnimation {
                kind: 2,
                duration: 19
            }
        );
        assert_eq!(spear.interact_animation, SwingAnimation::DEFAULT);
        // A type RustMC has no wire id for is a load error, not a guess.
        assert_eq!(
            item(r#","minecraft:attack_animation":{"type":"spin"}"#).err(),
            Some("attack_animation")
        );
    }

    #[test]
    fn effects_and_modifiers_are_read_from_the_report() {
        let report = r#"{"components":{"minecraft:max_stack_size":1,
            "minecraft:attack_animation":{},"minecraft:interact_animation":{},
            "minecraft:consumable":{"on_consume_effects":[
                {"type":"minecraft:apply_effects","probability":0.8,"effects":[
                    {"id":"minecraft:poison","amplifier":1,"duration":1200,"show_icon":true},
                    {"id":"minecraft:not_there","duration":5}]},
                {"type":"minecraft:remove_effects","effects":"minecraft:poison"},
                {"type":"minecraft:clear_all_effects"},
                {"type":"minecraft:teleport_randomly"},
                {"type":"minecraft:play_sound","sound":"minecraft:a"},
                {"type":"minecraft:not_there"}]},
            "minecraft:use_cooldown":{"seconds":1.0},
            "minecraft:attribute_modifiers":[
                {"type":"minecraft:armor","amount":8.0,"id":"minecraft:armor.chestplate",
                 "operation":"add_value","slot":"chest"},
                {"type":"minecraft:armor","amount":8.0,"id":"minecraft:armor.body",
                 "operation":"add_value","slot":"body"},
                {"type":"minecraft:not_there","amount":8.0,"id":"a:b",
                 "operation":"add_value","slot":"mainhand"}]}}"#;
        let item = parse_item(report).expect("item");
        let poison = Effect {
            strength: 1,
            left: Some(1200),
            look: Look::FULL,
        };
        assert_eq!(item.use_cooldown, 20);
        assert_eq!(
            item.consumable.expect("consumable").on_consume,
            [
                OnConsume::Give {
                    effects: vec![(EffectKind::Poison, poison)],
                    chance: 0.8
                },
                OnConsume::Take(EffectKind::Poison),
                OnConsume::TakeAll,
                OnConsume::Teleport(8.0),
                OnConsume::Play("minecraft:a".to_owned()),
            ]
        );
        let [armor] = &item.modifiers[..] else {
            panic!("one modifier: {:?}", item.modifiers);
        };
        assert_eq!(armor.attribute, Attribute::Armor);
        assert_eq!(armor.modifier.amount, 8.0);
        assert_eq!(armor.slot, Some(EquipmentSlot::Chest));
    }
}
