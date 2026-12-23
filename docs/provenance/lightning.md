# Lightning

How lightning works on the official Java 26.3 server (23 December 2026), and how RustMC was
compared with it.

## How it was measured

Bolts were summoned on prepared worlds, some followed tick by tick with `/tick step`, and
thunderstorms were run with `/tick sprint`. The packets of a client and the saved chunks were
read. The chance of a strike and the range of a rod are from the minecraft.wiki pages
`Thunderstorm` and `Lightning Rod`, and were checked with the storms below.

## Where it strikes

- In a thunderstorm each chunk whose middle is within 128 blocks of a player, seen from
  above, is struck once in 100,000 ticks. Spectators do not count. 45 strikes in 20,000 ticks
  around one player fit the 201 chunks there.
- The place is a random column of the chunk, on top of its highest block that stops rain.
- A lightning rod with nothing above it, at most 128 blocks from that place in all three
  directions together, takes the strike. The bolt stands in the block above the rod.
- Else a living being under the open sky takes it whose body reaches into the column or
  the three blocks around it, from three blocks below up to the sky. In a storm over
  961 cows, 8 blocks apart, all 25 strikes that came this close went to the block of the cow, and
  the other 10 to the ground.
- It must rain at the place. In snow and in dry biomes there is no lightning.

## The bolt

It is an entity, `lightning_bolt`. Clients play its sounds and light up the sky themselves.

- It is bright for two ticks, then flashes again one to three times, for two ticks each. In
  the first dark tick the next flash comes with a chance of 1 in 10, then 2 in 10, and so on. This
  gives the number of bolts left after each tick within 12 of 400.
- In each bright tick everybody in a box 3 blocks to each side, 3 down and 9 up takes 5 damage
  (`lightning_bolt`). The protection after a hit lasts 10 ticks, so some are hurt twice.
  Items on the ground vanish.
- Nobody keeps burning after it, unless they stand in the fire.
- It leaves fire in its block. On Normal and Hard it tries four more times in the 27 blocks
  around it. The game rule `fire_spread_radius_around_player` stops these fires too.
- A creeper that is hit is charged for good: entity data 17, saved as `powered`. Its explosion
  has the strength 6 instead of 3.

## Copper and rods

- A struck block of copper that rusts is as new. Then lightning sets out from it three to five
  times, one to eight steps each. A step goes to copper that rusts among the 26 blocks around and
  takes one stage from it. Clients get level event 3002 with the data -1 for each step.
- Waxed copper keeps its look, but lightning sets out from it as well.
- A struck rod is powered for 8 ticks. Clients get level event 3002 with its axis: 0 for x,
  1 for y, 2 for z.

## Compared with RustMC

The same bolts on the same world, seen by one client:

| | Official | RustMC |
| --- | --- | --- |
| Blocks of copper changed, per strike (32 strikes) | 12.3 | 11.3 |
| Steps of lightning over copper, per strike | 15.4 | 16.4 |
| Fires per bolt on Peaceful and Easy (26 bolts) | 1 | 1 |
| Fires per bolt on Normal and Hard (26 bolts) | 2.3 | 2.3 |
| Life of a bolt in ticks (about 50) | 5 to 20, mean 11.4 | 5 to 22, mean 12.1 |
| Doors of oxidized copper that are as new, with both halves | 4 of 4 | 4 of 4 |

The state and the events of three struck rods, the damage of a player and the entity data of a
charged creeper were the same. In a thunderstorm RustMC had 41 strikes in 2,500 ticks around
24 players with a view of 4 chunks, where up to 49 are expected; some of these places get
no rain.

## How RustMC does it

- One random number per tick decides for all chunks around players whether and which one is struck.
- Each chunk remembers which of its sections may hold lightning rods. During a storm eight chunks
  are read per tick, so that a strike never has to read hundreds at once.

With 24 players in places 400 blocks apart a tick took 0.8 ms of processor time in clear
weather and 0.9 to 1.1 ms in a thunderstorm.

## What is missing

Pigs that become zombified piglins, villagers that become witches, mooshrooms that change colour,
the traps of skeleton horses and mob heads from charged creepers wait for these mobs and items.
The redstone signal of a rod waits for redstone.
