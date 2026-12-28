//! What growths and other hanging blocks need in order to stay.
//!
//! Why: vines, corals, chorus plants and the like come down with what they grow on, as on
//! the official server, and cannot be placed where they would not stay.
//! Done: vines, lichen and the other growths that cover several sides of their cell and lose
//! them one by one; dripstone and spikes, chorus, scaffolding, mushrooms, corals, water
//! plants, lily pads, dripleaves, amethyst, bells, cakes and hanging signs.
//! TODO: scaffolding that is too far from its hold drops instead of falling as a block; a
//! bell between two walls does not turn into one on a single wall.
//! Sources: 500,000 pairs of blocks measured on the official Java 26.3 server
//! (docs/provenance/block-support.md); the official block tags.

use std::collections::BTreeMap;

use super::support::SIDES;
use super::surfaces::{Grip, holds, is_air, is_solid};
use super::{BlockPos, Face, parse_state_key};
use crate::chunk_adapter::RegistryTables;
use crate::server::game::resting_height;
use crate::vanilla::feature::BlockTags;

type Props<'a> = BTreeMap<&'a str, &'a str>;

/// The sides of its cell that a growth can cover, by the name of the property.
pub(super) const COVERED: [(&str, Face); 6] = [
    ("down", Face::Down),
    ("up", Face::Up),
    ("north", Face::North),
    ("south", Face::South),
    ("west", Face::West),
    ("east", Face::East),
];
/// Whole blocks that let light through, apart from the tags for glass and shulker boxes.
const CLEAR_BLOCKS: [&str; 13] = [
    "barrier",
    "beacon",
    "frosted_ice",
    "ice",
    "mangrove_roots",
    "piston_head",
    "scaffolding",
    "slime_block",
    "spawner",
    "test_instance_block",
    "trial_spawner",
    "vault",
    "azalea",
];
/// What breaks a tick after its hold is gone, so that a column goes one block after the other.
/// Everything else goes at once.
const BREAKS_LATER: [&str; 19] = [
    "bamboo",
    "bamboo_sapling",
    "big_dripleaf_stem",
    "cactus",
    "cave_vines",
    "cave_vines_plant",
    "chorus_flower",
    "chorus_plant",
    "kelp",
    "kelp_plant",
    "pale_hanging_moss",
    "pointed_dripstone",
    "scaffolding",
    "sugar_cane",
    "sulfur_spike",
    "twisting_vines",
    "twisting_vines_plant",
    "weeping_vines",
    "weeping_vines_plant",
];
/// How far scaffolding reaches sideways from where it stands.
const SCAFFOLD_REACH: u8 = 6;

/// Whether the block `key` breaks or falls some time after its hold is gone.
pub fn breaks_later(key: &str) -> bool {
    BREAKS_LATER.contains(&short(parse_state_key(key).0))
}

/// Whether the block `key` hangs from a ceiling, so that it falls as a block without it.
pub fn hangs(key: &str) -> bool {
    key.contains("vertical_direction=down")
}

/// The blocks around one that may lose its hold.
pub(super) struct Around<'a, F> {
    pub pos: BlockPos,
    pub tables: &'a RegistryTables,
    pub tags: &'a BlockTags,
    pub block_at: &'a F,
}

impl<'a, F: Fn(BlockPos) -> Option<u32>> Around<'a, F> {
    /// The state at `pos`, if its chunk is loaded.
    pub(super) fn state(&self, pos: BlockPos) -> Option<&'a str> {
        self.tables.state_name((self.block_at)(pos)?)
    }

    pub(super) fn next(&self, side: Face) -> Option<&'a str> {
        self.state(side.step(self.pos))
    }

    /// Whether the block on that side passes `test`. Where nothing is known nothing falls.
    fn is(&self, side: Face, test: impl Fn(&str) -> bool) -> bool {
        self.next(side).is_none_or(test)
    }

    fn is_tagged(&self, side: Face, tag: &str) -> bool {
        self.is(side, |key| self.tags.contains(tag, parse_state_key(key).0))
    }

    fn grips(&self, side: Face, grip: Grip) -> bool {
        self.is(side, |key| holds(key, side.opposite(), grip, self.tags))
    }

    /// Whether the block on that side is `name`, given without `minecraft:`.
    fn is_named(&self, side: Face, name: &str) -> bool {
        self.is(side, |key| short(key) == name)
    }

    /// Whether lichen and vines can cover this side: leaves carry them as well.
    fn carries(&self, side: Face) -> bool {
        self.grips(side, Grip::Whole) || self.is_tagged(side, "minecraft:leaves")
    }

    /// Whether vines keep the side `name` of their cell.
    fn keeps_vine(&self, name: &str, side: Face) -> bool {
        match side {
            // They ask for the top of the block above, not for its underside.
            Face::Up => {
                self.is(side, |key| holds(key, Face::Up, Grip::Whole, self.tags))
                    || self.is_tagged(side, "minecraft:leaves")
            }
            _ => {
                self.carries(side)
                    || self.is(Face::Up, |key| {
                        short(key) == "vine" && parse_state_key(key).1.get(name) == Some(&"true")
                    })
            }
        }
    }

    pub(super) fn keeps(&self, growth: &str, name: &str, side: Face) -> bool {
        if growth == "vine" {
            self.keeps_vine(name, side)
        } else {
            self.carries(side)
        }
    }

    fn holds_chorus_plant(&self) -> bool {
        let grows_on = |key: &str| {
            short(key) == "chorus_plant"
                || self
                    .tags
                    .contains("minecraft:supports_chorus_plant", parse_state_key(key).0)
        };
        let below = Face::Down.step(self.pos);
        let branches_off = SIDES.iter().any(|side| {
            let beside = side.step(self.pos);
            self.is(*side, |key| short(key) == "chorus_plant")
                && self.state(Face::Down.step(beside)).is_none_or(grows_on)
        });
        let is_plant = |key| short(key) == "chorus_plant";
        let is_beside_one = SIDES
            .iter()
            .any(|side| self.next(*side).is_some_and(is_plant));
        let is_between = !self.is(Face::Up, is_air) && !self.is(Face::Down, is_air);
        if is_beside_one && is_between {
            return false;
        }
        branches_off || self.state(below).is_none_or(grows_on)
    }

    fn holds_chorus_flower(&self) -> bool {
        if self.is_named(Face::Down, "chorus_plant")
            || self.is_tagged(Face::Down, "minecraft:supports_chorus_flower")
            || SIDES.iter().any(|side| self.next(*side).is_none())
        {
            return true;
        }
        let plants = SIDES
            .iter()
            .filter(|side| self.is_named(**side, "chorus_plant"));
        let free = SIDES.iter().filter(|side| self.is(**side, is_air));
        self.is(Face::Down, is_air) && plants.count() == 1 && free.count() == SIDES.len() - 1
    }

    fn holds_scaffolding(&self) -> bool {
        let is_near = |side: &Face| {
            self.is(*side, |key| {
                let distance = parse_state_key(key)
                    .1
                    .get("distance")
                    .and_then(|far| far.parse().ok());
                short(key) == "scaffolding" && distance.is_none_or(|far: u8| far < SCAFFOLD_REACH)
            })
        };
        self.grips(Face::Down, Grip::Whole)
            || self.is_named(Face::Down, "scaffolding")
            || SIDES.iter().any(is_near)
    }

    /// Whether still water stands below, which carries what floats.
    fn floats(&self) -> bool {
        self.is(Face::Down, |key| {
            let (block, props) = parse_state_key(key);
            block == "minecraft:water" && props.get("level") == Some(&"0")
                || props.get("waterlogged") == Some(&"true")
                || matches!(
                    short(key),
                    "seagrass" | "tall_seagrass" | "kelp" | "kelp_plant"
                )
        })
    }
}

/// The name of a state without `minecraft:` and properties.
pub(super) fn short(key: &str) -> &str {
    let block = parse_state_key(key).0;
    block.strip_prefix("minecraft:").unwrap_or(block)
}

/// Whether the growth `name` has what it needs around it; `None` for all other blocks.
pub(super) fn holds_growth<F: Fn(BlockPos) -> Option<u32>>(
    name: &str,
    props: &Props,
    around: &Around<'_, F>,
) -> Option<bool> {
    let is = |key: &str, value: &str| props.get(key) == Some(&value);
    let (down, up) = (Face::Down, Face::Up);
    let whole = |side| around.grips(side, Grip::Whole);
    let facing = || match props.get("facing").copied() {
        Some("up") => Some(up),
        Some("down") => Some(down),
        _ => super::support::facing(props),
    };
    Some(match name {
        _ if is_cover(name) => {
            let covered = || COVERED.iter().filter(|(side, _)| is(side, "true"));
            covered().next().is_none()
                || covered().any(|(side, face)| around.keeps(name, side, *face))
        }
        "hanging_roots" => whole(up),
        "spore_blossom" => around.grips(up, Grip::Middle),
        "pale_hanging_moss" => around.carries(up) || around.is_named(up, name),
        "pointed_dripstone" | "sulfur_spike" => {
            let root = if is("vertical_direction", "up") {
                down
            } else {
                up
            };
            whole(root)
                || around.is(root, |key| {
                    let hangs = parse_state_key(key).1.get("vertical_direction").copied();
                    short(key) == name && hangs == props.get("vertical_direction").copied()
                })
        }
        "chorus_plant" => around.holds_chorus_plant(),
        "chorus_flower" => around.holds_chorus_flower(),
        "scaffolding" => around.holds_scaffolding(),
        "brown_mushroom" | "red_mushroom" => {
            around.is(down, |key| is_opaque(key, around.tags))
                || around.is_tagged(down, "minecraft:overrides_mushroom_light_requirement")
        }
        "seagrass" => whole(down) && !around.is_tagged(down, "minecraft:cannot_support_seagrass"),
        "tall_seagrass" if is("half", "lower") => {
            whole(down) && !around.is_tagged(down, "minecraft:cannot_support_seagrass")
        }
        "sea_pickle" => around.is(down, |key| reaches_top(key, around.tags)),
        "lily_pad" => around.floats() || around.is_tagged(down, "minecraft:supports_lily_pad"),
        "frogspawn" => around.floats() || around.is_tagged(down, "minecraft:supports_frogspawn"),
        "leaf_litter" => whole(down),
        "big_dripleaf" => {
            around.is_named(down, "big_dripleaf_stem")
                || around.is_named(down, name)
                || around.is_tagged(down, "minecraft:supports_big_dripleaf")
        }
        "big_dripleaf_stem" => {
            (around.is_named(down, name)
                || around.is_tagged(down, "minecraft:supports_big_dripleaf"))
                && (around.is_named(up, name) || around.is_named(up, "big_dripleaf"))
        }
        "small_dripleaf" if is("half", "lower") => {
            around.is_tagged(down, "minecraft:supports_small_dripleaf")
                || is("waterlogged", "true")
                    && around.is_tagged(down, "minecraft:supports_vegetation")
        }
        "shelf_mushroom" => facing().is_none_or(|face| whole(face.opposite())),
        "bell" => match props.get("attachment").copied() {
            Some("ceiling") => around.grips(up, Grip::Middle),
            Some("single_wall") => facing().is_none_or(whole),
            Some("double_wall") => true,
            _ => whole(down),
        },
        "cake" => around.is(down, |key| is_solid(key, around.tags)),
        _ if name.ends_with("candle_cake") => around.is(down, |key| is_solid(key, around.tags)),
        _ if name.ends_with("amethyst_bud") || name == "amethyst_cluster" => {
            facing().is_none_or(|face| whole(face.opposite()))
        }
        _ if name.ends_with("_coral_wall_fan") => {
            facing().is_none_or(|face| whole(face.opposite()))
        }
        _ if name.ends_with("_coral") || name.ends_with("_coral_fan") => whole(down),
        _ if name.ends_with("_hanging_sign") && !name.ends_with("_wall_hanging_sign") => {
            around.grips(up, Grip::Middle)
        }
        _ => return None,
    })
}

/// Whether a growth covers sides of its cell and can lose them one by one.
pub(super) fn is_cover(name: &str) -> bool {
    matches!(name, "vine" | "glow_lichen" | "sculk_vein" | "resin_clump")
}

/// What is left of the growth `state_key` at `pos` when it lost some of its sides, but not
/// all; `None` if it is whole, or not such a growth.
pub fn torn(
    state_key: &str,
    pos: BlockPos,
    tables: &RegistryTables,
    tags: &BlockTags,
    block_at: &impl Fn(BlockPos) -> Option<u32>,
) -> Option<String> {
    let name = short(state_key);
    if !is_cover(name) || !super::support::can_judge(tags) {
        return None;
    }
    let around = Around {
        pos,
        tables,
        tags,
        block_at,
    };
    let props = parse_state_key(state_key).1;
    let mut left = state_key.to_owned();
    for (side, face) in COVERED {
        if props.get(side) == Some(&"true") && !around.keeps(name, side, face) {
            left = left.replace(&format!("{side}=true"), &format!("{side}=false"));
        }
    }
    (left != state_key && left.contains("=true")).then_some(left)
}

/// Whether `state_key` is a mushroom that needs the dark on the ground `below`.
pub fn needs_dark(state_key: &str, below: Option<&str>, tags: &BlockTags) -> bool {
    matches!(short(state_key), "brown_mushroom" | "red_mushroom")
        && below.is_some_and(|key| {
            let ground = parse_state_key(key).0;
            !tags.contains("minecraft:overrides_mushroom_light_requirement", ground)
        })
}

/// Whether `key` is a whole block that lets no light through. Mushrooms grow on those where it
/// is dark.
pub(super) fn is_opaque(key: &str, tags: &BlockTags) -> bool {
    let (block, props) = parse_state_key(key);
    let name = short(key);
    let is_clear = tags.contains("minecraft:impermeable", block)
        || tags.contains("minecraft:shulker_boxes", block)
        || name.ends_with("copper_grate")
        || CLEAR_BLOCKS.contains(&name);
    let is_part = tags.contains("minecraft:stairs", block)
        || tags.contains("minecraft:slabs", block) && props.get("type") != Some(&"double")
        || tags.contains("minecraft:trapdoors", block);
    !is_clear && !is_part && holds(key, Face::Up, Grip::Whole, tags)
}

/// Whether anything of `key` reaches the top of its cell, where a sea pickle can sit. Mud and
/// soul sand let feet sink in and carry it all the same.
fn reaches_top(key: &str, tags: &BlockTags) -> bool {
    holds(key, Face::Up, Grip::Whole, tags)
        || resting_height(key, tags).is_some_and(|height| height >= 1.0)
}
