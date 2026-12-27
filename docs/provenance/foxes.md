# Foxes

Measured on the official Java 26.3 server on 24 and 25 December 2026, and how RustMC compares.
They were summoned on a plateau of stone and followed by their packets, tick by tick for
the pounce, and with `/data get`, `/attribute`, `/fillbiome`, roofs and berry bushes.

## Body

- Health 10, damage 2, speed 0.3, no armor. They are 0.6 wide and 0.7 high with eyes at
  0.4, the young 0.36, 0.42 and 0.344. They fall 5 blocks unhurt, others 3.
- Entity data: 18 the coat, 19 flags (1 sits, 4 crouches, 8 aims, 16 leaps, 32 sleeps), 20
  and 21 whom they trust. World files keep `Type`, `Trusted`, `Sitting`, `Sleeping`,
  `Crouching`, `CanPickUpLoot`, and what they carry in `equipment.mainhand`.
- They are white in the biomes of `spawns_snow_foxes`, red elsewhere. Of 60 young ones of a
  red and a white fox 32 had the coat of the one and 28 of the other.

## What they carry

| Item | Of 75 that carried something, among 400 | RustMC, in 100 |
| --- | --- | --- |
| Feather | 15 | 20 |
| Leather | 13 | 20 |
| Wheat | 12 | 20 |
| Egg | 12 | 15 |
| Rabbit's foot | 9 | 10 |
| Rabbit hide | 9 | 10 |
| Emerald | 5 | 5 |

- One in five new ones carries something. The shares are those of the minecraft.wiki page
  `Fox`, which the counts agree with.
- With an empty mouth they go to items up to 8 blocks away and take one of the stack. They
  never swap what they carry. One from `/summon` takes nothing, one from an egg does.
- They eat food 600 ticks after they took it, and are seen and heard chewing (entity event
  45) from tick 560 on. All they carry falls when they die.

## Rest

| | Official | RustMC |
| --- | --- | --- |
| Ticks they sit if nothing comes up | 170 to 196, 260 to 278, 336 to 370 | 168 to 186, 250 to 282, 339 to 376 |
| Share of the time in which 16 of them move | 0.24 | 0.26 |

- One that stands sits down in 1 of 100 ticks. It gets up when it sets off for a walk or looks at
  a player, up to 24 blocks away: 21 of 44 sat until a walk began, and most of the others had
  their head towards the player right after.
- At night, one call in ten is a screech if no player is within 16 blocks along the axes. Foxes
  between 16 and 32 blocks away screeched 42 times where 457 calls were due by the time they
  spent there, and none of 162 calls with a player nearer was one. The volume is 2, so it carries
  32 blocks, and other calls 16: most of what players hear at a distance are screeches.
- By day they sleep under a roof, on a block of grass or in light of 12 or more, after up to
  140 ticks. They do not in the open.
- They wake at night, and when a creature that is no fox comes within 12 blocks. A player who
  sneaks does not wake them. A cow woke them after 3 to 4 ticks, and after 0 to 3 in RustMC.

## Fear and trust

| Runs from | Official | RustMC |
| --- | --- | --- |
| A player 10 and 14 blocks away | yes | yes |
| A player 17 blocks away | no | no |
| A player who sneaks, 4 blocks away | no | no |
| A wolf 6 blocks away | yes | yes |

- It looks at who comes near for about 4 ticks before it runs. Of 104 foxes 14 ran within the
  first three ticks, and of those that were left about half in each three ticks after that. Cats
  and ocelots do without these ticks.
- It runs with factor 1.6, and with 1.4 from a player within 7 blocks.

- A young one trusts the players who fed its parents. It does not run from them, and goes for
  whoever strikes them, with a bite every 20 ticks.
- They breed for sweet berries and glow berries, and do not follow a player who holds some.

## The pounce

- They hunt rabbits and chickens, which they see from 32 blocks: 11 of 12 foxes went for a
  chicken 30 blocks away, and none of 12 for one 34 blocks away.
- Those up to 6 blocks away they run at and bite. They set off once in 20 ticks: 14 of 16 did so 21
  ticks after they appeared. Before that they may leap, as wolves do, at prey 2 to 4 blocks away: 15 of
  16 foxes 4 blocks from a chicken did, and none of 16 that ran up to a rabbit from 5.7 blocks.
- Those further away they run up to, crouch for 26 ticks, and pounce. None of 80 broke that off,
  wherever the prey went. For about 3 ticks after they land they stay there.
- One that gets scared by a player while it runs up to prey crouches at that moment: 17 of 17 that
  were 7 to 18 blocks from their prey.
- One that crouches goes on while it runs from a player, and pounces when it stops. With a
  stranger 9 blocks and a rabbit 5 blocks away 16 of 16 foxes did, 2 to 5 times in 20 seconds.
- While they run at prey they carry the flag 4 of entity data 15, as wolves and monsters do.

| | Official | RustMC |
| --- | --- | --- |
| First step of the leap, up and ahead | 0.82, 0.8 | 0.82, 0.8 |
| Highest point | 4.17 | 4.1 to 4.25 |
| Ticks from the leap to the bite | 17 to 33 | 21 to 37 |
| Bite when they land, and the next | at once, 10 to 12 ticks | at once, 12 to 19 ticks |

## Berries

- They go to a bush of sweet berries with fruit, sniff on the way, wait beside it for 40
  ticks, and leave it at age 1. Age 2 gives one or two berries, age 3 two or three; one goes
  into an empty mouth, the rest falls. The game rule `mob_griefing` forbids it.

| | Official | RustMC |
| --- | --- | --- |
| Ticks until the first bush was picked | 152 to 158 | 150 to 165 |
| Ticks from one to the next | 246 to 442 | 240 to 440 by its constants |

## After a blow (28 December 2026)

48 foxes on a flat world, each struck once by a player who stands 2 blocks away, 18 seconds,
twice on the official server and twice on RustMC. The foxes ran from the player already.

- In the tick of the blow the legs still push: a fox that ran at 0.36 blocks a tick flies off at
  about 0.68, which is 0.4 from the blow, half of what it had left, and one more push. One that
  hardly moved flies off at 0.55. A cow that stands shows nothing of this.
- It chooses where to run when it is back on the ground, about 12 ticks later: 25 of 48 first legs
  led away from the player and 23 back. A place chosen at the blow would lie behind it.
- It runs about until 44 to 48 ticks after the blow; other animals until 40 to 64. Between two
  legs it stops for one tick, a cow for two.
- Then it runs from the player to a new place, and forgets the one it had before the blow.

Of 31 values, 9 differed before these changes, and 1 and 3 in the two runs afterwards. The one in
both is the highest place seen, 0.91 instead of 0.97 blocks: places are told every third tick, and
on RustMC all 48 foxes are told in the same one. The others are the highest speeds, 0.58 instead of
0.63, and how often the head is turned. With 48 cows no value differed afterwards.

## World files

A white fox with two friends and two eggs, a young one, and one with a stick went from the
official server to RustMC and back: coat, friends, items, age, and `CanPickUpLoot` were
kept, as was one more from RustMC.

## Not done

- Foxes do not appear by themselves.
- Fish and young turtles, which they hunt; polar bears, which they run from.
- Glow berries on cave vines, and chorus fruit, which teleports a fox that eats it.
- By day they do not look for a roof, and at night they do not visit villages.
- Whether one that defends a friend runs away when it is struck was not measured; in RustMC
  it runs for a moment.
