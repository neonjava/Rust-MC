# Plan: farming

Version 0.5. Tracks [#313](https://github.com/RustMC/RustMC/issues/313).

Goal: a farm built on the official server gives the same harvest on RustMC.

## Now

In `dev/26.3` nothing grows: crops and saplings stay as they were placed, and hoes and
bone meal do nothing. Steps 1 to 4 are written on a branch and being tested.

## Expected

*Measured* on the official 26.3 server unless it says otherwise.

| What | Rule |
| --- | --- |
| Random ticks | 3 blocks for each 16x16x16 section and tick (`random_tick_speed`) |
| Crops | One step older with the chance `1 / (floor(25 / soil) + 1)`. `soil` is 1, plus 3 for wet farmland below (1 if dry), plus a quarter of that for each of the 8 blocks around; halved where the same crop stands at a corner, or both beside it and before or behind it |
| Light | Crops grow from level 9 and break below 8 |
| Beetroot, torchflower | Skip one chance in three |
| Farmland | Wet with water up to 4 blocks away, on its level or one above |
| Sugar cane, cactus | One step older each random tick, a block higher from age 15, up to 3 blocks |
| Bamboo | Grows one time in three from light 9, up to 16 blocks |
| Kelp, vines | 14 and 10 times in 100, up to age 25 |
| Saplings | One time in seven from light 9: first the second stage, then a tree |
| Bone meal | Wheat, carrots, potatoes and stems 2 to 5 steps, other plants 1. Beetroot takes it 75 times in 100, saplings 45, mushrooms 40 |
| Bone meal on grass | 128 tries that walk away from the block; every eighth plant is a flower of the biome |
| Hoe | Grass, dirt and paths become farmland, coarse dirt becomes dirt, rooted dirt too and drops hanging roots; only with air above, not from below |
| Trampling | Chance = height of the fall minus 0.5 |
| Leaves | Vanish with their first random tick when a trunk is 7 blocks away |

### To measure

- Plain vines, chorus, dripleaves, nylium.
- Turtle eggs, amethyst, dripstone, weathering copper.
- Ice and snow that melt.

## Design

`server/game/growing.rs` picks the blocks and hands each one to its rule.

| File | Task |
| --- | --- |
| `growing/kinds.rs` | A table from block state to rule, built once, so that telling a plant from stone is one look |
| `growing/light.rs` | Is there light of level N here? A short search instead of lighting the chunk |
| `growing/crops.rs` | Crops, stems, farmland, berries, cocoa, nether wart |
| `growing/tall.rs` | Cane, cactus, bamboo, kelp, hanging and climbing vines |
| `growing/spread.rs` | Grass, mycelium, mushrooms, leaves |
| `growing/trees.rs` | Saplings; uses the trees of the world generator (`worldgen/decorate/tree`) |
| `growing/tools.rs` | Bone meal, hoe, shovel, trampling |

- **Speed:** each chunk is visited every fourth tick with four times as many picks. A
  plant grows equally fast, for a quarter of the way through memory.
- **Trees** grow in a copy of the area and are applied as one change, only if there is
  room.
- **Neighbours:** a plant that grows tells the blocks around it through
  `on_block_changed`, as a player who places a block does.
- **Saved:** nothing new; age and moisture are part of the block state.

## Steps

1. Random ticks, crops, stems and farmland.
2. Tall plants, grass, mushrooms and leaves.
3. Saplings and trees.
4. Bone meal, hoe, shovel and trampling.
5. Game rule `random_tick_speed`, once game rules exist.
6. The plants under *To measure*, one issue for each family.
7. Animals and villagers that eat or harvest crops, with their mobs.

## Tests

- Rates with a fixed random generator and thousands of picks per plant.
- What must never happen: growing into a block, past the top of the world, into a
  chunk that is not loaded, or without a room for the tree.
- Side by side: 26 plants with bone meal, every sapling, and fields with different
  soil on both servers.
- Speed with 500 players spread over the world.

## Done when

Rates agree with the official server within the spread of its own runs, every kind of
tree that saplings give appears, and an old world with farms opens and goes on growing.
