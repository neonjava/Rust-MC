# Phantoms

Measured on the official Java 26.3 server on 24 December 2026, and how RustMC compares.
A data pack logged position, speed, rotation and `anchor_pos` of each phantom in every tick:
18,000 ticks of circling, 2,700 of hunting, and flights below a roof, near the ground and into
walls. The points they fly to were found from the directions they turned to.

## Body

- Health 20, no armor. Size 0 is 0.9 wide and 0.5 high with eyes at 0.175; each step of `size`
  adds 15 percent of that.
- The attack damage is 6 and `size` more, but 2 for one that came with size 0: the official
  server sets it only when the size changes. On Easy, Normal and Hard that is 2, 2 and 3.
- Entity data 16 is the size, sent unless it is 0. The speed is sent with every move.

## Flight

In each tick, with *d* the way to the goal:

- The sides of *d* become shorter by `|0.7 dy| / horizontal length`.
- It turns towards *d* by at most 4 degrees.
- If it did not have to turn that far, its speed goes towards 1.8 by `0.009 / speed`, otherwise
  towards 0.2 by 0.025.
- The speed it wants along each axis is `speed × direction × |d axis| / |d|`. A fifth of the
  difference is made good, and after the move 0.91 of its speed is left.
- At a wall it turns round and its speed becomes 0.1.

The speeds found from the three axes agree to four digits, and a unit test steers through three
logged ticks.

## Circles

- It flies around the block in `anchor_pos`, from point to point 15 degrees apart, and takes the
  next when it is within 2 blocks.
- The radius begins between 5 and 15, the height between 8 below and 1 above the anchor.
- The radius grows by 1 in 1 of 250 ticks. Above 15 it is 5 again, and the phantom turns the
  other way round. In 1 of 350 ticks there is another height, in 1 of 450 another angle. In the
  18,000 ticks the log showed 77 steps of the radius, 44 heights and 30 angles; changes within a
  few ticks of each other cannot be told apart.
- With a block below it, a circle is at least 3 below its anchor, with a block above it at most
  5 below.

## Dives

- It thinks in every second tick. A new one looks for players after 20 ticks and then every 60:
  up to 16 blocks to the sides and 64 away, with a free line of sight. Of two players it takes
  the higher one.
- It then gathers 20 to 39 blocks above the player, and 8 ticks later it dives at their middle.
- A dive ends when it is within 0.2 blocks of the player's body and bites (level event 1039), at
  a wall, or when something hurts it. Glass around the player does not end it before it gets
  there.
- Afterwards it circles 10 to 29 blocks above the ground, and it looks for players again 64
  ticks after the bite.

| | Official | RustMC |
| --- | --- | --- |
| First dive at tick | 28, 29, 29 | 28 to 29 |
| From a bite to the next dive, ticks | 72 | 72 |
| Height 10, 40 and 68 ticks after a bite | 3.9, 12.6, 17.9 | 3.4, 12.4, 17.9 |
| From a bite to the next one, less 68 ticks | 111 (36 dives) | 115 (48 dives) |
| Pace while circling, 24 phantoms, blocks a tick | 0.277 ± 0.006 | 0.277 ± 0.006 |
| Health lost by a bite with Resistance III | 0.8 | 0.8 |

## When they come

- With `spawn_mobs` and `spawn_phantoms` on, they get a try every 60 to 119 seconds, if the light
  of the sky is 10 or less: they came at hour 12,800 and 23,200, and not at 12,500 or 23,450.
- A player has to be under the open sky, and at sea level or above it (minecraft.wiki, Phantom).
- They come with a chance of a third of the local difficulty, and only if a random number below
  the ticks without sleep is at least 72,000.
- 1 to 2 of them on Easy, up to 3 on Normal and up to 4 on Hard appear at one place, 20 to 34
  blocks above the player and up to 10 to each side. Their anchor is 5 blocks higher.

About 47,000 ticks of night on each difficulty with a player who had not slept for years:

| | Easy | Normal | Hard |
| --- | --- | --- | --- |
| Groups | 8 | 12 | 18 |
| Expected by the rule above | 7 | 13 | 20 |
| Largest group | 2 | 3 | 4 |

RustMC was watched for nine minutes on Hard: groups of 1, 4 and 3 came at such places.

## Time without sleep

- It is the statistic `minecraft:time_since_rest` in `players/stats/<uuid>.json`. It counts in
  every tick, also for the dead and for spectators, and is 0 from lying down until getting up
  and after a death.
- RustMC reads and writes it and keeps all other statistics of the file as they were.

## World files

Two phantoms, one of size 3, went from the official server to RustMC and back: sizes, anchors
and `PersistenceRequired` were kept, as were a third one from RustMC and the statistics.

## Not done

- Cats, which phantoms keep away from.
- Counting other statistics, and the statistics screen.
