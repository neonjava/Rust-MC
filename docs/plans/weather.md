# Plan: weather

Version 0.5.

## Now

It is always clear. The client is never told about rain.

## Expected

*Wiki* `Weather` 3934503 for the times:

| | Lasts | Pause |
| --- | --- | --- |
| Rain | 12,000 to 24,000 ticks | 12,000 to 180,000 |
| Thunder | 3,600 to 15,600 ticks | 12,000 to 180,000 |

- Rain and thunder are two clocks. A thunderstorm is when both are on.
- Rain puts out fire and burning mobs, wets farmland and fills cauldrons slowly.
- Depending on the biome and the height it rains, snows or stays dry.
- Lightning strikes only where rain falls.

### To measure

- How fast rain and thunder grow and fade, and when clients are told.
- How often lightning strikes for each chunk, how it picks its place, and what a lightning
  rod changes.
- How fast snow and ice appear, and the game rule `max_snow_accumulation_height`.
- How dark a storm is for monsters that appear.

## Design

- `game/weather.rs`: both clocks, how strong the rain is now, and "does it rain on this
  block?" from the biome, the height and the open sky. `Column::biome_at` comes with
  [farming](farming.md).
- `game/lightning.rs`: the bolt, its damage and fire, what it changes (pig, creeper,
  villager) as those mobs arrive.
- Snow and ice use the visits of [`growing`](farming.md#design), which already goes to each
  chunk that players see.
- `game/fluids`, `game/harm` and `growing/crops` ask `weather` whether something is wet.
- **Packets:** `game_event` for the start, the end and the strength; `add_entity` for
  lightning.
- **Saved:** `data/minecraft/weather.dat`, the file that the official server writes.
- **Command:** `weather`. **Game rule:** `advance_weather`.

## Steps

1. Clocks, packets, saving and the command.
2. Rain on fire, farmland, mobs and cauldrons.
3. Snow and ice.
4. Lightning, fire from it and lightning rods. Needs fire that spreads, which is its own
   issue.
5. Monsters that appear by day in a storm.

## Done when

Start, strength and end arrive on the same ticks, the counts of lightning, snow and ice
over a long run are within the spread of the official server, and the weather continues
after a restart and when the world is moved between both servers.
