# How mobs move, look, hunt and sound

What cows, pigs, sheep, chickens, zombies, skeletons, spiders and creepers do on the
official Java 26.3 server, and what RustMC does (23 December 2026).

## How it was measured

Both servers ran the same scenes on a copy of the same flat world. A scripted player
recorded every packet. Each scene ran in several places at once: mobs around a player
who stands still, a blow with the bare hand, food in the hand of a player, and hunts by
each kind of monster from 14 blocks away. All numbers below are read from those
packets. Speeds are in blocks per tick.

## Walking

| | |
| --- | --- |
| Speed on the ground | 2.2026 × (speed attribute × factor)² |
| Speed attribute | cow 0.2; pig, chicken, skeleton, creeper 0.25; sheep, zombie 0.23; spider 0.3 |
| Factor without a goal | 1; spider and creeper 0.8 |
| Factor when hit | cow 2; chicken 1.4; pig and sheep 1.25 |
| Factor to food | cow 1.25; pig 1.2; sheep 1.1; chicken 1 |
| Factor of young animals to a grown one | cow 1.25; others 1.1 |
| Getting faster and slower | 45.4 % of the difference per tick on the ground, 9 % in the air |
| Setting off without a goal | 1 in 100 per tick, up to 10 blocks along each axis, to the middle of a block |

The attributes are the `movement_speed` of each kind on minecraft.wiki; the factors follow
from the measured speeds.

## Water and lava

One mob of each kind was followed tick by tick in pools 5 deep, in water one block below
the bank, in a level stream and in lava (24 December 2026). A mob is in water if its feet
are below the surface: 8/9 of the block for a source with nothing above, less for flowing
water, by its level.

| | Water | Lava |
| --- | --- | --- |
| Share of the speed kept in a tick | 0.8 | 0.5 |
| Sinks faster in a tick by | 0.005 | 0.02 |
| Fastest it sinks | 0.025 | 0.04 |

- Cows, pigs, sheep, chickens, spiders and creepers paddle: 0.04 upwards in 4 of 5 ticks
  while they are more than 0.4 blocks deep. Zombies and skeletons do not. They sink and
  walk on the ground, and look for a way as soon as they are less than a block above it.
- Chickens keep 0.6 of their falling speed on top of that, in the air and in water.
- A swimming mob gets faster by 0.0196 × speed attribute × factor in a tick.
- A stream adds 0.014 in a tick along its flow, so mobs that do nothing drift at 0.07.
- A mob that bumps into a bank gets 0.3 upwards if there is room 0.6 blocks higher. On
  the ground of the water it jumps with 0.3 where it jumps with 0.42 on land, so a
  zombie gets out of water one block deep, and not out of deeper water with a steep bank.
- A skeleton that is in water, or would circle into it, goes straight at its target and
  gets faster by 0.0196 in a tick, about 0.1 in the end.

RustMC sinks and drifts within 0.0015 blocks of the official heights and places for 20
ticks; `stride/tests.rs` holds them. A zombie and a skeleton that hunt through a pool
were within half a block of the official ones for 13 seconds, once both were under way.

Creepers differ. With a pool of 9 by 11 blocks between them and the player, official ones
swim straight through and RustMC's mostly walk around it, because its search finds the
longer way before it reaches its limit ([mob-paths.md](mob-paths.md)). Not measured: how strong streams of lava are, and
waterfalls that press down.

320 mobs of all kinds take RustMC 1.5 ms a tick in water and 1.4 ms on land, as before
(24 December 2026, release build, one player).

## Heads

- A head turns up to 10 degrees per tick, and up to 30 towards prey or food.
- While a mob stands, its head stays where it was. While it walks, the head goes back to
  the body and is never more than 75 degrees off it.
- A standing mob starts to look somewhere, or at a player nearby, about once in 100 ticks.

## Blows and pushes

- A blow halves the speed and adds 0.4 away from the attacker and up to 0.4 upwards. The
  highest point of the flight is 0.965 blocks up.
- Two bodies that overlap push each other. Along the longer side of the gap a push moves
  a mob 0.05 × √gap, at most 0.05, and along the other side in proportion. Two mobs push
  each other twice per tick, a player pushes a mob once. 18 pairs of spiders at gaps from
  0.2 to 1.2 blocks, straight and diagonal, and 24 pairs of zombies, spiders,
  cows and chickens gave these numbers.

## Food and young animals

- Animals stop 2.5 blocks from a player with their food.
- A young animal runs to a grown one of its kind within 8 blocks and stops within 3.

- A sheep that stands on grass begins to eat in 1 of 1,000 ticks and a young one in 1 of
  50 (minecraft.wiki `Sheep`, revision 3940290; 14 meals of grown sheep in 13,900 ticks
  fit that). `Entity Event` 10 lowers its head. In all 72 meals the grass block became
  dirt 35 ticks later, with the effect of a broken block (`World Event` 2001).

## Hunts

| | |
| --- | --- |
| Zombie, spider and creeper set off | 22 ticks after they appear |
| Skeleton notices a player | 1 in 10 per tick |
| Reach | 0.83 blocks between the two bodies |
| Between two hits | 20 ticks; the monster steps up with each hit and is pushed back out |
| Zombie raises its arms | 4 ticks after it sets off, not while it hits |
| Spider leaps | from 2 to 4 blocks away, 0.4 forward and 0.4 up |
| Skeleton circles | after it has seen its target for 20 ticks, within 15 blocks, between 7.5 and 13 blocks away; every 20 ticks it turns round in 3 of 10 cases, in each direction by itself |
| Creeper | hisses at half pitch |

Entity data index 15, bit `04`, shows that a monster is angry.

## Sounds

- After a call an animal is silent for 120 ticks and a monster for 80. Then the chance
  grows by 1 in 1,000 with each tick.
- The pitch is 1 plus the difference of two random numbers times 0.2. Young animals are
  0.5 higher. Cows have a volume of 0.4, the others 1.
- A step is heard every 1.65 blocks or so, with a volume of 0.15.
- Cows, pigs and chickens have a voice type, saved as `sound_variant`: classic or moody,
  classic, big or mini, and classic or picky. The entity data shows it unless it is
  classic: index 19 with type 24 for cows, 20 with 29 for pigs and 19 with 31 for
  chickens.
- Young pigs and chickens have sounds of their own, such as `entity.baby_pig.ambient`.

## Packets

The official server sends a mob every 3 ticks at most, with `Update Entity Position` (54),
`Update Entity Position and Rotation` (55) and `Update Entity Rotation` (57). RustMC uses
the same ones, and only sends a move that a player would not work out alone. It sends
less than the official server for that reason: about 54 bytes per second instead of 161
for a zombie that hunts.

## How close it is

For each scene the spread of a value over all its places was compared: speed, share of
the time on the move, distances, turns, hits, sounds and more.

Two values agree if they are within a tenth of each other, or if each lies inside the
spread of the other server.

| Scene | Before | Now |
| --- | --- | --- |
| Three of each kind around a player, 40 seconds | 37 of 157 | 138 of 157 |
| Animals hit once | 20 of 114 | 89 of 115 |
| Food in the hand | 12 of 45 | 32 of 45 |
| Zombie hunts | 2 of 21 | 14 of 28 |
| Spider hunts | 2 of 21 | 12 of 30 |
| Creeper comes near | 10 of 25 | 17 of 24 |
| Skeleton shoots | 11 of 36 | 21 of 36 |

The number of values differs where other mobs appeared nearby and were heard; those count
as different. So do the smaller numbers of packets and bytes, which are wanted.

24 mobs of all eight kinds that RustMC saved were there on the official server, with their
voice types, and 24 that the official server saved were there on RustMC.

What still differs:

- Creepers, and spiders for a part of their steps, sound like the block they walk on.
  RustMC has no table of these sounds yet, so creepers are silent.
- A spider that fights moves a little more of the time than on the official server.
- Hunted animals turn their heads a little faster.
- Monsters still notice players who sneak or are invisible as if they were not.

## Our own choices

At most 8 bodies push one mob in a tick, so a dense crowd costs no more than a loose one.
Too many in one place are hurt ([game rules](game-rules.md)).
Young animals find the grown ones through squares of 8 blocks instead of comparing every
pair. Mobs that no player sees are not pushed.
