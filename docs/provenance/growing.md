# How plants grow

What grows on the official Java 26.3 server, how fast, and what RustMC does
(23 December 2026).

## How it was measured

Fields of each plant stood on a flat world of the official server. With the game rule
`random_tick_speed` at 4,096 and the game stepped tick by tick, every block gets one random
tick per game tick on average, and each field was counted before and after. Where a number
comes from minecraft.wiki instead, the table names the page and its revision.

## Crops

Each random tick a crop gets one step older with the chance `1 / (floor(25 / s) + 1)`, where
`s` is the soil (minecraft.wiki `Tutorial:Crop farming`, revision 3887545): 1, plus 3 on wet
or 1 on dry farmland, plus a quarter of that for each of the eight blocks around. It is
halved if the same crop stands at a corner, or on both axes. The measurements fit that:

| Field | Crops | Expected | Measured |
| --- | --- | --- | --- |
| Wheat, wet | 3,136 | 1 in 6 | 1 in 5.9 |
| Wheat, dry | 3,136 | 1 in 13 | 1 in 12.1 |
| Rows of wheat and carrots, wet | 3,136 | 1 in 3 | 1 in 3.0 |
| Single plants of wheat, wet | 324 | 1 in 3 | 1 in 3.0 |
| Beetroot, wet | 3,136 | 1 in 9 | 1 in 9.4 |

- Beetroot and torchflowers skip one chance in three.
- Crops grow in light of level 9 and break below 8. The time of day does not matter.
- Farmland is wet if water is at most four blocks away, on its level or one above. Without
  water it dries one step per random tick. Dry farmland without a crop becomes dirt.

## Other plants

| Plant | Per random tick | From |
| --- | --- | --- |
| Nether wart | 1 in 10, in any light | measured |
| Sweet berries, cocoa | 1 in 5 | measured |
| Sugar cane, cactus | one step older each time, one block higher after 16 steps, up to 3 | measured |
| Cactus flower | at age 8: 1 in 10, or 1 in 4 on 3 blocks | `Cactus`, 3916417 |
| Bamboo | 1 in 3; from 12 blocks on 1 in 4 steps is the last, 16 at most | measured; `Bamboo`, 3907254 |
| Kelp | 14 in 100, up to age 25 | measured; `Kelp`, 3933790 |
| Cave, weeping and twisting vines | 1 in 10; 11 in 100 new cave vines have berries | measured |
| Sapling | 1 in 7 for each of two stages, with light of level 9 above | measured |
| Grass, mycelium | tries 4 blocks; dirt at once under a block that lets no light through | measured; `Grass Block`, 3955284 |
| Leaves 7 blocks from a trunk | vanish at once, with the drops of broken leaves | measured; `Leaves`, 3956079 |

Trees come from the official data: each sapling names the features that it grows into.

## Bone meal, hoes and heavy feet

Each plant got bone meal 12 times. The chances are those of minecraft.wiki `Bone Meal`,
revision 3874640; the samples are too small to prove them, but none contradicts them.

- Wheat, carrots, potatoes and stems get 2 to 5 steps older; torchflowers, pitcher plants,
  berries and cocoa one. Beetroot gets one step in 75 of 100 cases.
- A sapling moves on in 45 of 100 cases. A mushroom becomes a huge one in 40.
- Bamboo gets 1 or 2 blocks higher, short grass and ferns become tall ones, tall flowers
  drop one of themselves, petals get one more.
- It does nothing to nether wart, sugar cane, cactus, small flowers and dead bushes, and is
  not used up on them.
- `World Event` 1505 with the data 15 shows the green sparks.

A fall on farmland tramples it with the chance of the height minus half a block, but mobs
smaller than 0.512 cubic blocks never do (minecraft.wiki `Farmland`, revision 3842639).
Sixteen falls each from 1.1, 1.6, 2.1 and 3.1 blocks trampled it 9, 16, 16 and 16 times.

## Rules that only fit the results

No public page describes these two, so RustMC has a rule that gives the same results. The
official server may choose the places in another way.

- **Bone meal on grass:** 128 tries that end up to eight steps from the block, where one
  plant in eight is a flower of the biome. This leaves 22.8 plants per use; the official
  server left 23.0.
- **Mushrooms that spread:** once in 25 random ticks, unless five are within four blocks.
  Fields of both servers had 30 to 35 mushrooms after the same time.

## Side by side

The same fields grew on both servers until every block had had 40 random ticks, about 45
minutes of a normal game. The table shows the mean age, or the number of blocks.

| Field | Official | RustMC |
| --- | --- | --- |
| Wheat, drying out | 3.67 | 3.61 |
| Rows of carrots and wheat | 5.97, 5.98 | 5.97, 5.90 |
| Beetroot | 2.08 | 2.04 |
| Potatoes, dry | 2.99 | 3.13 |
| Sweet berries | 2.98 | 2.97 |
| Nether wart | 2.63 | 2.65 |
| Pitcher plants | 3.48 | 3.39 |
| Blocks of cactus, and flowers | 169, 14 | 175, 15 |
| Blocks of bamboo | 795 | 777 |
| Blocks of sugar cane | 611 | 604 |
| Kelp, blocks per plant | 5.5 | 5.4 |
| Cave vines, blocks per plant | 4.1 | 3.9 |

Mushrooms, torchflowers and the spread of grass over dirt vary more from run to run. Of 728 leaves around cut trunks the
official server kept 578 and RustMC 537 at 85 times the normal speed, at which some vanish
before they have measured how far the trunk is.

The official server opened the fields that grew on RustMC, 44,860 blocks, without a
difference or an error.

## Our own choices

- Only chunks that a player's view covers grow, and only once all eight around them are
  loaded: light and water may come from there.
- Each of them has its turn every fourth tick, with four times as many random blocks.
- A plant's light is searched for in the seven blocks around it, instead of being kept for
  the whole world.

## What is missing

Plain vines, chorus, nylium, dripleaves that grow by themselves, copper that weathers, ice
and snow that melt, amethyst, dripstone, turtle eggs, rain on farmland and the game rule
`random_tick_speed`.
