//! The weather: rain and thunderstorms that come and go, whether it rains on a
//! block, and how light the sky is.
//!
//! Why: rain waters farms, puts out fires and lets undead mobs walk by day, and
//! a thunderstorm lets monsters come and players sleep at any time.
//!
//! Two clocks run on their own: one for rain, one for thunder. When one ends it
//! turns its weather on or off and takes a new random time. A storm is both at
//! once; thunder without rain does nothing. `/weather clear` holds both for a
//! while. What players see is a strength of each that follows slowly.
//!
//! Done: the clocks, what clients are told, the saved `weather.dat`, the
//! `weather` command, rain on mobs, players and farmland, darkness, and snow,
//! ice and cauldrons ([`fall`]). Lightning is in `lightning.rs`.
//!
//! Sources: measurements on the official Java 26.3 server
//! (docs/provenance/weather.md); minecraft.wiki `Weather`, `Rain`,
//! `Thunderstorm`; the official data `timeline/day.json`.

mod fall;

use super::game_rules::GameRule;
use std::ops::RangeInclusive;
use std::sync::Arc;

use super::commands::WeatherKind;
use super::{Game, TICKS_PER_DAY};
use crate::net::framing::Packet;
use crate::server::connection::Outgoing;
use crate::server::join::{
    EVENT_RAIN_ENDS, EVENT_RAIN_STRENGTH, EVENT_THUNDER_STRENGTH, game_event, weather_packets,
};
use crate::server::log;
use crate::server::placement::surfaces::is_solid;
use crate::storage::world_files::{WeatherData, WorldFiles};
use crate::vanilla::feature::HeightmapKind;
use crate::vanilla::random::RandomSource;

type Pos = (i32, i32, i32);

/// How long each weather lasts, in ticks.
const RAIN_TIME: RangeInclusive<u32> = 12_000..=24_000;
const THUNDER_TIME: RangeInclusive<u32> = 3_600..=15_600;
const PAUSE: RangeInclusive<u32> = 12_000..=180_000;
/// How much a strength changes in a tick.
const STRENGTH_STEP: f32 = 0.01;
/// It rains, for everything but the picture, above this strength.
const RAINS_ABOVE: f32 = 0.2;
/// It thunders above this strength of rain and thunder together.
const THUNDERS_ABOVE: f32 = 0.9;

/// The light of the sky by day and by night.
const DAYLIGHT: f32 = 15.0;
const NIGHT_LIGHT: f32 = 4.0;
/// When the light begins to fall, reaches the least, begins to rise and is full
/// again on the next day.
const DUSK: RangeInclusive<f32> = 11_867.0..=13_670.0;
const DAWN: RangeInclusive<f32> = 22_330.0..=24_133.0;
/// How far full rain and a full thunderstorm take the light towards the night.
const RAIN_SHADE: f32 = 5.0 / 16.0;
const STORM_SHADE: f32 = 134.0 / 256.0;

/// The weather of the world.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Weather {
    clocks: WeatherData,
    rain: f32,
    thunder: f32,
}

fn random_time(range: &RangeInclusive<u32>, random: &mut RandomSource) -> u32 {
    range.start() + random.next_int_bounded(range.end() - range.start() + 1)
}

/// Lets one clock run for a tick: at its end the weather turns.
fn run_clock(
    left: &mut u32,
    is_on: &mut bool,
    lasts: &RangeInclusive<u32>,
    random: &mut RandomSource,
) {
    if *left > 0 {
        *left -= 1;
        if *left == 0 {
            *is_on = !*is_on;
        }
    } else {
        *left = random_time(if *is_on { lasts } else { &PAUSE }, random);
    }
}

/// `strength` one tick further on its way.
fn follow(strength: f32, is_on: bool) -> f32 {
    let step = if is_on { STRENGTH_STEP } else { -STRENGTH_STEP };
    (strength + step).clamp(0.0, 1.0)
}

/// `from` and `to` mixed, all `to` at a `share` of 1.
fn mix(from: f32, to: f32, share: f32) -> f32 {
    from + (to - from) * share
}

/// Light from above at `day_time` under this much rain and thunder, 4 to 15.
fn sky_light(day_time: u64, rain: f32, thunder: f32) -> u8 {
    let time = (day_time % TICKS_PER_DAY) as f32;
    // The dawn ends a little after the day began.
    let morning = time + TICKS_PER_DAY as f32;
    let time = if morning < *DAWN.end() { morning } else { time };
    let through = |part: &RangeInclusive<f32>| {
        ((time - part.start()) / (part.end() - part.start())).clamp(0.0, 1.0)
    };
    let night = through(&DUSK) - through(&DAWN);
    let clear = mix(DAYLIGHT, NIGHT_LIGHT, night);
    let rainy = mix(clear, mix(clear, NIGHT_LIGHT, RAIN_SHADE), rain);
    let stormy = mix(clear, NIGHT_LIGHT, STORM_SHADE);
    mix(rainy, stormy, thunder * rain).ceil() as u8
}

impl Weather {
    /// The weather a world was saved with, at its full strength.
    fn from_saved(clocks: WeatherData) -> Self {
        let strength = |is_on: bool| f32::from(u8::from(is_on));
        Self {
            rain: strength(clocks.raining),
            thunder: strength(clocks.thundering),
            clocks,
        }
    }

    /// The weather `files` were saved with. A file that cannot be read costs a
    /// world its weather, but nothing else.
    pub(super) fn of_world(files: &WorldFiles) -> Self {
        let saved = files.load_weather().unwrap_or_else(|error| {
            log::event("load_failed", &[("what", &"weather"), ("error", &error)]);
            None
        });
        Self::from_saved(saved.unwrap_or_default())
    }

    pub(super) fn saved(&self) -> WeatherData {
        self.clocks
    }

    /// Full rain at once.
    #[cfg(test)]
    pub(super) fn pour(&mut self) {
        self.rain = 1.0;
    }

    /// Whether it rains or snows wherever it can.
    pub(super) fn is_raining(&self) -> bool {
        self.rain > RAINS_ABOVE
    }

    pub(super) fn is_thundering(&self) -> bool {
        self.rain * self.thunder > THUNDERS_ABOVE
    }

    /// The strengths of rain and thunder, for a client that comes while it
    /// rains.
    pub(super) fn shown(&self) -> Option<[f32; 2]> {
        self.is_raining().then_some([self.rain, self.thunder])
    }

    /// Runs both clocks and strengths for a tick. Returns what clients must
    /// hear, in the order of the official server. The clocks stand still unless
    /// the weather `advances`.
    fn tick(&mut self, advances: bool, random: &mut RandomSource) -> Vec<Packet> {
        let clocks = &mut self.clocks;
        if !advances {
            // Only the strengths below move on.
        } else if clocks.clear_time > 0 {
            // Both turn on when this ends.
            *clocks = WeatherData {
                clear_time: clocks.clear_time - 1,
                rain_time: 1,
                thunder_time: 1,
                raining: false,
                thundering: false,
            };
        } else {
            run_clock(
                &mut clocks.thunder_time,
                &mut clocks.thundering,
                &THUNDER_TIME,
                random,
            );
            run_clock(
                &mut clocks.rain_time,
                &mut clocks.raining,
                &RAIN_TIME,
                random,
            );
        }
        let before = *self;
        self.rain = follow(self.rain, self.clocks.raining);
        self.thunder = follow(self.thunder, self.clocks.thundering);
        let mut told = Vec::new();
        if self.rain != before.rain {
            told.push(game_event(EVENT_RAIN_STRENGTH, self.rain));
        }
        if self.thunder != before.thunder {
            told.push(game_event(EVENT_THUNDER_STRENGTH, self.thunder));
        }
        if self.is_raining() != before.is_raining() {
            told.extend(if self.is_raining() {
                weather_packets([self.rain, self.thunder])
            } else {
                [
                    game_event(EVENT_RAIN_ENDS, 0.0),
                    game_event(EVENT_RAIN_STRENGTH, self.rain),
                    game_event(EVENT_THUNDER_STRENGTH, self.thunder),
                ]
            });
        }
        told
    }

    /// Changes the weather for `ticks`, or for as long as it would last by
    /// itself.
    pub(super) fn set(&mut self, kind: WeatherKind, ticks: Option<u32>, random: &mut RandomSource) {
        let mut time = |usual| ticks.unwrap_or_else(|| random_time(usual, random));
        self.clocks = match kind {
            WeatherKind::Clear => WeatherData {
                clear_time: time(&PAUSE),
                ..WeatherData::default()
            },
            WeatherKind::Rain | WeatherKind::Thunder => {
                let is_storm = kind == WeatherKind::Thunder;
                let time = time(if is_storm { &THUNDER_TIME } else { &RAIN_TIME });
                WeatherData {
                    clear_time: 0,
                    rain_time: time,
                    thunder_time: time,
                    raining: true,
                    thundering: is_storm,
                }
            }
        };
    }

    /// Ends the rain after a night that was slept through.
    pub(super) fn wake_up(&mut self) {
        if self.clocks.raining {
            self.clocks = WeatherData::default();
        }
    }
}

impl Game {
    pub(super) fn tick_weather(&mut self) {
        let advances = self.game_rules.is_on(GameRule::AdvanceWeather);
        for packet in self.weather.tick(advances, &mut self.random) {
            let packet = Arc::new(packet);
            for player in self.players.values() {
                player.handle.send(Outgoing::Shared(Arc::clone(&packet)));
            }
        }
        self.tick_fall();
    }

    /// The `weather` command.
    pub(super) fn set_weather(&mut self, kind: WeatherKind, ticks: Option<u32>) {
        self.weather.set(kind, ticks, &mut self.random);
    }

    /// The light the sky gives now, 4 to 15.
    pub(super) fn sky_light(&self) -> u8 {
        sky_light(self.day_time, self.weather.rain, self.weather.thunder)
    }

    /// Whether the block state keeps rain from what is below it.
    pub(super) fn stops_rain(&self, state: u32) -> bool {
        match (self.store.light_blocks(), u16::try_from(state)) {
            (Some(blocks), Ok(state)) => blocks.in_heightmap(state, HeightmapKind::MotionBlocking),
            // Only the flat world of the tests.
            _ => self
                .source
                .tables
                .state_name(state)
                .is_some_and(|key| is_solid(key, &self.block_tags)),
        }
    }

    /// Whether rain, and not snow, falls on the block at `pos` now.
    pub(super) fn rains_at(&self, pos: Pos) -> bool {
        let (x, y, z) = pos;
        self.weather.is_raining()
            && self
                .store
                .is_open_above(x, y, z, |state| !self.stops_rain(state))
            && self
                .store
                .climate(pos)
                .is_some_and(|air| air.precipitation && !air.is_freezing())
    }

    /// Whether rain falls on a body with its feet at `position`: a low block
    /// around the feet does not keep it dry.
    pub(super) fn rains_on(&self, [x, y, z]: [f64; 3], height: f64) -> bool {
        self.weather.is_raining()
            && [y, y + height]
                .into_iter()
                .any(|y| self.rains_at((x.floor() as i32, y.floor() as i32, z.floor() as i32)))
    }
}

#[cfg(test)]
mod tests;
