//! Server-authoritative eating and drinking: `Use Item` consumption timers,
//! onlooker animation metadata, food/saturation restoration, sounds, and item
//! remainders (`bowl`, `glass_bottle`, `bucket`).
//!
//! Why: the server owns food restoration, item consumption, remainders, and
//! animation broadcast so clients cannot eat instantaneously or duplicate food.
//!
//! Measured rules (official Java 26.3, docs/PROVENANCE.md):
//! - Only items with a `minecraft:consumable` component can be eaten/drunk by
//!   players (fish buckets carry `minecraft:food` without `minecraft:consumable`
//!   and cannot be eaten).
//! - Food items (`minecraft:food`) can be started when `can_always_eat`, when
//!   `food < 20`, or in Creative mode; non-food consumables (`milk_bucket`,
//!   `ominous_bottle`, `potion`) can always be started.
//! - Starting consumption broadcasts `Set Entity Data` (packet 101) LivingEntity
//!   index `8` (Byte): `0x01` (main hand active) or `0x03` (offhand active) to
//!   both actor and viewers. Stopping or finishing clears bit 0 (`0x00` main
//!   hand, `0x02` offhand).
//! - Duration is `round(consume_seconds * 20)` ticks (`32` standard foods, `16`
//!   `dried_kelp`, `40` `honey_bottle`). Others hear `consumable.sound` every 4
//!   ticks once 7/32 of that are over, and when it ends.
//! - On completion:
//!   - Applies `food = min(20, food + nutrition)` and
//!     `saturation = min(food, saturation + food.saturation)`.
//!   - Sends `Entity Event 9` (`FinishUsingItem`) to the actor.
//!   - For foods, plays `consumable.sound` as a neutral sound and
//!     `minecraft:entity.player.burp` to everybody near, the actor included.
//!   - In Survival/Adventure (not Creative), consumes 1 item from the active
//!     hand slot; if `minecraft:use_remainder` is set, places it in-place when
//!     the stack hits 0, or grants it into the inventory (dropping if full) when
//!     items remain.
//! - Cancels immediately (clearing hand-active metadata) on `Player Action`
//!   status `6` (`ShootArrowOrFinishEating`), hotbar slot switch, drop/swap,
//!   item change in the active hand slot, death, Spectator mode, or disconnect.
//!
//! Done: all 40 edible 26.3 foods + 3 drink consumables (`milk_bucket`,
//! `ominous_bottle`, `potion`), exact durations, onlooker animation metadata,
//! sounds, food/saturation updates, remainders (`bowl`, `glass_bottle`,
//! `bucket`), Creative non-consumption, and cancellation on item/slot change.
//!
//! Effects of food, honey and milk come from the item's `on_consume_effects`;
//! suspicious stews and ominous bottles have theirs in the stack. Chorus fruit
//! teleports, and cannot be eaten again for a second.
//! Potions do what `potions.rs` says.
//!
//! Sources: official 26.3 item component reports (`minecraft:food`,
//! `minecraft:consumable`, `minecraft:use_remainder`); direct measurements on
//! the official Java 26.3 server (docs/PROVENANCE.md); minecraft.wiki `Food`,
//! `Java Edition protocol/Entity metadata`, `Java Edition protocol/Packets`
//! (`Set Entity Data`, `Entity Event`, `Sound Effect`).

use super::Game;
use super::combat::SoundSource;
use super::digging::entity_event_packet;
use super::effects::{Effect, EffectKind, Look};
use super::mobs::PLAYER_HALF_WIDTH;
use super::potions::Potion;
use super::using::{InUse, Use};
use crate::item::ItemStack;
use crate::java_packets::play::clientbound;
use crate::net::framing::Packet;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::items::OnConsume;
use crate::server::join::{GameMode, Turn};
use crate::storage::players::FULL_FOOD;

/// The bottle that is drunk.
const POTION: &str = "minecraft:potion";

/// Entity Event status `9`: finished using item (eat/drink completion).
const ENTITY_EVENT_FINISH_USING: u8 = 9;
/// Others hear a bite every so many ticks, once this share of the time is over.
const BITES_EVERY: u32 = 4;
const BITES_FROM: f32 = 0.218_75;
/// How far the pitch of a bite, and of the last one, is off at most.
const BITE_SPREAD: f32 = 0.2;
const LAST_SPREAD: f32 = 0.4;
/// How often a chorus fruit looks for a place, and how somebody vanishes: the `Entity Event`,
/// the `Level Event` with the way there, and what in it stands for no way.
const TELEPORT_TRIES: usize = 16;
const ENTITY_EVENT_VANISHES: u8 = 46;
const LEVEL_EVENT_VANISHES: i32 = 2017;
const NO_WAY: i32 = 127;
const BURP_SOUND: &str = "minecraft:entity.player.burp";

/// Encodes `Entity Event` (packet 34) with status `9` (`FinishUsingItem`).
pub fn finish_using_packet(entity_id: i32) -> Packet {
    let mut body = Vec::with_capacity(5);
    body.extend(entity_id.to_be_bytes());
    body.push(ENTITY_EVENT_FINISH_USING);
    Packet {
        id: clientbound::ENTITY_EVENT,
        body,
    }
}

/// The effects that a stack of suspicious stew, a potion or an ominous bottle holds.
fn effects_of_stack(stack: &ItemStack) -> Vec<(EffectKind, Effect)> {
    /// How long the omen of a bottle lasts: 100 minutes.
    const OMEN_TICKS: u32 = 120_000;
    let mut effects: Vec<_> = stack
        .components()
        .suspicious_stew_effects()
        .iter()
        .filter_map(|stew| {
            let effect = Effect {
                strength: 0,
                left: Some(stew.duration_ticks()),
                look: Look::FULL,
            };
            Some((EffectKind::named(stew.id())?, effect))
        })
        .collect();
    let potion = stack.components().potion().and_then(Potion::named);
    for &(kind, strength, ticks) in potion.map_or(&[][..], Potion::effects) {
        let effect = Effect {
            strength,
            left: Some(ticks),
            look: Look::FULL,
        };
        effects.push((kind, effect));
    }
    if stack.item() == "minecraft:ominous_bottle" {
        let effect = Effect {
            strength: stack
                .components()
                .ominous_bottle_amplifier()
                .unwrap_or_default(),
            left: Some(OMEN_TICKS),
            look: Look {
                particles: false,
                ..Look::FULL
            },
        };
        effects.push((EffectKind::BadOmen, effect));
    }
    effects
}

/// Whether others hear a bite in tick `elapsed` of `total`.
fn is_bite(elapsed: u32, total: u32) -> bool {
    let done = elapsed.saturating_sub(1);
    done.is_multiple_of(BITES_EVERY) && done as f32 > total as f32 * BITES_FROM
}

fn cell(at: [f64; 3]) -> (i32, i32, i32) {
    let [x, y, z] = at.map(|part| part.floor() as i32);
    (x, y, z)
}

/// The way in whole blocks as `Level Event` tells it: a byte for each axis.
fn way(from: [f64; 3], to: [f64; 3]) -> i32 {
    let ((x, y, z), (to_x, to_y, to_z)) = (cell(from), cell(to));
    [to_x - x, to_y - y, to_z - z]
        .into_iter()
        .fold(0, |all, part| all << 8 | (part + NO_WAY).clamp(0, 255))
}

/// Applies a food item's nutrition and saturation to `(food, saturation)`.
pub fn apply_food_values(
    food: u32,
    saturation: f32,
    nutrition: u32,
    added_saturation: f32,
) -> (u32, f32) {
    let new_food = food.saturating_add(nutrition).min(FULL_FOOD);
    let new_saturation = (saturation + added_saturation).min(new_food as f32);
    (new_food, new_saturation)
}

impl Game {
    /// Attempts to start eating or drinking `stack` in `hand` (`0` = main, `1` = offhand).
    pub(super) fn try_start_consuming(
        &mut self,
        id: ConnectionId,
        hand: u8,
        slot: u8,
        stack: &ItemStack,
    ) -> bool {
        let Some(consumable) = self.items.consumable(stack.item()).cloned() else {
            return false;
        };
        let food = self.items.food(stack.item());
        let Some((mode, current_food)) =
            self.players.get(&id).map(|p| (p.game_mode, p.health.food))
        else {
            return false;
        };
        if mode == GameMode::Spectator {
            return false;
        }
        if let Some(food) = food
            && !food.can_always_eat
            && current_food >= FULL_FOOD
            && mode != GameMode::Creative
        {
            return false;
        }
        // Cancel any previous consumption cleanly first.
        self.stop_using(id);

        let ticks = consumable.consume_ticks;
        let state = InUse {
            hand,
            slot,
            item: stack.item().to_owned(),
            what: Use::Consume {
                remaining: ticks,
                total: ticks,
            },
        };
        if ticks == 0 {
            self.finish_consuming(id, &state);
        } else {
            self.start_using(id, state);
        }
        true
    }

    /// One more tick of eating or drinking, of which `remaining` are left.
    pub(super) fn go_on_consuming(&mut self, id: ConnectionId, mut state: InUse) {
        let Use::Consume { remaining, total } = &mut state.what else {
            return;
        };
        *remaining = remaining.saturating_sub(1);
        let (remaining, total) = (*remaining, *total);
        let elapsed = total.saturating_sub(remaining);
        if remaining == 0 {
            self.finish_consuming(id, &state);
            return;
        }
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let item = state.item.clone();
        let is_heard = is_bite(elapsed, total);
        player.in_use = Some(state);
        if is_heard {
            self.play_bite(id, &item);
        }
    }

    /// Lets the others hear how somebody chews or drinks.
    fn play_bite(&mut self, id: ConnectionId, item: &str) {
        let Some((sound, drinks)) = self.items.consumable(item).map(|consumable| {
            let drinks = consumable.animation == "drink";
            (consumable.sound.clone(), drinks)
        }) else {
            return;
        };
        let Some(at) = self.players.get(&id).map(|player| player.position) else {
            return;
        };
        let how = if drinks {
            [0.5, 0.9 + self.random.next_float() * 0.1]
        } else {
            let volume = 0.5 + 0.5 * self.random.next_int_bounded(2) as f32;
            let off = self.random.next_float() - self.random.next_float();
            [volume, 1.0 + off * BITE_SPREAD]
        };
        self.play_sound_to_others(SoundSource::Players, at, &sound, how, Some(id));
    }

    /// Completes consumption: restores food/saturation, sends Entity Event 9
    /// and sounds, clears hand-active metadata, and consumes 1 item with
    /// optional remainder in Survival/Adventure.
    fn finish_consuming(&mut self, id: ConnectionId, state: &InUse) {
        let food_info = self.items.food(&state.item);
        let sound_name = self
            .items
            .consumable(&state.item)
            .map_or("minecraft:entity.generic.eat", |c| c.sound.as_str())
            .to_owned();
        let remainder_name = self.items.use_remainder(&state.item).map(str::to_owned);

        let own_effects = self
            .players
            .get(&id)
            .and_then(|player| player.inventory.get_slot(state.slot))
            .map(effects_of_stack)
            .unwrap_or_default();
        let mut overflow_remainder: Option<ItemStack> = None;
        let Some((entity_id, pos)) = self.players.get_mut(&id).map(|player| {
            player.in_use = None;
            let entity_id = player.entity_id;
            let pos = player.position;

            // 1. Tell the actor consumption finished (Entity Event 9), matching
            // official 26.3 packet order (Entity Event before Set Health).
            player
                .handle
                .send(Outgoing::Packet(finish_using_packet(entity_id)));

            // 2. Apply food nutrition and saturation.
            if let Some(food) = food_info {
                let (new_food, new_sat) = apply_food_values(
                    player.health.food,
                    player.health.saturation,
                    food.nutrition,
                    food.saturation,
                );
                let changed = new_food != player.health.food
                    || (new_sat - player.health.saturation).abs() > f32::EPSILON;
                player.health.food = new_food;
                player.health.saturation = new_sat;
                if changed || player.health.needs_health_sync() {
                    let pkt = player.health.sync_packet();
                    player.handle.send(Outgoing::Packet(pkt));
                }
            }

            // 3. Consume 1 item and apply remainder outside Creative.
            if player.game_mode != GameMode::Creative
                && let Some(stack) = player.inventory.get_slot(state.slot).cloned()
            {
                let before = player.slots();
                let remainder = remainder_name.as_deref().and_then(|name| {
                    let max = self.items.max_stack(name)?;
                    ItemStack::try_new(name, 1, max).ok()
                });
                if stack.count() <= 1 {
                    let _ = player.inventory.set_slot(state.slot, remainder);
                } else if let Ok((_, Some(rest))) = stack.split(1) {
                    let _ = player.inventory.set_slot(state.slot, Some(rest));
                    if let Some(rem) = remainder
                        && player.inventory.grant_item(rem.clone()).is_err()
                    {
                        overflow_remainder = Some(rem);
                    }
                }
                player.sync_changed_slots(&before, &self.ids, &self.dynamic_ids);
            }

            (entity_id, pos)
        }) else {
            return;
        };

        if let Some(rem) = overflow_remainder {
            self.throw(id, rem);
        }

        // 4. The last bite, for the others, and how a meal ends, for all.
        self.play_bite(id, &state.item);
        if food_info.is_some() {
            let off = self.random.next_float() - self.random.next_float();
            let how = [1.0, 1.0 + off * LAST_SPREAD];
            self.play_sound_to_others(SoundSource::Neutral, pos, &sound_name, how, None);
            let how = [0.5, 0.9 + self.random.next_float() * 0.1];
            self.play_sound_to_others(SoundSource::Players, pos, BURP_SOUND, how, None);
        }
        self.show_hand(id, entity_id, state.hand, false);
        self.after_consuming(id, state, &own_effects);
    }

    /// The effects that somebody gets who ate or drank an item.
    fn after_consuming(&mut self, id: ConnectionId, state: &InUse, own: &[(EffectKind, Effect)]) {
        let actions = self
            .items
            .consumable(&state.item)
            .map(|consumable| consumable.on_consume.clone())
            .unwrap_or_default();
        for action in actions {
            match action {
                OnConsume::Give { effects, chance } => {
                    if chance >= 1.0 || self.random.next_float() < chance {
                        for (kind, effect) in effects {
                            self.give_effect(id, kind, effect);
                        }
                    }
                }
                OnConsume::Take(kind) => {
                    self.take_effect(id, kind);
                }
                OnConsume::TakeAll => {
                    self.take_all_effects(id);
                }
                OnConsume::Teleport(reach) => {
                    self.teleport_randomly(id, reach);
                }
                OnConsume::Play(sound) => {
                    // It is heard from the middle of the block they stand in.
                    if let Some(at) = self.players.get(&id).map(|player| player.position) {
                        let middle = at.map(|part| part.floor() + 0.5);
                        self.play_combat_sound(middle, &sound, 1.0, 1.0);
                    }
                }
            }
        }
        for &(kind, effect) in own {
            // Those of a stew are given like any other.
            if state.item == POTION && kind.is_instant() {
                self.act_at_once(id, kind, effect.strength);
            } else {
                self.give_effect(id, kind, effect);
            }
        }
        let ticks = self.items.use_cooldown(&state.item);
        if ticks > 0
            && let Some(player) = self.players.get_mut(&id)
        {
            player.wait_for(state.item.clone(), self.tick, ticks);
        }
    }

    /// Teleports a player to some ground at most `reach` blocks away, if one of a few tries
    /// finds room there.
    fn teleport_randomly(&mut self, id: ConnectionId, reach: f64) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let (from, height) = (player.position, player.health.body.height());
        let entity_id = player.entity_id;
        let place = (0..TELEPORT_TRIES).find_map(|_| {
            let goal = from.map(|part| part + (self.random.next_double() - 0.5) * 2.0 * reach);
            self.landing(goal, (PLAYER_HALF_WIDTH, height))
        });
        let Some(place) = place else {
            return;
        };
        self.teleport_player(id, place, [Turn::By(0.0); 2]);
        self.broadcast_level_event(LEVEL_EVENT_VANISHES, cell(from), way(from, place), false);
        let event = entity_event_packet(entity_id, ENTITY_EVENT_VANISHES);
        self.tell_who_sees(entity_id, event);
        let sound = "minecraft:item.chorus_fruit.teleport";
        self.play_combat_sound(place, sound, 1.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::super::falling::tests::{add_player, test_game};
    use super::super::fluids::tests::fill_floor;
    use super::*;
    use crate::item::ItemComponents;

    #[test]
    fn finish_using_event_matches_official_26_3_wire_bytes() {
        // Entity 5083 (0x000013db), status 9 -> 000013db09
        assert_eq!(
            finish_using_packet(5083).body,
            vec![0x00, 0x00, 0x13, 0xdb, 0x09]
        );
    }

    #[test]
    fn bites_are_heard_at_the_ticks_of_the_official_server() {
        let heard = |total| -> Vec<u32> { (1..total).filter(|t| is_bite(*t, total)).collect() };
        assert_eq!(heard(32), [9, 13, 17, 21, 25, 29]);
        assert_eq!(heard(40), [13, 17, 21, 25, 29, 33, 37]);
        assert_eq!(heard(16), [5, 9, 13]);
    }

    #[test]
    fn the_way_of_a_teleport_has_a_byte_for_each_axis() {
        let from = [-63.5, -60.0, -63.5];
        assert_eq!(way(from, [-69.32, -59.33, -69.6]), 0x0079_7f79);
        assert_eq!(way(from, [-56.2, -61.0, -58.4]), 0x0086_7e84);
    }

    #[test]
    fn a_chorus_fruit_takes_a_player_to_ground_nearby_and_never_into_blocks() {
        let (mut game, dir) = test_game(&[(0, 0), (1, 0), (0, 1), (1, 1)]);
        fill_floor(&mut game, 69, 0..32, 0..32);
        // A ceiling that leaves no room for a player.
        fill_floor(&mut game, 71, 0..32, 0..32);
        let from = [16.5, 72.0, 16.5];
        let id = 1;
        let _outbox = add_player(&mut game, id, from);
        for _ in 0..50 {
            if let Some(player) = game.players.get_mut(&id) {
                player.position = from;
            }
            game.teleport_randomly(id, 8.0);
            let at = game.players[&id].position;
            assert!((72.0..73.0).contains(&at[1]), "{at:?}");
            for axis in [0, 2] {
                assert!((at[axis] - from[axis]).abs() <= 8.0, "{at:?}");
            }
        }
        assert_ne!(game.players[&id].position, from);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn food_restoration_caps_food_at_20_and_saturation_at_food() {
        // Apple from (12, 0.0) -> (16, 2.4)
        assert_eq!(apply_food_values(12, 0.0, 4, 2.4), (16, 2.4));
        // Dried kelp from (16, 2.4) -> (17, 3.0)
        assert_eq!(apply_food_values(16, 2.4, 1, 0.6), (17, 3.0));
        // Honey bottle from (17, 3.0) -> (20, 4.2)
        let (f, s) = apply_food_values(17, 3.0, 6, 1.2);
        assert_eq!(f, 20);
        assert!((s - 4.2).abs() < 1e-5);
        // Golden carrot (nut=6, sat=14.4) from (6, 0.0) -> food=12, sat capped at 12.0!
        assert_eq!(apply_food_values(6, 0.0, 6, 14.4), (12, 12.0));
    }
    #[test]
    fn potions_act_when_drunk() {
        let (mut game, dir) = test_game(&[]);
        let _told = add_player(&mut game, 1, [0.5, 64.0, 0.5]);
        let mut drink = |potion: &str| {
            let components = ItemComponents::new().with_potion(potion).expect("potion");
            let bottle = ItemStack::try_new(POTION, 1, 1).expect("bottle");
            let bottle = bottle.with_components(components).expect("components");
            let player = game.players.get_mut(&1).expect("player");
            player.game_mode = GameMode::Survival;
            player.health.health = 5.0;
            player.inventory.set_slot(0, Some(bottle)).expect("slot");
            let state = InUse {
                hand: 0,
                slot: 0,
                item: POTION.to_owned(),
                what: Use::Consume {
                    remaining: 0,
                    total: 32,
                },
            };
            game.finish_consuming(1, &state);
            let player = &game.players[&1];
            let has: Vec<_> = player
                .effects
                .iter()
                .map(|(kind, effect)| (kind, effect.strength, effect.left))
                .collect();
            (player.health.health, has)
        };
        assert_eq!(drink("minecraft:water"), (5.0, vec![]));
        assert_eq!(drink("minecraft:strong_healing"), (13.0, vec![]));
        let turtle = vec![
            (EffectKind::Slowness, 5, Some(400)),
            (EffectKind::Resistance, 3, Some(400)),
        ];
        assert_eq!(drink("minecraft:strong_turtle_master"), (5.0, turtle));
        std::fs::remove_dir_all(dir).expect("clean up");
    }
}
