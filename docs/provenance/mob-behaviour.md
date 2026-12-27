# How mobs move, look, hunt and sound

What mobs do on the official Java 26.3 server, and what RustMC does (23 to 27 December 2026).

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

The attributes are the `movement_speed` of each kind on minecraft.wiki; the factors follow
from the measured speeds.

## Walks without a goal

16 copies of each kind, each with a Creative player 9 blocks away, were recorded for 45
seconds at midnight on both servers (25 December 2026).

- The goal is up to 10 blocks away along each axis, in the middle of a block, and the way
  there ends one step before it ([mob-paths.md](mob-paths.md)).
- A mob that stands sets off in one of about 120 ticks: from 99 to 148 for 19 kinds with 62 to
  97 starts each, which chance explains. Silverfish do in one of 20 and drowned in one of 240.
- Goats make up their mind every 30 to 60 ticks, whether they walk or stand, and set off in two
  of three cases if they stand.
- Armadillos set off again 3 ticks after half of their walks. Otherwise they rest for 30 to 60
  ticks, once or more often.
- Cats and ocelots stroll with factor 0.8, all other animals with 1 but rabbits.
- Mobs made with `/summon` look south at first.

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
- A head goes back to its body while the mob walks, and also when it stops before the head is
  there. A mob that looked somewhere while it stood keeps its head that way.
- The head of a mob that walks is never more than 75 degrees off its body, 32 for armadillos and
  15 for goats: the body takes it along when it turns. None of 21,500 samples of 13 kinds is
  beyond that.
- A mob starts to look at a player nearby about once in 100 ticks. "Nearby" is 24 blocks for
  foxes, 10 for cats, ocelots and rabbits, 8 for wolves and monsters and 6 for the others: that
  is where the share of the time with the head towards a player falls to nothing.
- A standing animal looks somewhere else once in 100 ticks, a wolf or a monster once in 70.
  Cats, ocelots, rabbits and goats do not, and silverfish look at nothing at all.
- Armadillos look up to 30 degrees to one side for 45 to 90 ticks, every 150 to 250 ticks, also
  while they walk.

## Blows and pushes

- A blow halves the speed and adds 0.4 away from the attacker and up to 0.4 upwards. The
  highest point of the flight is 0.965 blocks up.
- One in the air is only pushed aside: 35 rabbits that were struck in a hop flew no higher than
  a hop, 1.07 blocks.
- The last blow throws a mob as well. It falls until it vanishes 20 ticks later.
- The ground still holds a mob in the tick in which a blow throws it: it moves 0.4 blocks, keeps
  0.546 of that for the next tick, and 0.91 after each further one in the air.
- Viewers get `Damage Event`. `Hurt Animation` is only for players: none came for 659 blows at
  wolves, goats and cows.
- A blow counts if the eyes of the player are within 6.0 blocks of the nearest point of the body,
  8.0 in Creative: the attribute `entity_interaction_range` plus 3. Six kinds from 0.4 to 1.4
  blocks wide, in steps of 0.05 blocks, gave the same.
- Animals that were struck run from place to place, up to 5 blocks away along each axis, and
  stop for 2 or 3 ticks at each. They do so for 40 to 64 ticks, goats for 108 to 148.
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

16 hunts of each kind, with a player who stands, and with one who steps 4 blocks aside six times
(25 to 27 December 2026):

- Zombies, endermen, silverfish and endermites hunt in rounds of 20 ticks. A round begins with a
  new way. One whose way ends stays there until the next round and behaves as if it had nothing
  to do: it looks around, and about once in 250 ticks it strolls off and comes back. It strikes
  when it gets there and again when a round begins. So it follows a player who steps aside up to
  20 ticks later.
- Wolves stand at their foe for 19 to 25 ticks after they got there. Four of five follow at once
  when it steps more than a block aside, and the others within 24 ticks. With a foe who stands, 3
  of 16 came near again within 40 ticks. RustMC lets them look for a better place in one of 75
  ticks and find one in a third of these cases, which gives the same numbers.
- Spiders follow within 10 ticks, and come near again after 20 ticks or more, 34 in the middle.
- A wolf or a spider in a leap neither steers nor bites, and its head goes back to its body.
  After the landing it keeps its speed for one tick, in which it can bite, and walks from the
  next one: 0.107, 0.097, 0.088, 0.138 and 0.165 blocks in the ticks around it for wolves.
  Wolves leap only on their way, or right after a blow, and turn back 11 to 26 ticks after it
  without looking at who struck them before.

Not explained: within 0.45 blocks of a player who stands, an official wolf is now and then moved
0.04 blocks farther out in one tick than a push does. RustMC lacks this, so its wolves bounce off
a little slower.

Entity data index 15, bit `04`, shows that a monster is angry.

## Sounds

- After a call an animal is silent for 120 ticks, an ocelot for 900 and a monster for 80. Then
  the chance grows by 1 in 1,000 with each tick.
- The pitch is 1 plus the difference of two random numbers times 0.2. Young animals are
  0.5 higher. Cows have a volume of 0.4, the others 1.
- After a blow a mob is silent for as long as after a call.
- A step is heard every 5/3 blocks, with a volume of 0.15. The way through the air counts, but
  only a mob on the ground is heard, and what is left over counts for the next step. By this rule
  the recorded ways give 18.1 steps for wolves that hunt, 2.9 for those that were struck and 16.8
  for zombies that hunt; 18.1, 2.9 and 16.9 were heard.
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
for a zombie that hunts. The 3 ticks are counted from the tick in which the mob appeared. Blows,
leaps and hops are sent at once. The official server also sends the speed with every move, and
sends both in every tick in which a mob touches a player or a wolf fights; players do not see a
difference, so RustMC does not.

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

That was on 23 December 2026. On 27 December 16 copies of each kind did the same on both servers.
Two values agree now if chance explains the difference (Mann-Whitney test, p of 0.004 or more) or
if it is below 4 %:

| | Stand | Are struck | Run from a player | Hunt |
| --- | --- | --- | --- | --- |
| Cat | 19 of 19 | 22 of 22 | 19 of 19 | |
| Ocelot | 19 of 19 | 22 of 22 | 19 of 19 | |
| Fox | 22 of 22 | 21 of 22 | 19 of 19 | |
| Wolf | 25 of 25 | 30 of 30 | | 28 of 30 |
| Goat | 22 of 22 | 25 of 25 | | |
| Rabbit | 22 of 22 | 25 of 25 | 22 of 22 | |
| Phantom | 19 of 19 | | | 24 of 24 |

Those that hunt animals, and those that die from a blow, were compared in the same way:

| | Goes for prey 5 to 11 blocks away | Is killed |
| --- | --- | --- |
| Cat | 17 of 19 | 22 of 22 |
| Ocelot | 22 of 22 | 22 of 22 |
| Fox | 24 of 25, 22 of 22 and 21 of 22 | 17 of 19 |
| Fox near a stranger | 37 of 37 | |
| Wolf | 31 of 31 | 21 of 22 |
| Goat | | 22 of 22 |
| Rabbit | | 14 of 22 |
| Chicken | | 19 of 19 |

What differs among the hunts is the prey: a rabbit that was just summoned turns its body to one
side for its first ticks on the official server, and there 7 of 48 made their first hop after about
5 ticks and the others after about 12, while on RustMC 24 of 48 made it after 5. The killed rabbits were in another part of
their hop for the same reason. The other values of the killed are in which tick a place is told.

One official fox flew higher after its blow than all others. The ocelots that run were 48, since
two of 19 values differed by chance with 16; of 48 foxes that run 21 of 22 values agree, and they turn
their heads a little more. The two values of the wolf are how long and how
often it walks without a stop while its foe steps aside: official ones bounce off a player faster
([hunts](#hunts)). Other kinds still differ more, armadillos in how they turn their heads and
spiders in how they stay with a player.

In the older table, the number of values differs where other mobs appeared nearby and were heard; those count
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
