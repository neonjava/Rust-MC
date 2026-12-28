//! What blocks do when a player clicks them, apart from doors, switches, signs and beds.
//!
//! Why: a click on a repeater sets its delay and a click on a table opens it. Neither puts the
//! block in the hand beside it, as they would if nothing took the click.
//! Done: delays, modes, daylight detectors, notes with their instruments, cakes, poses of
//! statues, flower pots, bells, dots of dust, redstone ore that lights up, dragon eggs that
//! flee.
//! TODO: the menus of [`has_menu`] and what lecterns, pots, shelves and bookshelves store: they
//! only take the click. Candles on cakes, plants in composters.
//! Sources: clicks by one player beside another on the official Java 26.3 server
//! (docs/provenance/blocks.md).

use std::sync::Arc;

use super::Game;
use super::blocks::MAIN_HAND;
use super::chests::block_event_packet;
use super::eating::apply_food_values;
use super::use_block::{block_centre, prop, split_state, with_props};
use crate::discovery_java::actions::UseItemOn;
use crate::item::ItemStack;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::join::GameMode;
use crate::server::placement::{self, Face};
use crate::server::world::view::chunk_of_block;
use crate::storage::players::FULL_FOOD;
use crate::vanilla::feature::BlockTags;
use crate::world::inventory::OFF_HAND_SLOT;

type Pos = (i32, i32, i32);

/// `SoundSource.RECORDS` in clientbound `Sound Effect`.
const SOUND_SOURCE_RECORDS: u32 = 2;
const NOTE_VOLUME: f32 = 3.0;
/// Notes a block can play, and the one that sounds as recorded.
const NOTES: u8 = 25;
const MIDDLE_NOTE: f32 = 12.0;
const NOTES_PER_OCTAVE: f32 = 12.0;
const COMPARATOR_VOLUME: f32 = 0.3;
const COMPARE_PITCH: f32 = 0.5;
const SUBTRACT_PITCH: f32 = 0.55;
const BELL_VOLUME: f32 = 2.0;
/// Bells ring only for clicks below their beam, by the height in the block.
const BELL_TOP: f32 = 0.8124;
/// The block event that swings a bell; its value is the side.
const BELL_SWINGS: u8 = 1;
const LONGEST_DELAY: u8 = 4;
/// Bites until a cake is gone.
const CAKE_BITES: u8 = 7;
const CAKE_FOOD: u32 = 2;
const CAKE_SATURATION: f32 = 0.4;
/// The poses of a statue, each followed by the next.
const POSES: [&str; 4] = ["standing", "sitting", "running", "star"];
/// How far a dragon egg flees, to the sides and up and down, and how often it looks for a place.
const FLIGHT: u32 = 16;
const FLIGHT_UP: u32 = 8;
const FLIGHT_TRIES: usize = 1000;
const SIDES_OF_DUST: [&str; 4] = ["east", "north", "south", "west"];

/// Whether a click on `name` opens a menu.
fn has_menu(name: &str, tags: &BlockTags) -> bool {
    matches!(
        name,
        "beacon"
            | "brewing_stand"
            | "cartography_table"
            | "crafter"
            | "dispenser"
            | "dropper"
            | "enchanting_table"
            | "ender_chest"
            | "grindstone"
            | "hopper"
            | "loom"
            | "smithing_table"
            | "stonecutter"
    ) || tags.contains("minecraft:anvil", &format!("minecraft:{name}"))
        || tags.contains("minecraft:shulker_boxes", &format!("minecraft:{name}"))
}

/// The sound of a note block with this instrument; heads speak for themselves.
fn note_sound(instrument: &str) -> Option<String> {
    let imitated = match instrument {
        // It plays what the head was given, which a plain one was not.
        "custom_head" => return None,
        "dragon" => "ender_dragon",
        "creeper" | "piglin" | "skeleton" | "wither_skeleton" | "zombie" => instrument,
        _ => return Some(format!("minecraft:block.note_block.{instrument}")),
    };
    Some(format!("minecraft:block.note_block.imitate.{imitated}"))
}

/// Whether a bell on `attachment` rings when it is hit from `side`.
fn rings(attachment: &str, facing: &str, side: Face) -> bool {
    let is_along = matches!(facing, "north" | "south") == matches!(side, Face::North | Face::South);
    side.is_horizontal()
        && match attachment {
            "floor" => is_along,
            "ceiling" => true,
            _ => !is_along,
        }
}

impl Game {
    /// Lets the clicked block `key` react. Returns whether it took the click; it is acknowledged
    /// then, and nothing is placed.
    pub(super) fn try_click_block(
        &mut self,
        id: ConnectionId,
        action: &UseItemOn,
        key: &str,
    ) -> bool {
        let pos = action.pos;
        let (base, props) = split_state(key);
        let name = base.strip_prefix("minecraft:").unwrap_or(base);
        let face = Face::from_protocol(action.face);
        let is_front = || prop(props, "facing") == face.map(Face::as_str);
        // Who may not build cannot set anything either.
        let builds = self.players.get(&id).is_some_and(|player| {
            matches!(player.game_mode, GameMode::Survival | GameMode::Creative)
        });
        let set = |changes: &[(&str, &str)]| with_props(base, props, changes);
        let is_taken = match name {
            // Only operators set the level of a light.
            "lectern" | "decorated_pot" | "light" => true,
            "chiseled_bookshelf" => is_front(),
            _ if name.ends_with("_shelf") => is_front(),
            _ if has_menu(name, &self.block_tags) => true,
            "repeater" if builds => {
                let delay = prop(props, "delay").and_then(|delay| delay.parse::<u8>().ok());
                let next = delay.map_or(1, |delay| delay % LONGEST_DELAY + 1);
                self.put(pos, &set(&[("delay", &next.to_string())]))
            }
            "comparator" if builds => {
                let (mode, pitch) = match prop(props, "mode") {
                    Some("compare") => ("subtract", SUBTRACT_PITCH),
                    _ => ("compare", COMPARE_PITCH),
                };
                let sound = "minecraft:block.comparator.click";
                self.play_block_sound(sound, pos, COMPARATOR_VOLUME, pitch, Some(id));
                self.put(pos, &set(&[("mode", mode)]))
            }
            "daylight_detector" if builds => {
                let inverted = prop(props, "inverted") == Some("false");
                let inverted = if inverted { "true" } else { "false" };
                self.put(pos, &set(&[("inverted", inverted), ("power", "0")]))
            }
            "note_block" => {
                let note = prop(props, "note").and_then(|note| note.parse::<u8>().ok());
                let next = (note.unwrap_or_default() + 1) % NOTES;
                self.put(pos, &set(&[("note", &next.to_string())]));
                self.play_note(pos);
                true
            }
            "redstone_wire" if builds => self.turn_dust(pos, base, props),
            "cake" => self.bite_cake(id, pos, props),
            "bell" => self.ring_bell(action, props),
            "dragon_egg" => {
                self.chase_egg(pos, key);
                true
            }
            "flower_pot" => self.fill_pot(id, action, None),
            _ if name.starts_with("potted_") => self.fill_pot(id, action, Some(name)),
            _ if name.ends_with("copper_golem_statue") => {
                let pose = prop(props, "copper_golem_pose");
                let now = POSES.iter().position(|known| Some(*known) == pose);
                let next = POSES[now.map_or(0, |now| (now + 1) % POSES.len())];
                let sound = "minecraft:entity.copper_golem_become_statue";
                self.play_block_sound(sound, pos, 1.0, 1.0, None);
                self.put(pos, &set(&[("copper_golem_pose", next)]))
            }
            _ => {
                self.light_ore(pos, key);
                false
            }
        };
        if is_taken && let Some(player) = self.players.get_mut(&id) {
            player.acknowledge(action.sequence);
        }
        is_taken
    }

    /// Lets the block at `pos` react to the first blow of somebody who digs it.
    pub(super) fn hit_block(&mut self, pos: Pos) {
        let Some(key) = self.key_at(pos).map(str::to_owned) else {
            return;
        };
        match split_state(&key).0 {
            "minecraft:note_block" => self.play_note(pos),
            "minecraft:dragon_egg" => self.chase_egg(pos, &key),
            _ => self.light_ore(pos, &key),
        }
    }

    /// Lights the redstone ore `key` at `pos`; it goes out again by chance.
    pub(super) fn light_ore(&mut self, pos: Pos, key: &str) {
        let (base, props) = split_state(key);
        if base.ends_with("redstone_ore") && prop(props, "lit") == Some("false") {
            self.put(pos, &with_props(base, props, &[("lit", "true")]));
        }
    }

    /// Plays the note of the block at `pos`, unless something on it muffles it.
    pub(super) fn play_note(&mut self, pos: Pos) {
        let Some(key) = self.key_at(pos).map(str::to_owned) else {
            return;
        };
        let (base, props) = split_state(&key);
        let instrument = prop(props, "instrument").unwrap_or("harp");
        let is_head = !self.is_air_at(Face::Up.step(pos));
        let sound = note_sound(instrument);
        let imitates = sound.as_ref().is_none_or(|name| name.contains("imitate"));
        if is_head && !imitates {
            return;
        }
        self.block_event(pos, base, 0, 0);
        let note = prop(props, "note").and_then(|note| note.parse::<u8>().ok());
        let pitch = if imitates {
            1.0
        } else {
            ((f32::from(note.unwrap_or_default()) - MIDDLE_NOTE) / NOTES_PER_OCTAVE).exp2()
        };
        if let Some(sound) = sound {
            let source = SOUND_SOURCE_RECORDS;
            self.play_sound_from(source, &sound, block_centre(pos), NOTE_VOLUME, pitch, None);
        }
    }

    /// Tells everyone who sees `pos` what the block there does.
    fn block_event(&self, pos: Pos, block: &str, event: u8, value: u8) {
        let Some(block) = self.ids.block_id(block) else {
            return;
        };
        let packet = Arc::new(block_event_packet(pos, event, value, block));
        let chunk = chunk_of_block(pos);
        for player in self.players.values() {
            if player.view.has_sent(chunk) {
                player.handle.send(Outgoing::Shared(Arc::clone(&packet)));
            }
        }
    }

    /// Turns a cross of dust into a dot and back. Dust that joins something stays as it is.
    fn turn_dust(&mut self, pos: Pos, base: &str, props: &str) -> bool {
        let all = |wanted: fn(&str) -> bool| {
            let sides = SIDES_OF_DUST.iter();
            sides
                .map(|side| prop(props, side))
                .all(|end| end.is_some_and(wanted))
        };
        let next = if all(|end| end == "none") {
            "side"
        } else if all(|end| end != "none") {
            "none"
        } else {
            return false;
        };
        let before = self.store.block(pos.0, pos.1, pos.2);
        let key = with_props(base, props, &SIDES_OF_DUST.map(|side| (side, next)));
        let Ok(state) = self.source.tables.state(&key) else {
            return false;
        };
        let block_at = |at: Pos| self.store.block(at.0, at.1, at.2);
        let tables = &self.source.tables;
        let shaped = placement::shaped(pos, state.id, tables, &self.block_tags, &block_at);
        Some(shaped) != before && self.set_block(pos, shaped)
    }

    /// Takes a bite for who is hungry, or plays.
    fn bite_cake(&mut self, id: ConnectionId, pos: Pos, props: &str) -> bool {
        let Some(player) = self.players.get_mut(&id) else {
            return false;
        };
        if player.game_mode != GameMode::Creative {
            if player.health.food >= FULL_FOOD {
                return false;
            }
            let (food, full) = (player.health.food, player.health.saturation);
            let (food, full) = apply_food_values(food, full, CAKE_FOOD, CAKE_SATURATION);
            player.health.food = food;
            player.health.saturation = full;
            let packet = player.health.sync_packet();
            player.handle.send(Outgoing::Packet(packet));
        }
        let bites = prop(props, "bites").and_then(|bites| bites.parse::<u8>().ok());
        let next = bites.unwrap_or_default() + 1;
        if next < CAKE_BITES {
            self.put(pos, &format!("minecraft:cake[bites={next}]"))
        } else {
            self.put(pos, "minecraft:air")
        }
    }

    fn ring_bell(&mut self, action: &UseItemOn, props: &str) -> bool {
        let Some(side) = Face::from_protocol(action.face) else {
            return false;
        };
        let attachment = prop(props, "attachment").unwrap_or_default();
        let facing = prop(props, "facing").unwrap_or_default();
        if action.cursor_y > BELL_TOP || !rings(attachment, facing, side) {
            return false;
        }
        let swing = u8::try_from(action.face).unwrap_or_default();
        self.block_event(action.pos, "minecraft:bell", BELL_SWINGS, swing);
        self.play_block_sound(
            "minecraft:block.bell.use",
            action.pos,
            BELL_VOLUME,
            1.0,
            None,
        );
        true
    }

    /// Puts the plant in the hand into an empty pot, or takes out the one in it.
    fn fill_pot(&mut self, id: ConnectionId, action: &UseItemOn, potted: Option<&str>) -> bool {
        let Some(player) = self.players.get(&id) else {
            return false;
        };
        let slot = match action.hand {
            MAIN_HAND => player.inventory.held_slot(),
            _ => OFF_HAND_SLOT,
        };
        let held = player
            .inventory
            .get_slot(slot)
            .map(|stack| stack.item().to_owned());
        let held = held
            .as_deref()
            .and_then(|item| item.strip_prefix("minecraft:"));
        let filled = held.map(|item| format!("minecraft:potted_{}", plant_name(item)));
        let filled = filled.filter(|block| self.source.tables.state(block).is_ok());
        match (filled, potted) {
            (Some(filled), None) => {
                self.put(action.pos, &filled);
                if player_pays(self, id)
                    && let Some(player) = self.players.get_mut(&id)
                {
                    let before = player.slots();
                    // The slot was just read, so there is one to take.
                    let _ = player.inventory.consume(slot, 1);
                    player.sync_changed_slots(&before, &self.ids, &self.dynamic_ids);
                }
            }
            (None, Some(potted)) => {
                let plant = item_name(potted.trim_start_matches("potted_"));
                self.put(action.pos, "minecraft:flower_pot");
                self.hand_over(id, &format!("minecraft:{plant}"), slot);
            }
            _ => {}
        }
        true
    }

    /// Gives one `item` into the empty `slot`, else where there is room, else on the ground.
    fn hand_over(&mut self, id: ConnectionId, item: &str, slot: u8) {
        let max = self.items.max_stack(item).unwrap_or(1);
        let Ok(stack) = ItemStack::try_new(item, 1, max) else {
            return;
        };
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let before = player.slots();
        let is_given = if player.inventory.get_slot(slot).is_none() {
            player.inventory.set_slot(slot, Some(stack.clone())).is_ok()
        } else {
            player.inventory.grant_item(stack.clone()).is_ok()
        };
        player.sync_changed_slots(&before, &self.ids, &self.dynamic_ids);
        let [x, y, z] = player.position;
        if !is_given {
            self.spawn_item(
                stack,
                (x.floor() as i32, y.floor() as i32, z.floor() as i32),
            );
        }
    }

    /// The dragon egg at `pos` flees to a free place near it.
    pub(super) fn chase_egg(&mut self, pos: Pos, key: &str) {
        for _ in 0..FLIGHT_TRIES {
            let mut away = |most: u32| {
                let one = self.random.next_int_bounded(most) as i32;
                one - self.random.next_int_bounded(most) as i32
            };
            let to = (
                pos.0 + away(FLIGHT),
                pos.1 + away(FLIGHT_UP),
                pos.2 + away(FLIGHT),
            );
            // Outside of the loaded world there is no air either.
            if self.is_air_at(to) && self.put(to, key) {
                self.put(pos, "minecraft:air");
                return;
            }
        }
    }
}

/// Whether what the player uses up is gone.
fn player_pays(game: &Game, id: ConnectionId) -> bool {
    let player = game.players.get(&id);
    player.is_some_and(|player| player.game_mode != GameMode::Creative)
}

/// The name in `potted_…` of the plant that `item` is.
fn plant_name(item: &str) -> &str {
    match item {
        "azalea" => "azalea_bush",
        "flowering_azalea" => "flowering_azalea_bush",
        other => other,
    }
}

fn item_name(plant: &str) -> &str {
    match plant {
        "azalea_bush" => "azalea",
        "flowering_azalea_bush" => "flowering_azalea",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::super::fluids::tests::{make_game, set_named, tables_with};
    use super::*;

    #[test]
    fn a_bell_rings_along_its_beam_or_across_a_wall() {
        assert!(rings("floor", "north", Face::South));
        assert!(!rings("floor", "north", Face::East));
        assert!(rings("single_wall", "north", Face::East));
        assert!(!rings("double_wall", "east", Face::West));
        assert!(rings("ceiling", "east", Face::North));
        assert!(!rings("ceiling", "east", Face::Up));
    }

    #[test]
    fn notes_have_the_sound_of_their_instrument_or_head() {
        let name = |instrument| note_sound(instrument);
        assert_eq!(
            name("bass").as_deref(),
            Some("minecraft:block.note_block.bass")
        );
        let dragon = "minecraft:block.note_block.imitate.ender_dragon";
        assert_eq!(name("dragon").as_deref(), Some(dragon));
        assert_eq!(name("custom_head"), None);
    }

    const HERE: Pos = (0, 64, 0);

    /// A world with nothing but `key` at [`HERE`], among the other blocks `names`.
    fn world_with(key: &str, names: &[String]) -> (Game, std::path::PathBuf) {
        let names = names.iter().cloned().chain([key.to_owned()]);
        let (mut game, dir) = make_game(tables_with(names), BlockTags::default(), &[(0, 0)]);
        set_named(&mut game, HERE, key);
        (game, dir)
    }

    fn dust(sides: [&str; 4]) -> String {
        let sides = SIDES_OF_DUST.iter().zip(sides);
        let mut sides: Vec<String> = sides.map(|(side, end)| format!("{side}={end}")).collect();
        sides.insert(2, "power=0".to_owned());
        format!("minecraft:redstone_wire[{}]", sides.join(","))
    }

    #[test]
    fn dust_turns_from_a_cross_to_a_dot_and_back_but_not_a_line() {
        let [cross, dot] = ["side", "none"].map(|end| dust([end; 4]));
        let line = dust(["side", "none", "none", "side"]);
        for (from, to) in [(&cross, &dot), (&dot, &cross), (&line, &line)] {
            let names = [cross.clone(), dot.clone(), line.clone()];
            let (mut game, dir) = world_with("minecraft:beacon", &names);
            let state = game.source.tables.state(from).expect("dust").id;
            game.store.set_block(HERE.0, HERE.1, HERE.2, state);
            let (base, props) = split_state(from);
            assert_eq!(game.turn_dust(HERE, base, props), from != to, "{from}");
            assert_eq!(game.key_at(HERE), Some(to.as_str()));
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_dragon_egg_flees_from_a_blow_to_one_place_near_by() {
        let egg = "minecraft:dragon_egg";
        let (mut game, dir) = world_with(egg, &[]);
        game.hit_block(HERE);
        let (wide, high) = (FLIGHT as i32, FLIGHT_UP as i32);
        let mut found = 0;
        for x in -wide..=wide {
            for z in -wide..=wide {
                for y in -high..=high {
                    let at = (HERE.0 + x, HERE.1 + y, HERE.2 + z);
                    found += u32::from(game.key_at(at) == Some(egg));
                }
            }
        }
        assert_eq!(found, 1, "it is there once");
        assert_ne!(game.key_at(HERE), Some(egg), "and not where it was");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn redstone_ore_lights_up_from_a_blow() {
        let lit = "minecraft:redstone_ore[lit=true]";
        let (mut game, dir) = world_with("minecraft:redstone_ore[lit=false]", &[lit.to_owned()]);
        game.hit_block(HERE);
        assert_eq!(game.key_at(HERE), Some(lit));
        let _ = std::fs::remove_dir_all(dir);
    }
}
