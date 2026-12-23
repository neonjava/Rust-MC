**Title:** Tracker: crops, saplings and other plants grow

**Labels:** `blocks`, `survival`, `enhancement` · **Milestone:** 0.5

---

Nothing grows in RustMC. Crops and saplings stay as they were placed, and hoes and bone meal
do nothing. Rules, numbers and design are in [`docs/plans/farming.md`](../farming.md).

### What is missing

The official server picks 3 random blocks in every 16x16x16 section on every tick
(`random_tick_speed`) and lets each react. RustMC has only *scheduled* ticks
(`server/game/ticks.rs`), which water, lava and falling blocks use.

### See it yourself

1. Place water, use a hoe on the grass beside it. On RustMC the grass stays.
2. Plant wheat and use bone meal. On the official server it gets 2 to 5 steps older.
3. Leave a field alone for 20 minutes and compare.

### Expected

The most important rules, measured on the official 26.3 server:

- A crop gets one step older in a random tick with the chance `1 / (floor(25 / soil) + 1)`.
  `soil` is 1, plus 3 for wet farmland below (1 if dry), plus a quarter of that for each of
  the 8 blocks around. It is halved if the same crop stands at a corner, or both beside it and
  in line with it.
- Crops need light from level 9.
- Farmland is wet with water up to 4 blocks away, on its level or one above.
- Somebody who falls on farmland tramples it with the chance `height - 0.5`.

### Code

| Where | What |
| --- | --- |
| new `server/game/growing.rs` | Picks the blocks: chunks that players see, every fourth tick, four times as many picks |
| new `growing/kinds.rs` | Table from block state to rule, so that most picks end with one look |
| new `growing/{crops,tall,spread,trees,tools}.rs` | The rules |
| `server/game.rs`, `tick` | Calls `tick_growing` after `tick_scheduled` |
| `server/game/blocks.rs`, `use_item_on` | Bone meal, hoe and shovel before the item is placed as a block |
| `server/game/harm/landing.rs` | Tells `growing` who fell how far on what |
| `worldgen/decorate/tree` | Trees for saplings, without the parts only new chunks need |

Nothing new is saved: age and moisture are in the block state.

### Steps

- [ ] Random ticks, crops, stems, farmland
- [ ] Cane, cactus, bamboo, kelp, vines; grass, mushrooms, leaves
- [ ] Saplings and trees
- [ ] Bone meal, hoe, shovel, trampling
- [ ] Plants that nobody has measured yet: plain vines, chorus, dripleaves, nylium
- [ ] Turtle eggs, amethyst, dripstone, copper, melting ice and snow

### Edge cases

- A plant at the edge of a chunk whose neighbour is not loaded.
- A tree without room: the sapling stays, and nothing of the tree is placed.
- A stem with several free sides, and one whose melon was taken.
- Growing at the top of the world.
- Bone meal in Creative is not used up, also when it has no effect.

### Tests

Rates over thousands of picks with a fixed random generator; each edge case; 26 plants with
bone meal and all saplings side by side with the official server; ticks with 500 players spread
over the world.

### Done when

The rates agree with the official server within the spread of its own runs, and a farm that was
built there goes on growing in RustMC and the other way round.
