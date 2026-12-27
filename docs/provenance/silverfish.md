# Silverfish, endermites and infested blocks

Measured on the official Java 26.3 server on 24 December 2026, and how RustMC compares.
The mobs were summoned on a floor of bedrock and followed by their packets, with
`/attribute`, `/damage`, `/data get`, `/setblock` and players who dug.

## Body

- Both have health 8, speed 0.25, follow range 16 and no armor. They are 0.4 wide and 0.3
  high, and their eyes are 0.13 above their feet.
- Damage on Normal is 1 for silverfish and 2 for endermites. Endermites leave 3 experience
  (minecraft.wiki, Endermite).
- They make no sound when they walk, although the game has step sounds for both.

Hunting a player eight blocks away:

| | Official | RustMC |
| --- | --- | --- |
| Pace of a silverfish, blocks a tick | 0.1377 | 0.1377 |
| Pace of an endermite | 0.1378 | 0.1378 |
| Bites of a silverfish at tick | 72, 100, 120 | 71, 99, 119 |
| Bites of an endermite at tick | 72, 100, 120 | 72, 100, 120 |

The second bite comes 28 ticks after the first and those after it every 20.

## Calling others

- Harm by a player, by an arrow of one, or by magic (the tag `always_triggers_silverfish`) makes
  it call. Fire, falls, cactus, drowning and generic harm do not.
- 20 ticks later it goes through the blocks up to 10 away to the sides and 5 up and down. Blocks
  at 11 and 6 stayed as they were.
- The order was found with pairs of blocks, nine times each: its own height first, then 1 up,
  1 down, 2 up and so on. In each height it goes from its own column to the east and west in
  turns, and in each column to the south and north in turns.
- After each infested block it stops with a chance of one half.
- A block that it finds breaks (level event 2001) and lets its silverfish out. With
  `mob_griefing` off it becomes the block that it looks like, and nobody comes out.

## Hiding

- An idle silverfish goes into a block beside, above or below it. The seven blocks are stone,
  cobblestone, stone bricks, mossy, cracked and chiseled stone bricks, and deepslate, which
  keeps its axis. Smooth stone, mossy cobblestone, andesite, slabs and infested blocks are left
  alone. With `mob_griefing` off nobody hides.
- It tries in 1 of 10 ticks on one of the six sides.

54 of them in cells with one stone each:

| Hidden after ticks | 20 | 40 | 60 | 100 | 160 | 240 |
| --- | --- | --- | --- | --- | --- | --- |
| Official | 10 | 24 | 35 | 42 | 48 | 52 |
| RustMC | 9 | 19 | 26 | 39 | 49 | 53 |
| A chance of 1 in 60 | 15 | 26 | 34 | 44 | 50 | 53 |

## Broken blocks

One silverfish appears in the middle of the floor of the block, with a cloud (entity event 20).

| Broken | Official | RustMC |
| --- | --- | --- |
| By hand, each of the seven | silverfish | silverfish |
| With a diamond pickaxe | silverfish, not faster than by hand | by the same rule |
| With Silk Touch | the block it looks like | by the same rule |
| By an explosion | silverfish from each block | by the same rule |
| In Creative | nothing | by the same rule |
| With `block_drops` off | nothing | by the same rule |
| With `mob_griefing` off | silverfish | by the same rule |

"By the same rule" was not compared on both servers. Tests of RustMC cover Silk Touch and
`block_drops`.

## Endermites

- An endermite is gone when its `Lifetime` reaches 2,400 ticks. That of one with
  `PersistenceRequired` does not change.

## World files

A witch, a silverfish and two endermites, saved by the official server, were loaded and saved by
RustMC and read by the official server again: names, health and lifetimes were kept, as were an
infested block with its axis and three mobs that RustMC had added.

## Not done

- That silverfish prefer to walk on stone.
- Ender pearls, which bring endermites. How endermen hunt them: [fights](fights.md).
- The effect Infested, and spawners.
