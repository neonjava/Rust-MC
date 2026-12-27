//! What players do for animals: feeding, milking, shearing, dyeing.
//!
//! Why: farms live from it, and everybody around sees and hears it.
//! Done: clicks at animals, with what each player is told of them; food that makes
//! grown animals fall in love and young ones grow; the sparks of a fed young one.
//! TODO: name tags, leads, spawn eggs used on animals, suspicious stew and mooshrooms.
//!
//! Sources: every click with two players near on the official Java 26.3 server
//! (docs/provenance/mob-behaviour.md).

use super::packets::decode_interact;
use super::species::VoiceType;
use super::{
    Animal, AnimalKind, ENTITY_EVENT_LOVE_HEARTS, INTERACT_REACH, LOVE_DURATION_TICKS, Speaker,
    dye_color_of, wool_item_of,
};
use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::server::game::appearance::Hand;
use crate::server::game::blocks::MALFORMED;
use crate::server::game::combat::SoundSource;
use crate::server::game::entity_files::Kept;
use crate::server::game::reach::eye_position;
use crate::server::join::GameMode;
use crate::world::inventory::OFF_HAND_SLOT;

const SHEARS: &str = "minecraft:shears";
const BUCKET: &str = "minecraft:bucket";
/// How long a young animal still has to grow for a fed one to gain a second, how many
/// ticks a second has, and for how long and how often it shows that it was fed.
const TICKS_FED_FOR_A_SECOND: i32 = 200;
const TICKS_PER_SECOND: i32 = 20;
const GLAD_TICKS: u32 = 40;
const GLAD_SPARK_TICKS: u32 = 4;
/// How high above its feet the lowest sparks are.
const SPARKS_FROM: f64 = 0.5;
/// How often a goat is heard when it is fed.
const GOAT_EATS: usize = 2;
/// The most wool of a sheep, and from how high it falls.
const MOST_WOOL: u32 = 3;
const WOOL_FROM: f64 = 1.0;

/// What a click at an animal did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Used {
    Nothing,
    /// The client of who clicked shows it by itself.
    SeenByOthers,
    SeenByAll,
}

/// Who clicks at which animal, and with what.
struct Click<'a> {
    id: ConnectionId,
    slot: u8,
    mode: GameMode,
    entity_id: i32,
    /// Where the animal is.
    at: [f64; 3],
    item: &'a str,
}

impl Game {
    /// Handles `serverbound::INTERACT`: a click at a mob.
    pub(in crate::server::game) fn interact_entity(
        &mut self,
        id: ConnectionId,
        body: &[u8],
    ) -> Result<(), &'static str> {
        let packet = decode_interact(body).ok_or(MALFORMED)?;
        let Some(player) = self.players.get(&id) else {
            return Ok(());
        };
        if player.health.dead || player.game_mode == GameMode::Spectator {
            return Ok(());
        }
        let eye = eye_position(player.position, player.sneaking);
        let (hand, slot) = if packet.hand == 0 {
            (Hand::Main, player.inventory.held_slot())
        } else {
            (Hand::Off, OFF_HAND_SLOT)
        };
        let held = player.inventory.get_slot(slot);
        let held = held.map(|stack| stack.item().to_owned());
        let mode = player.game_mode;
        let entity_id = packet.entity_id;
        let Some(animal) = self.animals.get(&entity_id) else {
            self.use_on_monster(id, slot, entity_id);
            return Ok(());
        };
        if !animal.is_alive() || animal.distance_sq_to_eye(eye) > INTERACT_REACH.powi(2) {
            return Ok(());
        }
        let at = animal.position;
        let click = (slot, held.as_deref());
        let used = self
            .use_on_cat(id, click, entity_id)
            .or_else(|| self.use_on_wolf(id, click, entity_id))
            .or_else(|| self.brush_armadillo(id, click, entity_id))
            .or_else(|| {
                self.care_for(&Click {
                    id,
                    slot,
                    mode,
                    entity_id,
                    at,
                    item: held.as_deref()?,
                })
            });
        match used {
            None | Some(Used::Nothing) => return Ok(()),
            Some(Used::SeenByOthers) => self.show_mob_use(id, hand, false),
            Some(Used::SeenByAll) => self.show_mob_use(id, hand, true),
        }
        if let Some(animal) = self.animals.get(&entity_id) {
            self.entity_work.note(entity_id, animal.chunk());
        }
        Ok(())
    }

    /// What every animal lets players do, or its kind.
    fn care_for(&mut self, click: &Click) -> Option<Used> {
        let animal = self.animals.get(&click.entity_id)?;
        let (kind, is_baby) = (animal.kind, animal.is_baby());
        if kind.is_food(click.item) {
            return self.feed_animal(click);
        }
        match kind {
            AnimalKind::Cow | AnimalKind::Goat if click.item == BUCKET && !is_baby => {
                self.milk(click)
            }
            AnimalKind::Sheep if click.item == SHEARS && !is_baby => self.shear_sheep(click),
            AnimalKind::Sheep => self.dye_sheep(click),
            _ => None,
        }
    }

    /// Lets a grown animal fall in love, or a young one grow.
    fn feed_animal(&mut self, click: &Click) -> Option<Used> {
        let feeder = self.players.get(&click.id)?.profile.uuid;
        let animal = self.animals.get_mut(&click.entity_id)?;
        let is_baby = animal.is_baby();
        let is_ready = animal.breed_cooldown == 0 && animal.in_love_ticks == 0;
        if animal.is_rolled_up() || !is_baby && !is_ready {
            return None;
        }
        if is_baby {
            animal.age += -animal.age / TICKS_FED_FOR_A_SECOND * TICKS_PER_SECOND;
            animal.glad_ticks = GLAD_TICKS;
        } else {
            animal.in_love_ticks = LOVE_DURATION_TICKS;
            if let Some(fox) = &mut animal.fox {
                fox.fed_by = Some(feeder);
            }
        }
        let speaker = (animal.kind, animal.voice_type, is_baby);
        self.hear_eating(click.entity_id, click.at, speaker);
        if click.mode == GameMode::Survival {
            self.consume_player_slot(click.id, click.slot);
        }
        if is_baby {
            return Some(Used::SeenByOthers);
        }
        self.broadcast_animal_event(click.entity_id, ENTITY_EVENT_LOVE_HEARTS);
        Some(Used::SeenByAll)
    }

    fn milk(&mut self, click: &Click) -> Option<Used> {
        let animal = self.animals.get(&click.entity_id)?;
        let sound = match (animal.kind, animal.voice_type) {
            (AnimalKind::Cow, _) => "minecraft:entity.cow.milk",
            (_, VoiceType::Screaming) => "minecraft:entity.goat.screaming.milk",
            _ => "minecraft:entity.goat.milk",
        };
        let feet = self.players.get(&click.id)?.position;
        // The client of who milks plays it itself.
        let (source, except) = (SoundSource::Players, Some(click.id));
        self.play_sound_to_others(source, feet, sound, [1.0; 2], except);
        self.give_milk_bucket(click.id, click.slot, click.mode == GameMode::Survival);
        Some(Used::SeenByOthers)
    }

    fn shear_sheep(&mut self, click: &Click) -> Option<Used> {
        let sheep = self.animals.get_mut(&click.entity_id)?;
        if sheep.sheared {
            return None;
        }
        (sheep.sheared, sheep.meta_dirty) = (true, true);
        let wool = wool_item_of(sheep.wool_color);
        let sound = "minecraft:entity.sheep.shear";
        let sheep = (click.entity_id, click.at);
        self.play_sound_of(sheep, SoundSource::Players, sound, [1.0; 2]);
        let [x, y, z] = click.at;
        for _ in 0..=self.random.next_int_bounded(MOST_WOOL) {
            self.drop_item_stack(&wool, 1, [x, y + WOOL_FROM, z]);
        }
        if click.mode != GameMode::Creative {
            self.wear_item(click.id, click.slot, 1);
        }
        Some(Used::SeenByAll)
    }

    fn dye_sheep(&mut self, click: &Click) -> Option<Used> {
        let color = dye_color_of(click.item)?;
        let sheep = self.animals.get_mut(&click.entity_id)?;
        if sheep.sheared || sheep.wool_color == color {
            return None;
        }
        (sheep.wool_color, sheep.meta_dirty) = (color, true);
        let sheep = (click.entity_id, click.at);
        let sound = "minecraft:item.dye.use";
        self.play_sound_of(sheep, SoundSource::Players, sound, [1.0; 2]);
        if click.mode == GameMode::Survival {
            self.consume_player_slot(click.id, click.slot);
        }
        Some(Used::SeenByOthers)
    }

    /// Lets it be heard that an animal eats what it is fed; most do so in silence.
    fn hear_eating(&mut self, id: i32, pos: [f64; 3], speaker: Speaker) {
        match speaker.0 {
            AnimalKind::Cat | AnimalKind::Armadillo | AnimalKind::Pig | AnimalKind::Fox => {
                self.play_voice(pos, speaker, "eat");
            }
            AnimalKind::Goat => {
                for _ in 0..GOAT_EATS {
                    let (sound, volume, pitch) = self.voice_for(speaker, "eat");
                    let loud = [volume, pitch];
                    self.play_sound_of((id, pos), SoundSource::Neutral, &sound, loud);
                }
            }
            _ => {}
        }
    }

    /// Lets sparks appear around a young animal that was just fed, one now and then.
    pub(super) fn show_gladness(&mut self, animal: &mut Animal) {
        let left = animal.glad_ticks;
        animal.glad_ticks = left.saturating_sub(1);
        if left == 0 || !left.is_multiple_of(GLAD_SPARK_TICKS) {
            return;
        }
        let (half_width, height) = animal.bounds();
        let mut beside = || (self.random.next_double() * 2.0 - 1.0) * half_width * 2.0;
        let [x, y, z] = animal.position;
        let (x, z) = (x + beside(), z + beside());
        let up = SPARKS_FROM + self.random.next_double() * height;
        self.show_growth([x, y + up, z]);
    }
}

#[cfg(test)]
mod tests;
