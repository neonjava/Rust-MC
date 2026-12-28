# Rabbits

Measured on the official Java 26.3 server on 24 December 2026, and how RustMC compares.
They were summoned on a plateau of stone and followed by their packets, tick by tick with
`/tick step`, and with `/data get`, `/attribute`, `/fillbiome` and pens with ripe carrots.

## Body

- Health 3, speed 0.3, no armor. They are 0.49 wide and 0.6 high with eyes at 0.59, the
  young 0.24, 0.4 and 0.39.
- Entity data 18 is the coat. World files keep it as `RabbitType`, and `MoreCarrotTicks`.
- They leave one meat, up to one hide, and one in ten a foot if a player killed them
  (`loot_table/entities/rabbit.json`).

## Coats

| Biomes | Coats | Of 60 on the official server |
| --- | --- | --- |
| `spawns_white_rabbits`: snowy ones | 1 white 80 %, 3 black and white 20 % | 47 and 13, 52 and 8, 43 and 17, 46 and 14 |
| `spawns_gold_rabbits`: desert | 4 gold | 60 |
| Others | 0 brown 50 %, 5 salt and pepper 40 %, 2 black 10 % | 24, 29 and 7; 30, 25 and 5; 33, 24 and 3 |

Of 40 young ones 36 had the coat of a parent. RustMC gives a coat of the biome to one in 20,
which has a parent's coat at times.

## Hops

- A hop begins with entity event 1 and `entity.rabbit.jump`. It rises with 0.3832 blocks a
  tick to a height of 1.072, on a stroll with 0.2832 to 0.635, and takes 10 ticks, or 8.
- The push of the feet grows with the square of the pace, and each hop adds 0.0555 blocks a
  tick to it. In the air it speeds up by 0.02 times its speed attribute in every tick (28 December
  2026, 32 rabbits that came for a carrot; all heights agree to 0.0003 blocks).
- On the ground a rabbit rests 3 ticks in flight and 10 otherwise, and 11 after it
  appeared, also if somebody it fears is beside it.
- As soon as a new rabbit stands, its body points at the middle of the world, x and z 0: 125 of
  128 did within 4 ticks, and 3 were on the run by then. Its head stays where it was.

| | Official | RustMC |
| --- | --- | --- |
| Ticks from hop to hop, in flight | 14 | 14 |
| Ticks from hop to hop, after a carrot | 21 | 21 |
| Blocks in a hop after a carrot | 1.085 | 1.085 |
| Blocks in a hop in flight | 3.11 | 3.20 |

One in flight steers a little in the air on the official server, which costs it that much. Over all
hops of 32 flights from a player who was there from the start, the middle is 2.94 to 3.06 there and
3.01 to 3.05 in RustMC. What is left: those who had strolled before get 2.7 to 2.8 blocks far with
their first hop, and 3.2 on the official server.

## Fear

- They run from players in Survival within 8 blocks, unless somebody holds their food; from
  wolves within 10 and from monsters within 4.

| Runs from | Official | RustMC |
| --- | --- | --- |
| A player 4 and 7.5 blocks away | yes | yes |
| A player 9 blocks away | no | no |
| A wolf 6 and a zombie 3 blocks away | yes | yes |

- Wolves and stray cats hunt them. A cat 2 blocks away struck after 7 to 26 ticks, and
  after 6 to 16 in RustMC.

## Food and carrots

- They follow and breed for carrots, golden carrots and dandelions (`rabbit_food`).
- They stop when the food is within 2.5 blocks, counted from where they are in the air. So the hop that
  takes them there goes on until they come down: 0.92 blocks far, as all 32 did on the official
  server, and 0.88 or 0.92 in RustMC (28 December 2026).
- They steal from ripe carrots, every 240 to 418 ticks and not in the first 200. A bite
  takes one age, with the particles of a broken block. The game rule `mob_griefing`
  forbids it.
- A rabbit stops in the block beside the carrots, and eats only if its feet are within a
  block of their middle. So many sit in front of them and never eat: none of nine
  did in one set of pens, and two of eight in another.

| Ten rabbits in a garden of 25 ripe carrots, 100 seconds | Official | RustMC |
| --- | --- | --- |
| Bites | 7, 11, 11 | 7, 13 |

## World files

A grown rabbit, a young one and a killer rabbit went from the official server to RustMC and
back: coat, age, health, name and attributes were kept, as was one more from RustMC.

## Not done

- One of 16 rabbits that were just summoned hopped after 5 ticks instead of 12, also in flight.
- Rabbits do not appear by themselves.
- The killer rabbit (`RabbitType` 99), which only commands make, keeps its look and hunts
  nobody. On the official server it has 8 armor and bites for 8 health every 20 ticks.
- How far they look for carrots was not measured; RustMC looks 8 blocks around.
