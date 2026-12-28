# Slimes

Measured on the official Java 26.3 server on 24 December 2026, and how RustMC compares.
Slimes of sizes 1, 2 and 4 were summoned on flat stone and followed by their packets,
with `/attribute` and `/data get`.

## Bodies

| Size | Health | Width and height | Damage | Speed value | Experience |
| --- | --- | --- | --- | --- | --- |
| 1 | 1 | 0.52 | none | 0.3 | 1 |
| 2 | 4 | 1.04 | 2 | 0.4 | 2 |
| 4 | 16 | 2.08 | 4 | 0.6 | 4 |

- Of 180 new ones 62, 55 and 63 had size 1, 2 and 4, on every difficulty about the same.
- A file has `Size`, one less than the size, and `wasOnGround`. Clients get the size as
  entity data 18, a VarInt, unless it is 1.
- The experience is from minecraft.wiki `Slime`; damage by difficulty follows the rule for
  all mobs.

## Hops

- A hop starts with 0.42 blocks a tick upwards and the square of the speed value forwards.
  It goes 1.25 blocks high and takes 11 ticks.
- In the air it adds 0.02 times the speed value in every other tick. In water it does so
  every tick, 1.2 times as much, and paddles as other mobs do.
- It acts in every other tick only. Between two hops it waits for 10 to 29 of these turns,
  a third of that when it hunts. The smallest wait as long as ever.
- It turns by up to 10 degrees a tick towards its prey. Without one it takes a new
  direction every 40 to 99 ticks, not counting those in the air: 50 to 130 in all, 86 on
  average (28 December 2026).

| | Official | RustMC |
| --- | --- | --- |
| Median hop of size 1, 2, 4, in blocks | 0.65, 1.08, 2.27 | 0.65, 1.08, 2.27 |
| Ticks on the ground, idle | 20 to 60, mean 35 to 37 | 21 to 60, mean 37 to 43 |
| Blows in 16 seconds, size 1, 2, 4 | 0, 12 and 24, 25 and 26 | 0, 18 and 32, 22 and 26 |

## Hunting and hits

- It notices players within 16 blocks in sight, if their feet are at most 4 blocks higher
  or lower. A new one does so as soon as any other monster: of 480 that had a player 9 blocks
  away a quarter turned to them in the first tick, half within 4 and three quarters within 10.
- It hurts whoever it touches with the reach of all monsters (0.83 blocks between the
  bodies): size 2 from up to 1.5 blocks away, size 4 from up to 2.1. A player takes damage
  again after 10 ticks.

## Death

20 ticks after its death a slime of size 2 or 4 leaves two, three or four of half its size,
a quarter of its width to each side and half a block up. They take over its name and
`PersistenceRequired`. Slime balls come from the smallest, by the official loot table.

## Sounds

`squish` on landing, `jump`, `hurt`, `death` and `attack` have a volume of 0.4 times the
size, except `attack` with 1. Those of the smallest end in `_small`. The pitch of `squish`
is 1.0 to 1.5, of `jump` 0.64 to 0.96, and of `jump_small` 1.12 to 1.68. A volume above 1
carries farther than 16 blocks, in proportion.

## Where they appear

- **Slime chunks.** In a hall at height 20 under all 81 chunks from 16 to 24 (seed 2026)
  they came in eight chunks: 20 20, 20 23, 22 16, 23 24, 24 17, 24 20, 24 23 and 24 24. The
  formula on minecraft.wiki `Slime` gives the same eight. None came in a hall at height 41.
  Light did not matter. One of ten tries counts.
- **Swamps and mangrove swamps**, with their feet at 51 to 69: none at 49, 50, 70 and 71.
  In 4,000 ticks at midnight, by phase of the moon: 639, 423, 297, 165, 0, 126,
  299 and 452. That is a chance of half the fullness of the moon. In the open none came
  at noon and 3 at dusk; under a roof as many as at night. RustMC takes the light limit, a
  random number from 0 to 7, from the wiki.
- **Room.** One of size 4 has to fit, whatever the size turns out to be: none came under a
  ceiling two blocks up or in corridors two blocks wide, but they did with three.

In 42 rounds of 5 seconds in the same swamp 105 and 142 appeared on the official server and
154 on RustMC.

## Not done

Magma cubes and sulfur cubes, and frogs that eat small slimes.
