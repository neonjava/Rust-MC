# Natural spawning

How monsters and animals appear by themselves on the official Java 26.3 server,
measured on 24 and 28 December 2026, and how RustMC compares. The first parts are about
monsters; animals have [their own](#animals-herds-in-new-land).

A data pack logged the kind, place and tick of every monster the moment it appeared and
then removed it. The place was a plateau of stone, 96 by 96 blocks at height 199, in a
new world (seed 2026), with one player 31 blocks above its middle. Ticks ran fast
(`/tick sprint`).

## Kinds

The lists are in the official data: `worldgen/biome/*.json`,
`attributes["minecraft:gameplay/natural_mob_spawns"]`, with a weight and the size of a
group for each kind. New monsters on the plateau in 12,000 ticks at midnight:

| Biome | All | Kinds |
| --- | --- | --- |
| Plains | 3,483 | skeleton 879, creeper 863, spider 850, zombie 817, enderman 52, witch 12, zombie villager 10 |
| Desert | 3,319 | creeper 848, spider 822, husk 553, parched 449, skeleton 380, zombie 203, enderman 54, witch 8, zombie villager 2 |
| Snowy plains | 3,485 | creeper 955, spider 814, zombie 741, stray 720, skeleton 174, enderman 51, witch 16, zombie villager 14 |
| Swamp | 3,451 | creeper 886, spider 875, zombie 779, skeleton 577, bogged 254, enderman 65, witch 8, zombie villager 7 |

RustMC draws from the same lists. Kinds it does not
have yet are drawn too and then left out, so the rest keep their share.

## Tries and groups

In plains, monsters appeared in 1,366 of the 12,000 ticks: one in 344 of them, two in
393, three in 277, four in 301, and more in only 51. Kinds mix within a tick. These rules
give the same picture in a simulation (3,304 monsters in 1,317 ticks: 333, 365, 301 and
282 of one to four):

1. Each chunk near a player gets one try a tick, at a random column and a random height
   between the bottom of the world and the free block above the highest one. A full block
   there ends the try.
2. Three groups set out from there. Every step is the difference of two random numbers
   from 0 to 5, along each side, at the same height.
3. The first step at the right distance decides the kind, and with it the size of the
   group; until then a group has 1 to 4 steps.
4. A try leaves at most four monsters.

RustMC gives each chunk its eight tries of 8 ticks in one of them, which takes less time.

## Distance and number

- At least 24 blocks from the nearest player and from the world spawn, at most 128 from a
  player (minecraft.wiki `Mob spawning`, oldid 3936841).
- 70 stay around one player, 70 around two players next to each other, 75 to 82 when they
  are 100 blocks apart, and about 70 around each when they are 1,000 blocks apart.
  A spectator changes nothing.
- RustMC allows 70 for the chunks up to 8 from a player, more when players cover more
  chunks, and no more than 70 around anybody. Monsters that never go away do not count
  (minecraft.wiki).

## Light

- Light from blocks: none at all. `monster_spawn_block_light_limit` of the Overworld is 0.
- Light from the sky, with what the hour takes away, has to be at most a random number
  from 0 to 7: `monster_spawn_light_level`.
- The light from the sky before that has to be at most a random number from 0 to 31.
  Under a roof more than twice as many appear as in the open; the share in the open
  (17 of 32) fits the numbers above.
- In a thunderstorm the light of the open sky counts as 5 at any hour: 1,433 monsters in
  6,000 ticks at noon, 1,437 at midnight.
- At time 13,500, before the night is at its darkest, 492 came in 3,000 ticks; at 12,500,
  13,000 and 1,000 none did.

## Ground and room

1,204 blocks were laid out as the ground, and again at the feet of the monsters on stone.
Those that give light, and those near a cauldron of lava, were left out: 1,108 remain.

- 375 kinds carried a monster: all with a whole top, except glass, leaves, ice, copper
  grates, scaffolding, bedrock and barriers.
- They appear in doors, signs, banners, plants, cobwebs, ladders and one layer of snow.
  They do not in anything whose shape is in the way, nor in rails, pressure plates,
  buttons, redstone dust, repeaters, comparators, tripwire hooks, wither roses, powder
  snow and water. One was logged in a stone button and none in the 14 other kinds of
  button; it is taken for an exception.
- RustMC gives the same answer for all 1,108 blocks (test
  `every_block_is_what_the_official_server_makes_of_it`).

## Special kinds

- Slimes have rules of their own: [Slimes](slimes.md).
- Husks, parched and strays need the open sky: none in 5,000 ticks under a roof, 680 on
  top of it. Bogged do not.
- Drowned need water at their feet and above. In rivers 1 of 15 tries counts, elsewhere 1
  of 40 and only more than 5 blocks below the sea level (minecraft.wiki `Mob spawning`;
  not measured).

## The same place on both servers

A plateau, half desert and half snow, with torches on its east side, 66 rounds of 5
seconds each:

| | Official | RustMC |
| --- | --- | --- |
| New on the plateau | 1,111 | 1,089 |
| In the light of the torches | 0 | 0 |
| Husks and parched in the snow | 0 | 0 |
| Around the player after 45 seconds | 65 | 70 |

48 more rounds with the final version gave 702; 48 on the official server had given 721.

## Cost

60 players 4,000 blocks apart in all, on their own ground at night, 20 threads, terrain
still being made: with 4,200 monsters spawning took 1 to 3 ms of a tick. A tick took 37
to 39 ms, and 30 to 33 ms before with at most 24 monsters.

## Animals: herds in new land

Measured in six new worlds of the official server without structures, 2,304 chunks each,
with time stopped so that every animal stands where it was made: 2,023 animals.

- They are there as soon as the land is, also with nobody online, and not at all while
  the game rule `spawn_mobs` is off.
- The kinds, weights and sizes are in the biome files, category `creature`. All but 14 of
  1,807 animals in five of the worlds are in the list of the biome at the corner of their
  chunk; that of its middle misses 44.
- `creature_world_gen_spawn_probability` tells how likely a chunk has a herd, and after it
  another one. Where the file does not say, 0.1 fits.
- Every animal stands on the highest block that is no leaf, exactly on the corner of the
  block (12.0, not 12.5), with its whole body inside the chunk.
- The next of a herd is a few steps from the one before: the difference of two numbers
  from 0 to 4 along each side. Steps of 0, 1, 2, 3 and 4 blocks came in 24, 32, 23, 14 and
  6 of 100 cases, and by the rule in 22, 33, 23, 14 and 7.
- The ground is one of `animals_spawnable_on`, `wolves_spawnable_on` and so on, and no
  block is where the body would be: true for 2,021 of the 2,023. Since they stand on a
  corner, one block that is higher beside it is enough to stop them.
- A herd ends at the first place that does not fit, which leaves many with one animal.
  Its first place may be drawn twice. This rule, tried on the land of the six worlds,
  gives 1,996 animals. Herds of 1, 2, 3 and 4:

  | | 1 | 2 | 3 | 4 |
  | --- | --- | --- | --- | --- |
  | Official | 174 | 113 | 88 | 314 |
  | The rule | 205 | 135 | 90 | 284 |

- The first of a herd is grown. After it every rabbit is young, of foxes those from the
  third on, no wolf (0 of 190), and about 1 of 20 of the others.
- All rabbits of a herd have the same coat (35 of 35 herds).

RustMC draws the herds of a chunk from the seed of the world and saves the chunk if it has
any. The same tour through four new worlds on both servers, in the same 2,601 chunks each:

| Seed | Official: animals, herds | RustMC: animals, herds |
| --- | --- | --- |
| 2026 | 395, 164 | 358, 159 |
| 5 | 351, 135 | 377, 147 |
| 77 | 385, 136 | 383, 144 |
| 123 | 369, 157 | 262, 112 |
| All | 1,500, 592 | 1,380, 562 |

Only kinds that both have are counted.

## Animals: later

Once all animals around a player are gone, a few come back, by day on the official server
100 in 34 rounds of about 23 seconds, up to 10 in one round. RustMC gives animals the
tries of the monsters once in 400 ticks, while fewer than 10 are around a player, in a
light of 9 or more (minecraft.wiki `Mob spawning`, oldid 3936841): 26 in 5 runs with two
rounds each. Not compared: whether they come at night.

## Not done

Patrols, spawners, `spawn_costs` (Nether only), ocelots of jungles, cats of villages, and
the animals RustMC does not have yet.
