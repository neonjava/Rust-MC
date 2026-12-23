# Fire

How fire works on the official Java 26.3 server (23 December 2026), and how RustMC was
compared with it.

## How it was measured

Prepared worlds were run on the official server, some tick by tick with `/tick step`. The
saved chunks were read after each step. The chance numbers of the blocks, and the
formula for how far fire spreads, are from the minecraft.wiki page `Fire`, revision 3936972.

## One fire

Measured with 1,024 fires in dry weather and as many in rain.

- A fire has its turn every 30 to 39 ticks. In one of three turns its `age` goes up by one,
  to 15 at most.
- Clients are not told when it gets older, only when it appears, goes out or changes its shape.
- Without anything that burns beside it, it goes out in the first turn with an age above 3.
  All 512 fires on stone went out at age 4.
- On netherrack and magma (`#infiniburn_overworld`) it never goes out, also not in rain.
- At age 15 it goes out in one of four turns if the block below does not burn.
- Rain on it or on a block beside it puts it out with a chance of 20%, and 3% more for each age.
- It stands on a block that is firm on top, or beside one that burns. Then `north`, `east`,
  `south`, `west` and `up` show which. On soul sand and soul soil it is soul fire, which has
  no turns.

A default state is saved without its properties: a fire of age 0 is only `minecraft:fire` in
the palette of a chunk.

## Burning and spreading

Each block has two numbers: how easily it catches fire, and how fast it burns away.

| Blocks | Catches | Burns |
| --- | --- | --- |
| Logs, wood, bamboo blocks, block of coal | 5 | 5 |
| Planks, slabs, stairs, fences, gates, composter, beehive, mangrove roots | 5 | 20 |
| Pale moss | 5 | 100 |
| Target | 15 | 20 |
| Cave vines | 15 | 60 |
| Vines, glow lichen, TNT | 15 | 100 |
| Bookshelf, lectern, bee nest, shelves | 30 | 20 |
| Leaves, wool, azaleas, dried kelp block, straw bed, hanging roots | 30 | 60 |
| Hay, carpets | 60 | 20 |
| Bamboo, scaffolding | 60 | 60 |
| Flowers, grass, ferns, bushes, dripleaves, petals, leaf litter | 60 | 100 |

Crimson and warped wood, and blocks that hold water, do not burn.

- In each turn a block beside the fire burns away with its number out of 300, one above or
  below out of 250. Fire takes its
  place five times in ten if it is new, and less often the older it is.
- Fire jumps to air one block to the side, one below and up to four above, if a block beside that
  air burns. The chance is `(40 + catches + 7 * difficulty) / (30 + age)` out of 100, and out of
  100 more for each block above the first.
- Biomes with the attribute `increased_fire_burnout`, such as jungles and swamps, halve
  this, and blocks there burn with their number out of 250 and 200.

One turn of a fire beside, above and below a block that burns with 100, about 1,100 times each:

| Biome | Beside | Above it | Below it |
| --- | --- | --- | --- |
| Plains | 0.339 (0.333 expected) | 0.390 (0.4) | 0.396 (0.4) |
| Jungle | 0.402 (0.4) | 0.501 (0.5) | 0.487 (0.5) |

Fire was put beside each of 1,164 blocks: 195 hold it. It was put on top of 1,127
blocks: 548 hold it. The shelf mushroom, which burns according to the wiki, held none.

## Lava

A random tick of lava counts twice, once for the block and once for the fluid. Each time:

- With two chances of three it goes one or two steps up, each up to one block aside. The first air
  beside something that lava lights becomes fire. A block of `#blocks_lava_fire_spread`
  stops it.
- Otherwise it looks at three blocks up to one block aside at its own height. If lava lights
  one and there is air on it, fire appears there.

Lava lights more than fire burns, and not all of it. 1,273 blocks were tried, each beside four pools
or more:

- also doors, trapdoors, signs, pressure plates, banners, beds, chests, barrels, campfires, most
  saplings, crafting tables and other work blocks of wood, and mushroom blocks;
- not hay, blocks of coal, targets, scaffolding, dried kelp, azaleas, small flowers, berry
  bushes, dripleaves, petals, leaf litter, and the saplings of dark oak and pale oak.

## The game rule

`fire_spread_radius_around_player` is 128. Fire has turns, and lava lights things, only if a
player is nearer than that to the corner of the block; measured with a line of fires and a radius
of 20. At 0 fires stand still for ever. At -1 distance does not matter.

## Lighting it by hand

Flint and steel and fire charges were used on 12 arrangements each, with a second player who
listened.

| | Flint and steel | Fire charge |
| --- | --- | --- |
| Costs | one use | one charge |
| Sound | `item.flintandsteel.use`, not sent to the user | `item.firecharge.use`, sent to all |
| Pitch | 0.8 to 1.2 | the same |

- Campfires, candles and cakes with a candle that are not lit get `lit=true`, unless they are under
  water.
- Otherwise fire appears at the clicked face, if there is air and something holds it.
- Neither works in Adventure mode.
- A fire that a player hits is gone at once. Everybody gets the level event 1009.

## How RustMC compares

- 108 stacks of nine materials and 36 other fires burned for 45 seconds, five times on each server. The
  blocks that were left and the fires, on average:

  | | Blocks, official | RustMC | Fires, official | RustMC |
  | --- | --- | --- | --- | --- |
  | Logs | 287 | 291 | 142 | 131 |
  | Planks | 197 | 211 | 86 | 94 |
  | Leaves | 48 | 54 | 37 | 35 |
  | Wool | 80 | 58 | 37 | 33 |
  | Bookshelves | 168 | 170 | 129 | 124 |
  | Hay | 102 | 126 | 154 | 125 |
  | Coal | 288 | 296 | 128 | 122 |
  | Fences | 211 | 203 | 95 | 112 |
  | Targets | 198 | 195 | 109 | 101 |

  Single runs differ by up to a third on both.
- 144 pools of lava under leaves, barrels and hay and between planks lit the same places, and about as
  many fires.
- The three lists of blocks are equal in all entries.
- Lighting by hand gave the same blocks, sounds and events in all 28 cases. The official server also sends
  the user the clicked block and the one beside it once more.
- 9,216 fires on netherrack cost 2.8 ms of processor time per tick, and a burning layer of as many
  leaf columns 4.2 ms.

## What is missing

TNT that fire or a player sets off, arrows that light candles, portals, and lightning.
Fire on bedrock in the End, and on the blocks of the Nether, waits for these dimensions.
