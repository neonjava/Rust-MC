//! Bone meal, hoes, shovels and heavy feet: how players and mobs change what
//! grows.
//!
//! Why: without a hoe there is no farmland and so no farm, and bone meal is
//! what players make from the bones of skeletons.
//!
//! Measured on the official Java 26.3 server (docs/provenance/growing.md):
//! - Bone meal ages wheat, carrots, potatoes and stems by two to five, other
//!   plants by one. Beetroot takes it three times in four, saplings 45 times
//!   in 100, mushrooms 40 times. It is used up even if such a chance fails.
//! - On grass RustMC makes 128 tries, which leaves as many plants as there. Each eighth of them walks one step further
//!   from the block, a try ends where there is no grass below it, and every
//!   eighth plant is a flower of the biome.
//! - A hoe or shovel works on the top and sides of ground with air above it.
//! - Who falls on farmland tramples it with the chance of the height minus half
//!   a block. Small mobs do not (minecraft.wiki `Farmland`,
//!   revision 3842639).
//!
//! Done: everything above.
//! TODO: bone meal on nylium, netherrack, glow lichen, dripleaves, rooted dirt,
//! sea pickles, corals, nether fungi and the climbing vines of the Nether; axes
//! that strip logs; dispensers.
//!
//! Sources: as above; the chances of bone meal from minecraft.wiki `Bone Meal`,
//! revision 3874640; the flowers are those that the official tag
//! `can_spawn_from_bone_meal` names and the biome lists.

use super::{Pos, down, number, older, up, value};
use crate::discovery_java::actions::UseItemOn;
use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::server::game::appearance::Hand;
use crate::server::game::falling::split_state;
use crate::server::game::game_rules::GameRule;
use crate::server::game::reach::within_reach;
use crate::server::game::use_block::block_centre;
use crate::server::join::GameMode;
use crate::server::placement::Face;

/// World event: the green sparks of bone meal, and how many.
const EVENT_BONE_MEAL: i32 = 1505;
const SPARKS: i32 = 15;
/// Steps that bone meal ages a crop by: two to five.
const LEAST_STEPS: u8 = 2;
const MORE_STEPS: u32 = 4;
/// Beetroot takes bone meal but once in this many times.
const BEETROOT_MISSES: u32 = 4;
/// Times in 100 that bone meal helps a sapling or makes a mushroom huge.
const SAPLING_LUCK: u32 = 45;
const MUSHROOM_LUCK: u32 = 40;
/// Tries to put something on grass, and how many go as far as each other.
const GRASS_TRIES: u32 = 128;
const TRIES_PER_STEP: u32 = 16;
/// One in this many plants on grass is a flower.
const FLOWER_SHARE: u32 = 8;
/// Short grass met again gets tall once in this many times.
const TALL_GRASS_CHANCE: u32 = 10;
/// Of nine steps on grass, one goes up as well and one down.
const SLOPE_CHANCE: u32 = 9;
/// Falling further than this may trample farmland.
const SAFE_STEP: f64 = 0.5;
/// Mobs that take up less room, in cubic blocks, do not trample.
const HEAVY: f64 = 0.512;
const FULL_PETALS: u8 = 4;
const OLDEST_CROP: u8 = 7;
const RIPE_PROPAGULE: u8 = 4;

impl Game {
    /// Uses bone meal, a hoe, a shovel or something that lights fires on the
    /// clicked block. Returns whether
    /// it did anything; the click is acknowledged then.
    pub(in crate::server::game) fn tend(
        &mut self,
        id: ConnectionId,
        action: &UseItemOn,
        slot: u8,
        face: Face,
    ) -> bool {
        let Some(player) = self.players.get(&id) else {
            return false;
        };
        let survival = player.game_mode == GameMode::Survival;
        if !(survival || player.game_mode == GameMode::Creative)
            || !within_reach(
                player.position,
                player.sneaking,
                player.block_range(),
                action.pos,
            )
        {
            return false;
        }
        let Some(item) = player.inventory.get_slot(slot).map(|s| s.item().to_owned()) else {
            return false;
        };
        let done = if item == "minecraft:bone_meal" {
            self.feed(action.pos, face)
        } else if item.ends_with("_hoe") {
            self.till(id, action.pos, face)
        } else if item.ends_with("_shovel") {
            self.flatten(id, action.pos, face)
        } else if matches!(
            item.as_str(),
            "minecraft:flint_and_steel" | "minecraft:fire_charge"
        ) {
            self.light_by_hand(id, action.pos, face, &item)
        } else {
            false
        };
        if !done {
            return false;
        }
        if let Some(player) = self.players.get_mut(&id) {
            player.acknowledge(action.sequence);
        }
        if survival {
            if matches!(
                item.as_str(),
                "minecraft:bone_meal" | "minecraft:fire_charge"
            ) {
                if let Some(player) = self.players.get_mut(&id) {
                    let before = player.slots();
                    // The slot was just read, so there is one to take.
                    let _ = player.inventory.consume(slot, 1);
                    player.sync_changed_slots(&before, &self.ids, &self.dynamic_ids);
                }
            } else {
                self.wear_item(id, slot, 1);
            }
        }
        if let Some(hand) = Hand::from_protocol(action.hand) {
            self.broadcast_use_swing(id, hand);
        }
        true
    }

    fn till(&mut self, id: ConnectionId, pos: Pos, face: Face) -> bool {
        let name = self.name_at(pos);
        let rooted = name == "minecraft:rooted_dirt";
        if !rooted && (face == Face::Down || !self.is_air_at(up(pos))) {
            return false;
        }
        let tilled = if rooted || name == "minecraft:coarse_dirt" {
            "minecraft:dirt"
        } else if self
            .block_tags
            .contains("minecraft:turns_into_farmland", name)
        {
            "minecraft:farmland[moisture=0]"
        } else {
            return false;
        };
        if !self.put(pos, tilled) {
            return false;
        }
        if rooted {
            self.spawn_loot("minecraft:hanging_roots", 1, face.step(pos));
        }
        self.sound_of_work(id, pos, "minecraft:item.hoe.till");
        true
    }

    fn flatten(&mut self, id: ConnectionId, pos: Pos, face: Face) -> bool {
        let flattens = face != Face::Down
            && self.is_air_at(up(pos))
            && self
                .block_tags
                .contains("minecraft:turns_into_dirt_path", self.name_at(pos))
            && self.put(pos, "minecraft:dirt_path");
        if flattens {
            self.sound_of_work(id, pos, "minecraft:item.shovel.flatten");
        }
        flattens
    }

    /// The sound of a tool for all but its user, whose client plays it itself.
    fn sound_of_work(&mut self, id: ConnectionId, pos: Pos, sound: &str) {
        self.play_sound_at(sound, block_centre(pos), 1.0, 1.0, Some(id));
    }

    /// Gives bone meal to what grows at `pos`; false when it is of no use.
    fn feed(&mut self, pos: Pos, face: Face) -> bool {
        let Some(key) = self.key_at(pos).map(str::to_owned) else {
            return false;
        };
        if !self.feed_plant(pos, &key) && !self.sow_sea_grass(pos, face) {
            return false;
        }
        self.broadcast_level_event(EVENT_BONE_MEAL, pos, SPARKS, false);
        true
    }

    pub(super) fn feed_plant(&mut self, pos: Pos, key: &str) -> bool {
        let base = split_state(key).0;
        let name = base.strip_prefix("minecraft:").unwrap_or(base);
        let age = number(key, "age").unwrap_or(0);
        match name {
            "wheat" | "carrots" | "potatoes" | "melon_stem" | "pumpkin_stem"
                if age < OLDEST_CROP =>
            {
                let more = LEAST_STEPS + self.random.next_int_bounded(MORE_STEPS) as u8;
                self.grow_older(pos, key, more.min(OLDEST_CROP - age));
            }
            "beetroots" if age < 3 => {
                if !self.once_in(BEETROOT_MISSES) {
                    self.grow_older(pos, key, 1);
                }
            }
            "torchflower_crop" if age == 1 => {
                self.put(pos, "minecraft:torchflower");
            }
            "torchflower_crop" => self.grow_older(pos, key, 1),
            "pitcher_crop" => return self.feed_pitcher(pos, key),
            "sweet_berry_bush" if age < 3 => self.grow_older(pos, key, 1),
            "cocoa" if age < 2 => self.grow_older(pos, key, 1),
            "mangrove_propagule" if value(key, "hanging") == Some("true") => {
                if age >= RIPE_PROPAGULE {
                    return false;
                }
                self.grow_older(pos, key, 1);
            }
            "azalea" | "flowering_azalea" => {
                if self.random.next_int_bounded(100) < SAPLING_LUCK {
                    self.grow_tree(pos, "minecraft:azalea");
                }
            }
            "mangrove_propagule" => self.feed_sapling(pos, key),
            _ if name.ends_with("_sapling") && name != "bamboo_sapling" => {
                self.feed_sapling(pos, key);
            }
            "brown_mushroom" | "red_mushroom" => {
                if self.random.next_int_bounded(100) < MUSHROOM_LUCK {
                    self.plant(&format!("huge_{name}"), pos, &[pos]);
                }
            }
            "bamboo" | "bamboo_sapling" => return self.feed_bamboo(pos),
            "kelp" | "kelp_plant" => return self.feed_kelp(pos),
            "cave_vines" | "cave_vines_plant" if value(key, "berries") == Some("false") => {
                self.put(pos, &super::changed(key, &[("berries", "true")]));
            }
            "short_grass" | "fern" => {
                if !self.is_air_at(up(pos)) {
                    return false;
                }
                self.put_tall_grass(pos, name);
            }
            "short_dry_grass" => {
                self.put(pos, "minecraft:tall_dry_grass");
            }
            "sunflower" | "lilac" | "rose_bush" | "peony" => self.spawn_loot(base, 1, pos),
            "pink_petals" | "wildflowers" => {
                let petals = number(key, "flower_amount").unwrap_or(FULL_PETALS);
                if petals < FULL_PETALS {
                    let more = (petals + 1).to_string();
                    self.put(pos, &super::changed(key, &[("flower_amount", &more)]));
                } else {
                    self.spawn_loot(base, 1, pos);
                }
            }
            "bush" | "firefly_bush" => return self.spread_bush(pos, key),
            "grass_block" if self.is_air_at(up(pos)) => self.sow_grass(up(pos)),
            "moss_block" | "pale_moss_block" if self.is_air_at(up(pos)) => {
                let patch = name.trim_end_matches("_block");
                self.plant(&format!("{patch}_patch_bonemeal"), up(pos), &[]);
            }
            _ => return false,
        }
        true
    }

    fn grow_older(&mut self, pos: Pos, key: &str, by: u8) {
        if let Some(grown) = older(key, by) {
            self.put(pos, &grown);
        }
    }

    fn feed_sapling(&mut self, pos: Pos, key: &str) {
        if self.random.next_int_bounded(100) < SAPLING_LUCK {
            self.ripen_sapling(pos, key);
        }
    }

    fn feed_pitcher(&mut self, pos: Pos, key: &str) -> bool {
        let lower = if value(key, "half") == Some("upper") {
            down(pos)
        } else {
            pos
        };
        match self.key_at(lower).map(str::to_owned) {
            Some(key) => self.raise_pitcher(lower, &key),
            None => false,
        }
    }

    /// Bamboo grows by one or two blocks at its top, whichever part was fed.
    fn feed_bamboo(&mut self, pos: Pos) -> bool {
        let (mut top, height) = self.bamboo_around(pos);
        let more = 1 + self.random.next_int_bounded(2) as usize;
        let mut grew = false;
        for height in (height..super::tall::HIGHEST_BAMBOO).take(more) {
            let ended = self.key_at(top).and_then(|key| value(key, "stage")) == Some("1");
            if ended || !self.is_air_at(up(top)) {
                break;
            }
            self.raise_bamboo(top, height);
            top = up(top);
            grew = true;
        }
        grew
    }

    fn feed_kelp(&mut self, pos: Pos) -> bool {
        let mut tip = pos;
        while self.name_at(tip) == "minecraft:kelp_plant" {
            tip = up(tip);
        }
        match self.key_at(tip).map(str::to_owned) {
            Some(key) if split_state(&key).0 == "minecraft:kelp" => {
                self.move_tip(tip, &key, &super::tall::KELP)
            }
            _ => false,
        }
    }

    fn put_tall_grass(&mut self, pos: Pos, short: &str) {
        let tall = if short == "fern" {
            "large_fern"
        } else {
            "tall_grass"
        };
        self.put(pos, &format!("minecraft:{tall}[half=lower]"));
        self.put(up(pos), &format!("minecraft:{tall}[half=upper]"));
    }

    /// A bush makes another on a free place right beside it.
    fn spread_bush(&mut self, (x, y, z): Pos, key: &str) -> bool {
        let mut free: Vec<Pos> = [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .iter()
            .map(|(dx, dz)| (x + dx, y, z + dz))
            .filter(|at| self.is_air_at(*at) && self.holds_grass(down(*at)))
            .collect();
        if free.is_empty() {
            return false;
        }
        let chosen = self.random.next_int_bounded(free.len() as u32) as usize;
        self.put(free.swap_remove(chosen), key)
    }

    fn holds_grass(&self, ground: Pos) -> bool {
        self.block_tags
            .contains("minecraft:supports_vegetation", self.name_at(ground))
    }

    /// A step of a walk over ground that may slope.
    fn wander(&mut self, (x, y, z): Pos) -> Pos {
        let mut side = || self.random.next_int_bounded(3) as i32 - 1;
        let (dx, dz) = (side(), side());
        let dy = match self.random.next_int_bounded(SLOPE_CHANCE) {
            0 => 1,
            1 => -1,
            _ => 0,
        };
        (x + dx, y + dy, z + dz)
    }

    /// Covers the grass around `start`, the block above the one that was fed,
    /// with grass and flowers.
    fn sow_grass(&mut self, start: Pos) {
        for number in 0..GRASS_TRIES {
            let mut at = start;
            let mut walks = true;
            for _ in 0..number / TRIES_PER_STEP {
                at = self.wander(at);
                walks =
                    self.name_at(down(at)) == "minecraft:grass_block" && !self.covers_ground(at);
                if !walks {
                    break;
                }
            }
            if !walks {
                continue;
            }
            match self.name_at(at) {
                "minecraft:short_grass" => {
                    if self.once_in(TALL_GRASS_CHANCE) && self.is_air_at(up(at)) {
                        self.put_tall_grass(at, "short_grass");
                    }
                }
                "minecraft:air" => {
                    let flower = self
                        .once_in(FLOWER_SHARE)
                        .then(|| self.flower_of(at))
                        .flatten();
                    match flower {
                        Some(flower) => {
                            self.plant(&flower, at, &[]);
                        }
                        None => {
                            self.put(at, "minecraft:short_grass");
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Whether the block at `at` is a full one, which ends a walk over grass.
    fn covers_ground(&self, at: Pos) -> bool {
        self.key_at(at)
            .is_none_or(|key| crate::server::placement::is_full_block(key, &self.block_tags))
    }

    /// One of the flowers that bone meal brings out in the biome at `pos`.
    fn flower_of(&mut self, (x, y, z): Pos) -> Option<String> {
        let biome = self
            .store
            .column((x.div_euclid(16), z.div_euclid(16)))?
            .biome_at(x, y, z)?;
        let flowers = self.store.planted()?.flowers(biome);
        let count = u32::try_from(flowers.len()).ok().filter(|n| *n > 0)?;
        let chosen = self.random.next_int_bounded(count) as usize;
        flowers.get(chosen).cloned()
    }

    /// Bone meal on ground under still water, which grows sea grass there.
    fn sow_sea_grass(&mut self, pos: Pos, face: Face) -> bool {
        let start = up(pos);
        if face != Face::Up || !self.takes_sea_grass(start) {
            return false;
        }
        for number in 0..GRASS_TRIES {
            let mut at = start;
            for _ in 0..number / TRIES_PER_STEP {
                at = self.wander(at);
            }
            if self.takes_sea_grass(at) {
                self.put(at, "minecraft:seagrass");
            } else if self.name_at(at) == "minecraft:seagrass"
                && self.is_still_water(up(at))
                && self.once_in(TALL_GRASS_CHANCE)
            {
                self.put(at, "minecraft:tall_seagrass[half=lower]");
                self.put(up(at), "minecraft:tall_seagrass[half=upper]");
            }
        }
        true
    }

    /// Whether `pos` is still water over ground that sea grass can stand on.
    fn takes_sea_grass(&self, pos: Pos) -> bool {
        self.is_still_water(pos)
            && self.key_at(down(pos)).is_some_and(|ground| {
                crate::server::placement::is_full_block(ground, &self.block_tags)
                    && !self
                        .block_tags
                        .contains("minecraft:cannot_support_seagrass", split_state(ground).0)
            })
    }

    /// Turns the farmland under someone who fell `height` blocks into dirt, by
    /// chance. `room` is what a mob takes up, in cubic blocks.
    pub(in crate::server::game) fn trample(
        &mut self,
        feet: [f64; 3],
        height: f64,
        room: Option<f64>,
    ) {
        if height <= SAFE_STEP || room.is_some_and(|room| room <= HEAVY) {
            return;
        }
        if room.is_some() && !self.game_rules.is_on(GameRule::MobGriefing) {
            return;
        }
        // Farmland is a little lower than a full block.
        let at = (
            feet[0].floor() as i32,
            (feet[1] - super::FARMLAND_DEPTH).floor() as i32,
            feet[2].floor() as i32,
        );
        if self.name_at(at) == "minecraft:farmland"
            && self.random.next_double() < height - SAFE_STEP
        {
            self.put(at, "minecraft:dirt");
        }
    }
}
