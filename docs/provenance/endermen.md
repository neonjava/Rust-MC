# Endermen

Measured on the official Java 26.3 server on 24 December 2026, and how RustMC compares.
Endermen were summoned on a plateau of stone at height 200 and followed by their packets,
with `/attribute`, `/data get` and players who looked at them at known angles.

## Body

- Health 40, damage 7 on Normal, speed 0.3, follow range 64. It is 0.6 wide and 2.9 high,
  and its eyes are 2.55 above its feet. Damage by difficulty follows the rule for all mobs.
- Entity data: 16 is the block it carries (the number of its state, 0 for none), 17
  whether it is angry, 18 whether somebody looks at it.
- An angry one runs at 0.446 blocks a tick, as with a speed of 0.45.

## Gaze

- It notices a player in Survival whose view passes its eyes: the cosine of the angle has
  to be more than 1 − 0.025 / distance. That held from 3 to 63 blocks away; at 65 it noticed
  nobody.
- Stone and glass in between, or a carved pumpkin on the head, keep it calm. So does
  Creative.
- Entity data 18 changes at once, and 17 follows 4 ticks later. It runs when its next round
  begins ([rounds](mob-behaviour.md#hunts)).
- While its target goes on looking at it from at most 16 blocks away, it stands still. If
  that is nearer than 4 blocks, it teleports.
- When the player changes to Creative it is calm again. A player who hides behind obsidian or
  goes 130 blocks away stays its target: its `anger_end_time`, 400 to 780 ticks ahead, was
  set anew all the time, for up to 850 ticks.

## Teleports

| Cause | Official | RustMC |
| --- | --- | --- |
| Night, 10 for 15 seconds | 0 | 0 |
| Noon, 10 for 38 seconds | 12, the first after 601 ticks | 16, the first after 600 ticks |
| Rain, 10 for 8 to 10 seconds | 17 and 18 | 25 |
| Hit by hand, 6 | 0 | 0 |
| 1 point of magic damage, 10 | 8 | by the same rule (9 of 10 cases) |
| Arrows from a bow | every one missed, no damage | every one missed, no damage |

- A place is up to 32 blocks away on each axis. It comes down on the ground below, also far
  below, unhurt. It needs room for its body and no water or lava.
- An enderman whose target is farther than 16 blocks for 30 ticks teleports to about
  16 blocks nearer.
- Snowballs miss as arrows do. RustMC has no snowballs yet.
- Rain and water hurt it by 1.

## Blocks

- It takes the blocks of the tag `enderman_holdable`, up to two blocks to each side and up
  to two blocks above its feet, if no other block is in between. It puts one down up to one
  block away, on a full block, where the block can stay and nobody stands.
- It tries to take one in 1 of 20 ticks and to put one down in 1 of 2,000. The game rule
  `mob_griefing` stops both.
- A line that passes exactly through the edge between blocks goes along z first: with a
  stone on the x side 19 of 24 took a block behind the edge, with one on the z side 7, and 7
  with both. RustMC does so for all such lines, also those of explosions.
- The file has `carriedBlockState`: the name of the block, or `id` and `properties`.
- One that dies drops the block, also without a player. One that carries a block does not
  go away by itself.

30 of them between rows of dirt for 1,800 ticks:

| | Taken after 200, 600, 1,800 ticks | Put down after 1,800 |
| --- | --- | --- |
| Official, two runs | 15, 22, 28 and 17, 24, 32 | 2 and 4 |
| RustMC, three runs | 27, 30, 33; 15, 27, 35 and 19, 27, 37 | 5, 5 and 9 |

A hundred that stood still held a gold block, which they never take again. After 3,000 ticks
49 and 52 still had it. The rule above gives 47: half of the tries are one block too high.
The blocks lay in all nine places around them, 13 of 53 in the one where they stood.

## Sounds

`ambient`, or `scream` when angry; `hurt`, `death`, and `teleport` at both places.

## Not done

- Anger that lasts over a restart: RustMC keeps `anger_end_time` in the file and does not use
  it.
- The step up a whole block without a jump.
- Splash bottles of water, which RustMC does not have yet.
- The End and its spawning there.
