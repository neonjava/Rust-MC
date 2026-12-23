# Weather

How rain, thunder, snow and ice work on the official Java 26.3 server (23 December
2026), and how RustMC was compared with it.

## How it was measured

A test client joined the official server and recorded every packet with its time, while the
console changed the weather. Platforms 199 blocks high with set biomes, pools, cauldrons,
farmland and 21 kinds of floor were counted after 600 to 20,000 ticks. The light of
the sky was read with a predicate (`minecraft:location_check`), and the clocks from
the saved `weather.dat`.

## The clocks

`data/minecraft/weather.dat` holds `rain_time`, `raining`, `thunder_time`, `thundering`
and `clear_weather_time`.

- While `clear_weather_time` is above 0 it counts down, both weathers are off, and
  both times are 1. So rain and thunder start together when it ends.
- Otherwise both clocks count down on their own. At 0 a clock turns its weather on or
  off, and takes a new random time in the next tick.

| Time in ticks | Range | Seen in repeated commands |
| --- | --- | --- |
| Rain | 12,000 to 24,000 | 12,489 to 22,808 |
| Thunder | 3,600 to 15,600 | 3,625 to 15,306 |
| Between two | 12,000 to 180,000 | 35,761 to 175,838 |

The ranges are from the minecraft.wiki page `Weather`.

`/weather rain` sets both times to the same number, with thunder off: a short rain can be
followed by thunder that nobody sees, because it needs rain. `/weather` takes times from
one tick up, with the units `t`, `s` and `d`.

A night that was slept through sets everything back if it was raining. If it was not, the clocks go on.

## What clients are told

The strengths of rain and thunder go up or down by 0.01 per tick. It rains while the
strength of rain is above 0.2.

| `game_event` | Meaning | When |
| --- | --- | --- |
| 7, 8 | Strength of rain, of thunder | each tick in which it changes, rain first |
| 1, then 7 and 8 again | Rain starts | in the 20th tick |
| 2, then 7 and 8 again | Rain ends | in the 80th tick |

Somebody who joins in the rain gets 1, 7 and 8 before event 13.

## Where it rains

- On a block with nothing above it that stops movement or holds a fluid. Torches, carpets,
  signs, rails, ladders and scaffolding let rain through; glass, leaves, open trapdoors,
  cobwebs, bamboo and pressure plates do not.
- Where the biome has rain at all, and the air is not below 0.15. The air gets colder with
  height, by the rule the terrain uses.
- A body is in the rain if its feet or the top of it are. A slab at the feet changes
  nothing; a roof at the head does.

Rain puts out who burns. The timer of somebody who stands in fire goes on: it reaches 0, and
the rain puts it out again. Rain wets farmland to 7. Snow does neither.

## Snow, ice and cauldrons

Each chunk gets one random column every 16 ticks on average. This gives what was
counted: 62% of the columns white after 4,000 ticks, 98% after 20,000.

| What | Rule |
| --- | --- |
| Snow | one layer, on what holds snow, where blocks give light of 9 at most |
| Ice | still water with at least one side that is not water, with light of 9 at most in it; also in clear weather |
| Cauldron in rain | 5% per turn for one level of water |
| Cauldron in snow | 10% per turn for one level of powder snow |
| Snow melts | with a random tick in light of 12 from blocks |
| Ice melts | with a random tick in light of 11 in the ice itself, to water |

Snow did not lie on ice, packed ice, barriers, paths, farmland, beds, fences, lower
slabs and stairs.

## The light of the sky

The official `timeline/day.json` gives the light: full until tick 11,867, down to 4/15 at
13,670, up again from 22,330 to 133 of the next day. Between, it is a straight line. Rain takes
it 5/16 of the way towards 4, a thunderstorm 134/256. The result is rounded up. The two
fractions were chosen to fit; with them all 77 values read on the official server were right.

| Time | Clear | Rain | Thunderstorm |
| --- | --- | --- | --- |
| 6000 | 15 | 12 | 10 |
| 12400 | 12 | 10 | 8 |
| 13200 | 7 | 6 | 6 |
| 18000 | 4 | 4 | 4 |

- Undead mobs burn from tick 23,460 to 12,542, where they are not in rain. The chance per
  tick is `(b - 0.4) / 15` with `l` the light divided by 15 and `b = l / (4 - 3 l)`. In 40
  ticks 84, 51 and 23 of 100 skeletons caught fire in light of 15, 13 and 12; the formula
  says 80, 45 and 23. In a thunderstorm none did.
- Spiders hunted by day in a thunderstorm, but not in rain. RustMC lets them hunt in light
  of 11 or less.
- Players can sleep from 12002 to 23998 in rain, and at any time in a thunderstorm.

## Comparison

The same script ran on both servers in a world built on the official one.

- `weather rain 160`, `thunder` and `clear`: the same events with the same values, 309,
  104 and 205 of them, and rain that starts and ends in the same ticks.
- Joining in a storm, sleeping at four times in rain and by day in a storm, and the
  end of the storm after that night: the same.
- 36 skeletons by day in three biomes and three weathers: burning at the same places.
- What fell in 51 seconds: snow settled on 88 to 97 columns in each cold biome on
  the official server and on 82 to 93 on RustMC, with similar numbers for ice, cauldrons,
  farmland and what melted. The official world allowed four layers of snow in this test,
  RustMC always makes one.
- A world saved in a storm goes on with the same clocks when the other server opens it,
  in both directions.

## How RustMC does it

- Chunks have their turn every fourth tick with the plants, and then a chance of one in
  four.
- Each chunk remembers which of its sections hold a block that gives light. Snow and ice far
  from any need no search for light.

With 60 players spread over 4,000 blocks and 26,460 chunks loaded, a tick took 6.2 ms
before, 7.3 ms with this in clear weather and 8.1 ms in rain.

## What is missing

Lightning; fire blocks that rain puts out; the game rules `advance_weather` and
`max_snow_accumulation_height`; the light at each place for monsters that come in the dark.
