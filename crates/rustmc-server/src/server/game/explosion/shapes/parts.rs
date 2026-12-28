//! Blocks that are narrow or made of several parts.
//!
//! Why: players walk under a bed, stand in a cauldron and squeeze past a chest. A server that
//! takes such blocks for whole ones sends them back, one that takes them for open ones lets them
//! walk through.
//! Done: every block whose boxes do not depend on its place in the world.
//! TODO: bamboo, dripstone and sulfur spikes, which stand a little aside by a rule of their
//! place; shulker boxes while they open.
//!
//! Sources: players that felt their way around each block on the official Java 26.3 server
//! (docs/provenance/movement-checks.md).

use super::{Cuboid, PARTS, property};

/// Half the width of a block, in parts.
const HALF: f64 = PARTS / 2.0;

/// A box around the middle of the cell that is twice `half` wide.
fn post(half: f64, bottom: f64, top: f64) -> Cuboid {
    let (near, far) = (HALF - half, HALF + half);
    Cuboid::new([near, bottom, near], [far, top, far])
}

/// A box around the line through the middle toward `facing`, twice `half` wide, that begins
/// and ends so many parts from the side behind it.
fn along(facing: &str, half: f64, [from, to]: [f64; 2]) -> Cuboid {
    let (near, far) = (HALF - half, HALF + half);
    match facing {
        "up" => post(half, from, to),
        "down" => post(half, PARTS - to, PARTS - from),
        _ => Cuboid::new([near, near, PARTS - to], [far, far, PARTS - from]).turned(facing),
    }
}

/// The boxes of the block `name` if it has some of its own. Without a box it stops nobody.
pub(super) fn parts(name: &str, properties: &str) -> Option<Vec<Cuboid>> {
    let value = |name: &str| property(properties, name).unwrap_or_default();
    let count = |name: &str| value(name).parse::<f64>().unwrap_or(0.0);
    let facing = value("facing");
    let boxes = if name.ends_with("anvil") {
        let turned = |from, to| Cuboid::new(from, to).turned(facing);
        vec![
            turned([2.0, 0.0, 2.0], [14.0, 4.0, 14.0]),
            turned([4.0, 4.0, 3.0], [12.0, 5.0, 13.0]),
            turned([6.0, 5.0, 4.0], [10.0, 10.0, 12.0]),
            turned([3.0, 10.0, 0.0], [13.0, PARTS, PARTS]),
        ]
    } else if name.ends_with("_wall_head") || name.ends_with("_wall_skull") {
        let wide = if name.starts_with("piglin") { 5.0 } else { 4.0 };
        let near = HALF - wide;
        let head = Cuboid::new([near, 4.0, HALF], [PARTS - near, 12.0, PARTS]);
        vec![head.turned(facing)]
    } else if name.ends_with("_head") && name != "piston_head" || name.ends_with("_skull") {
        let wide = if name.starts_with("piglin") { 5.0 } else { 4.0 };
        vec![post(wide, 0.0, 8.0)]
    } else if name.ends_with("cauldron") {
        cauldron()
    } else if name.ends_with("chest") {
        vec![chest(name, value("type"), facing)]
    } else if name.ends_with("candle_cake") {
        vec![post(7.0, 0.0, 8.0), post(1.0, 8.0, 14.0)]
    } else if name.ends_with("candle") {
        vec![match value("candles") {
            "2" => Cuboid::new([5.0, 0.0, 6.0], [11.0, 6.0, 9.0]),
            "3" => Cuboid::new([5.0, 0.0, 6.0], [10.0, 6.0, 11.0]),
            "4" => Cuboid::new([5.0, 0.0, 5.0], [11.0, 6.0, 10.0]),
            _ => post(1.0, 0.0, 6.0),
        }]
    } else if name.ends_with("_chain") {
        let line = match value("axis") {
            "x" => "east",
            "z" => "north",
            _ => "up",
        };
        vec![along(line, 1.5, [0.0, PARTS])]
    } else if name.ends_with("lightning_rod") || name == "end_rod" {
        vec![along(facing, 2.0, [0.0, PARTS])]
    } else if name.ends_with("copper_golem_statue") {
        vec![post(5.0, 0.0, 14.0)]
    } else if name.ends_with("_shelf") {
        vec![along(facing, HALF, [0.0, 5.0])]
    } else if name.ends_with("_bed") && name != "straw_bed" {
        bed(facing, value("part"))
    } else {
        return rare(name, properties, &value, &count);
    };
    Some(boxes)
}

/// The boxes of blocks that are the only ones of their kind.
fn rare<'a>(
    name: &str,
    properties: &str,
    value: &impl Fn(&str) -> &'a str,
    count: &impl Fn(&str) -> f64,
) -> Option<Vec<Cuboid>> {
    let facing = value("facing");
    Some(match name {
        "amethyst_cluster" => vec![along(facing, 5.0, [0.0, 7.0])],
        "large_amethyst_bud" => vec![along(facing, 5.0, [0.0, 5.0])],
        "medium_amethyst_bud" => vec![along(facing, 5.0, [0.0, 4.0])],
        "small_amethyst_bud" => vec![along(facing, 4.0, [0.0, 3.0])],
        "azalea" | "flowering_azalea" => {
            vec![post(HALF, HALF, PARTS), post(2.0, 0.0, HALF)]
        }
        "bell" => bell(value("attachment"), facing),
        "big_dripleaf" => {
            let whole = |top| vec![Cuboid::new([0.0, 11.0, 0.0], [PARTS, top, PARTS])];
            match value("tilt") {
                "full" => Vec::new(),
                "partial" => whole(13.0),
                _ => whole(15.0),
            }
        }
        "brewing_stand" => vec![post(7.0, 0.0, 2.0), post(1.0, 2.0, 14.0)],
        "cake" => {
            let eaten = 1.0 + 2.0 * count("bites");
            vec![Cuboid::new([eaten, 0.0, 1.0], [15.0, 8.0, 15.0])]
        }
        "chorus_plant" => {
            let mut boxes = vec![post(5.0, 3.0, 13.0)];
            for side in ["north", "east", "south", "west", "up", "down"] {
                if value(side) == "true" {
                    boxes.push(along(side, 5.0, [13.0, PARTS]));
                }
            }
            boxes
        }
        "cocoa" => {
            let (half, bottom, end) = match value("age") {
                "0" => (2.0, 7.0, 5.0),
                "1" => (3.0, 5.0, 7.0),
                _ => (4.0, 3.0, 9.0),
            };
            let pod = Cuboid::new([HALF - half, bottom, 1.0], [HALF + half, 12.0, end]);
            vec![pod.turned(facing)]
        }
        "composter" => {
            let mut boxes = rim(0.0);
            boxes.push(post(HALF, 0.0, 2.0));
            boxes
        }
        "conduit" => vec![post(3.0, 5.0, 11.0)],
        "decorated_pot" | "dragon_egg" => vec![post(7.0, 0.0, PARTS)],
        "dried_ghast" => vec![post(5.0, 0.0, 10.0)],
        "end_portal_frame" => {
            let mut boxes = vec![post(HALF, 0.0, 13.0)];
            if value("eye") == "true" {
                boxes.push(post(4.0, 13.0, PARTS));
            }
            boxes
        }
        "grindstone" => grindstone(value("face"), facing),
        "heavy_core" => vec![post(4.0, 0.0, 8.0)],
        "honey_block" => vec![post(7.0, 0.0, 15.0)],
        "hopper" => hopper(facing),
        "lectern" => vec![post(HALF, 0.0, 2.0), post(4.0, 2.0, 14.0)],
        "lily_pad" => vec![post(7.0, 0.0, 1.5)],
        "pale_moss_carpet" if value("bottom") == "false" => Vec::new(),
        "piston" | "sticky_piston" if value("extended") == "true" => {
            vec![along(facing, HALF, [0.0, 12.0])]
        }
        "piston_head" => {
            // The rod reaches into the block of the piston itself.
            let begin = if value("short") == "true" { 0.0 } else { -4.0 };
            vec![
                along(facing, HALF, [12.0, PARTS]),
                along(facing, 2.0, [begin, 12.0]),
            ]
        }
        "pitcher_crop" if value("half") == "lower" => {
            // It stands on farmland, which is a part lower.
            vec![match value("age") {
                "0" => post(3.0, -1.0, 3.0),
                _ => post(5.0, -1.0, 5.0),
            }]
        }
        "sea_pickle" => vec![match value("pickles") {
            "1" => post(2.0, 0.0, 6.0),
            "2" => post(5.0, 0.0, 6.0),
            "3" => post(6.0, 0.0, 6.0),
            _ => post(6.0, 0.0, 7.0),
        }],
        "shelf_mushroom" => {
            let at_wall = |half, bottom, begin, top| {
                let (near, far) = (HALF - half, HALF + half);
                Cuboid::new([near, bottom, begin], [far, top, PARTS]).turned(facing)
            };
            match value("age") {
                "0" => vec![at_wall(5.0, 8.0, 9.0, 11.0)],
                _ => vec![at_wall(7.0, 8.0, 6.0, 11.0), at_wall(4.0, 6.0, 10.0, 8.0)],
            }
        }
        "sniffer_egg" => vec![Cuboid::new([1.0, 0.0, 2.0], [15.0, PARTS, 14.0])],
        "straw_bed" => {
            let mut boxes = vec![post(HALF, 0.0, 4.0)];
            if value("part") == "head" {
                let pillow = Cuboid::new([0.0, 4.0, 0.0], [PARTS, 5.0, HALF]);
                boxes.push(pillow.turned(facing));
            }
            boxes
        }
        "turtle_egg" => vec![match property(properties, "eggs") {
            Some("1") => Cuboid::new([3.0, 0.0, 3.0], [12.0, 7.0, 12.0]),
            _ => post(7.0, 0.0, 7.0),
        }],
        _ => return None,
    })
}

/// A chest, which reaches its other half if it has one.
fn chest(name: &str, half: &str, facing: &str) -> Cuboid {
    let (left, right) = match half {
        "left" if name != "ender_chest" => (1.0, PARTS),
        "right" if name != "ender_chest" => (0.0, PARTS - 1.0),
        _ => (1.0, PARTS - 1.0),
    };
    Cuboid::new([left, 0.0, 1.0], [right, 14.0, PARTS - 1.0]).turned(facing)
}

/// The mattress and the two legs at the end of the bed.
fn bed(facing: &str, part: &str) -> Vec<Cuboid> {
    let end = if part == "head" { 0.0 } else { 13.0 };
    let leg = |x| Cuboid::new([x, 0.0, end], [x + 3.0, 3.0, end + 3.0]).turned(facing);
    vec![post(HALF, 3.0, 9.0), leg(0.0), leg(13.0)]
}

/// Four walls, 2 parts thick, from `bottom` to the top of the cell.
fn rim(bottom: f64) -> Vec<Cuboid> {
    ["north", "east", "south", "west"]
        .map(|side| Cuboid::new([0.0, bottom, 0.0], [PARTS, PARTS, 2.0]).turned(side))
        .to_vec()
}

fn cauldron() -> Vec<Cuboid> {
    let mut boxes = rim(3.0);
    boxes.push(post(HALF, 3.0, 4.0));
    // Each foot is a corner without its inner part.
    for side in ["north", "east", "south", "west"] {
        boxes.push(Cuboid::new([0.0, 0.0, 0.0], [4.0, 3.0, 2.0]).turned(side));
        boxes.push(Cuboid::new([0.0, 0.0, 2.0], [2.0, 3.0, 4.0]).turned(side));
    }
    boxes
}

/// A bowl on a funnel, and the pipe where it lets items out.
fn hopper(facing: &str) -> Vec<Cuboid> {
    let mut boxes = rim(10.0);
    boxes.push(post(HALF, 10.0, 11.0));
    boxes.push(post(4.0, 4.0, 10.0));
    boxes.push(if facing == "down" {
        post(2.0, 0.0, 4.0)
    } else {
        Cuboid::new([6.0, 4.0, 0.0], [10.0, 8.0, 4.0]).turned(facing)
    });
    boxes
}

fn bell(attachment: &str, facing: &str) -> Vec<Cuboid> {
    if attachment == "floor" {
        return vec![Cuboid::new([0.0, 0.0, 4.0], [PARTS, PARTS, 12.0]).turned(facing)];
    }
    let holder = match attachment {
        "ceiling" => post(1.0, 13.0, PARTS),
        "double_wall" => Cuboid::new([7.0, 13.0, 0.0], [9.0, 15.0, PARTS]).turned(facing),
        _ => Cuboid::new([7.0, 13.0, 0.0], [9.0, 15.0, 13.0]).turned(facing),
    };
    vec![post(4.0, 4.0, 6.0), post(3.0, 6.0, 13.0), holder]
}

/// The wheel, and on both sides of it a bearing and a leg.
fn grindstone(face: &str, facing: &str) -> Vec<Cuboid> {
    // Drawn for a wheel on the ground that turns about the line from west to east.
    let standing = [
        ([4.0, 4.0, 2.0], [12.0, 16.0, 14.0]),
        ([2.0, 7.0, 5.0], [4.0, 13.0, 11.0]),
        ([12.0, 7.0, 5.0], [14.0, 13.0, 11.0]),
        ([2.0, 0.0, 6.0], [4.0, 7.0, 10.0]),
        ([12.0, 0.0, 6.0], [14.0, 7.0, 10.0]),
    ];
    let placed = |(from, to): ([f64; 3], [f64; 3])| match face {
        "ceiling" => Cuboid::new(
            [from[0], PARTS - to[1], from[2]],
            [to[0], PARTS - from[1], to[2]],
        ),
        // Its foot is at the wall behind it.
        "wall" => Cuboid::new(
            [from[0], from[2], PARTS - to[1]],
            [to[0], to[2], PARTS - from[1]],
        ),
        _ => Cuboid::new(from, to),
    };
    standing.map(|part| placed(part).turned(facing)).to_vec()
}
