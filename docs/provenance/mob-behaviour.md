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
  of three cases if they stand. The first time it is 133 of 300 (28 December 2026).
- Armadillos set off again at once after half of their walks, with 2 to 3 ticks lost to slowing down
  and speeding up. Otherwise they rest for 30 to 60 ticks, once or more often. The first time 83 of
  234 set off.
- A new animal does nothing in its first 4 ticks. A goat that sets off then has gone 0.43 blocks
  after 10 ticks, an armadillo 0.21.
- Cats and ocelots stroll with factor 0.8, all other animals with 1 but rabbits.
- Mobs made with `/summon` look south at first.

Measured on 28 December 2026 with 6 to 8 mobs of each of 25 kinds and one player in Creative, at
night, on a flat world:

- Mobs only set off while a player is within 32 blocks, and for 100 ticks after that. Cows and
  zombies went this far on average in 90 seconds:

  | Blocks to the player | 10 | 20 | 28 | 31 | 34 | 40 | 60 |
  | --- | --- | --- | --- | --- | --- | --- | --- |
  | Cow | 58 | 41 | 24 | 25 | 4 | 0 | 1 |
  | Zombie | 53 | 50 | 24 | 15 | 1 | 0 | 0 |
  | Cow in RustMC | 54 | 41 | 35 | 17 | 2 | 1 | 0 |

- Spectators do not count: with only one, even mobs beside them stay where they are.
- A name tag or `PersistenceRequired` does not change it. Goats, armadillos and slimes go on, and
  so do those that hunt or flee. Heads turn as always.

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

- A head turns up to 10 degrees per tick, and up to 30 towards prey.
- To food in somebody's hand it turns up to 95 degrees, but goats and armadillos turn it 10. Players
  with food stood in front of 16 animals of each of 8 kinds and were then behind them: the heads
  were 95 degrees round after one tick and there after two (28 December 2026).
- In the tick in which a mob begins to walk back the way it came, its head gets 75 degrees round:
  the neck holds it back before the body turns, and again after that.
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
- Armadillos glance at a place beside them (armadillos.md) for 45 to 90 ticks, every 150 to 250 ticks, also while
  they walk.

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
- Zombies, husks, zombie villagers and drowned get a random resistance from 0 to 0.05 when they are
  new, saved as the modifier `random_spawn_bonus` of `knockback_resistance`. A blow moves them less
  by this share. Mobs made with data have none.
- A drowned in the air falls faster than others, by another 0.008 in each tick.
- Two bodies that overlap push each other. Along the longer side of the gap a push moves
  a mob 0.05 × √gap, at most 0.05, and along the other side in proportion. Two mobs push
  each other twice per tick, and a player pushes a mob twice, see below. 18 pairs of spiders at gaps from
  0.2 to 1.2 blocks, straight and diagonal, and 24 pairs of zombies, spiders,
  cows and chickens gave these numbers.

## Food and young animals

Animals of eight kinds, 16 of each, saw food given to a player 6 or 7 blocks away, stood at that
player, and followed when the player walked past at 0.212 blocks a tick (27 December 2026).

- Cows, sheep, pigs, chickens and rabbits set off at once. They think of the food in every second
  tick and stop 2.5 blocks away, so they get a tick farther in every second case.
- They look for a new way whenever the player enters another block.
- Goats and armadillos notice food after 4 to 23 ticks. While they are on their way the player may go
  on 2.5 blocks from the middle of the block their way leads to before they look for a new one.
- Goats set off when the player is 2.6 blocks away and see the player one tick late. Armadillos stop
  at 2 blocks, or one step after they came into a block that is two steps from that of the player:
  2.35 blocks away for 11 of 16.
- A young animal runs to a grown one of its kind within 8 blocks and stops within 3.

- A sheep that stands on grass begins to eat in 1 of 1,000 ticks and a young one in 1 of
  50 (minecraft.wiki `Sheep`, revision 3940290; 14 meals of grown sheep in 13,900 ticks
  fit that). `Entity Event` 10 lowers its head. In all 72 meals the grass block became
  dirt 35 ticks later, with the effect of a broken block (`World Event` 2001).

## What players do for animals

Each click was made on both servers with a second player 5 blocks away, 28 December 2026.

| Click | Seen as a swing by | Heard | Happens |
| --- | --- | --- | --- |
| Food at a grown animal | everybody, also who clicks | pigs, cats, foxes and armadillos eat; goats twice, from the goat itself | hearts, `entity_event` 18 |
| Food at a young animal | the others | the same | it grows, and shows one `happy_villager` spark every 4 ticks for 40 ticks |
| A bone at a wild wolf | everybody | | `entity_event` 6 or 7 |
| Fish at a wild cat or an ocelot | the others | the cat eats | `entity_event` 6 or 7, for ocelots 40 or 41 |
| An empty hand or dye at one's own cat or wolf | the others | | it sits or stands up, or its collar changes |
| Shears at a sheep | everybody | `entity.sheep.shear`, from the sheep | 1 to 3 single wool items 1 block above its feet |
| Dye at a sheep | the others | `item.dye.use`, from the sheep | |
| A bucket at a cow or goat | the others | `entity.cow.milk` at the player, not for who milks | |
| A brush at an armadillo | the others | `entity.armadillo.brush` | |
| Shears at a bogged | the others | `entity.bogged.shear`, from the bogged | 2 mushrooms at its head |

- **Growth.** A fed young one gains a tenth of the time it has left, in whole seconds: from
  23,988 ticks to 21,608, from 1,978 to 1,798, from 378 to 358. With 88 left it gains nothing.
- **Wild wolves** take meat and show hearts, but have no young. A cat takes fish also from
  a stranger.
- **The same colour twice** makes a cat sit or stand up, and does nothing to a wolf.
- **Cats and ocelots** that see a fish beside them for the first time wait for it. They only
  run if the player then moves or turns.
- **Young** appear 60 ticks after the second one was fed, at the feet of the parent that was
  ready first. The parents walk towards each other until they touch.

## Hunts

| | |
| --- | --- |
| Zombies, spiders, creepers, endermen, silverfish and endermites set off | 22 ticks after they appear, or 20, 40, 60 … later |
| Skeleton notices a player | 1 in 10 per tick |
| Reach | 0.83 blocks between the two bodies |
| Between two hits | 20 ticks; the monster steps up with each hit and is pushed back out |
| Zombie raises its arms | 4 ticks after it sets off, and from 10 ticks before its next hit; between two rounds they are down |
| Spider leaps | from 2 to 4 blocks away, 0.4 forward and 0.4 up |
| Skeleton circles | after it has seen its target for 20 ticks, within 15 blocks, between 7.5 and 13 blocks away; every 20 ticks it turns round in 3 of 10 cases, in each direction by itself |
| Creeper | swells as soon as it notices somebody within 3 blocks, also in the air, and stands; hisses at half pitch |

16 hunts of each kind, with a player who stands, and with one who steps 4 blocks aside six times
(25 to 27 December 2026):

- To notice somebody and to set off are two things. A player who could be hunted only from tick 40,
  45, 50 or 55 on was noticed in one of 10 ticks, but the monsters set off in tick 42 or 62. One that
  is in the air at that moment waits for the next, but drowned do not.
- Zombies, creepers, endermen, silverfish and endermites hunt in rounds of 20 ticks. A round begins
  with a new way. One whose way ends stays there until the next round and behaves as if it had nothing
  to do: it looks around, and about once in 250 ticks it strolls off and comes back. It strikes
  when it gets there and again when a round begins, and takes its first step one tick after that.
  So it follows a player who steps aside up to 20 ticks later. In the block of its foe it still
  goes to the middle, until less than 0.45 blocks are missing.
  From a block beside that it takes one step with every round, however near it is: silverfish and
  endermites stand 0.50 to 0.61 blocks away and step in every 20 ticks (28 December 2026).
- What is left of a speed along an axis is lost below 0.003 blocks a tick, but a step is not: a
  silverfish 0.019 blocks beside its line came 0.001 nearer in every tick until it was on it.
- It strikes after its step in a tick. Zombies struck first with 1.43 blocks between them and the
  player, and came from 1.54.
- Wolves stand at their foe. When it stepped more than a block aside, 79 % of 105 followed at once,
  also those that had stood for 8 ticks only. The others did so 17 to 40 ticks after they got
  there. With a foe who stands, one of three wolves came near once more, 8 to 81 ticks after it got
  there, and all 32 stood still for the 220 ticks after that. When the foe had just stepped aside
  it was one of four within 19 ticks.
- Spiders look for a way again and again, also while they go: at once when the player stepped more
  than a block aside, and else in one of 20 ticks. After each look they wait for 4 to 10 ticks, or
  19 to 25 when they had that way behind them.
- After a leap they set off again 2 ticks after the landing, and look angry from that tick on, which
  was 12 ticks after they took off for 258 of 330. They also do so when they had begun to follow the
  player just before the leap, but one that leaps twice within 20 ticks and set off in between
  waits for the rest of them. In the tick of a leap they do not set off. How they end a way is in
  [mob-paths.md](mob-paths.md#how-spiders-end-a-way).
- The legs of a spider push on in a leap, to where its body points: with 0.1 blocks a tick in the one
  in which it takes off, as on the ground, and with 0.006 in the air. It gets 1.99 blocks far in the
  nine ticks after that one.
- A wolf or a spider in a leap neither steers nor bites, and its head goes back to its body.
  After the landing it keeps its speed for one tick, in which it can bite, and walks from the
  next one: 0.107, 0.097, 0.088, 0.138 and 0.165 blocks in the ticks around it for wolves.
  Wolves leap only on their way, or while they wait to set off. When they do that is in
  [wolves.md](wolves.md#anger).

### Mobs next to a player

The official server moves its own copy of a player as well, though the client decides where the
player is. In each tick:

1. A mob that overlaps the player is pushed from where the player is. It is the turn of mobs to
   move before that, so a hit moves the copy from the next tick on.
2. The copy moves with the speed that hits and mobs gave it, and stops at walls. A mob that
   still overlaps it is pushed once more, from there.
3. The speed shrinks to 0.546 on the ground and to 0.91 in the air. The next tick begins at the
   place that the client tells.

A mob pushes the copy as hard as the copy pushes the mob. A hit halves the speed, adds 0.4 away from
whoever struck, and throws the copy up for 5 to 8 ticks.

This was found from the ways of mobs at players who stood still (27 December 2026). The share of
ticks in which the rule gives the next place of the mob to within 0.004 blocks:

| | Ticks | With both pushes | With the first alone |
| --- | --- | --- | --- |
| Cave spiders | 3,509 | 94 % | 33 % |
| Spiders | 504 | 90 % | 75 % |
| Endermen | 90 | 76 % | 54 % |

Harm that does not come from a hit, such as poison, tells the client this speed after the next
step of the copy: 94 % of the told speeds were the same to the last digit.

Entity data index 15, bit `04`, shows that a monster is angry.

## Burning animals and water

Twelve of each kind were dropped into a fire on the official 26.3 server, with a pool of 2 by 3 blocks
four blocks away, and cows beside one or two blocks of water at 40 other places (28 December 2026).

| Kind | In the pool, official | After, in seconds | RustMC | After |
| --- | --- | --- | --- | --- |
| Cow | 12 | 0.8 | 12 | 0.6 |
| Pig | 12 | 1.1 | 12 | 0.9 to 1.4 |
| Sheep | 12 | 1.1 to 1.3 | 12 | 1.1 to 1.4 |
| Chicken | 12 | 1.0 | 12 | 0.8 |
| Cat, wolf | 12 | 0.7 | 12 | 0.6 |
| Fox | 12 | 0.5 | 12 | 0.4 |
| Goat | 12 | 0.8 to 2.2 | 12 | 0.6 |
| Rabbit | 12 | 1.1 | 8 to 11 | 1.4 |
| Armadillo | 12 | 1.3 to 3.5 | 12 | 1.1 to 1.4 |
| Ocelot, zombie, creeper, spider | 0 | | 0 | |

- At the start of each leg of its flight an animal that burns looks for water up to 5 blocks to each
  side and 1 up or down. It takes the one with the fewest steps along the axes; among equals the one
  farther west, then the lower one, then the one to the south.
- Streams, seagrass and waterlogged blocks count. So does water that it cannot get to: it runs as
  close as it can and stays there. RustMC takes the same water at all of these places.
- Without water that near it runs about as after a blow.
- Ocelots do not panic. One that burns stays where it is, and so does one that was struck by a player
  in Creative. They only run from people.

Rabbits differ: some of RustMC's hop past the pool, or burn before they reach it.

## What the ground does to them

Measured on the official 26.3 server on 28 December 2026: zombies that hunted across strips of 14
blocks, and cows that fell from 5 blocks onto patches of the same blocks and were struck there.

| Ground | A zombie needs, in ticks | A blow carries a cow in three ticks |
| --- | --- | --- |
| Grass, soul soil, mud | 120 | 0.817 blocks |
| Ice, packed ice | 126 | 1.08 |
| Blue ice | 120 | 1.09 |
| Soul sand, honey | 207 | 0.567 |
| Slime | 7.5 blocks in 14 seconds | |
| Cobweb | 3 blocks in 14 seconds | 0.1 |
| Berry bush | not entered | 0.32 |
| Powder snow | not entered | 0.36 |

These rules give the same values, and RustMC follows them:

- A mob keeps the slipperiness of the ground times 0.91 of its speed: 0.6 for most blocks, 0.8 for
  slime, 0.98 for ice and 0.989 for blue ice. Its feet push less by the third power of 0.6 through
  that value, so it gets hardly faster on ice, but needs long to start and to stop.
- Soul sand and honey leave 0.4 of the speed, also right above them. The block that counts is the
  one half a block below the feet. Jumps from honey are half as fast.
- Slime leaves 0.4 of the speed, and a little more to who moves up or down, up to 0.1 blocks per tick.
- Webs leave a quarter of each step to the side and a twentieth down, berry bushes 0.8 and 0.75,
  powder snow 0.9 and 1.5. All speed is gone after the step.
- Slime gives back the whole speed of a fall and beds three quarters. The speed is the one at the
  moment of the touch: it grows within the tick by the part of it that went by. With that a cow's
  way over 60 ticks agrees to 0.006 blocks, and without it is up to 0.2 off.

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
- Calves, piglets, chicks and kittens are born classic: 12 of 12 of each of two pairs, also when
  both parents had another voice. Puppies get any voice, whatever their parents have.
- Cows, pigs and chickens have a look, saved as `variant`: `cold`, `temperate` or `warm`. A new one
  has that of its biome, by the biome tags `spawns_cold_variant_farm_animals` and
  `spawns_warm_variant_farm_animals`. The entity data shows it unless it is temperate: index 18
  with type 23 for cows, 19 with 28 for pigs and 18 with 30 for chickens, 0 for cold and 2 for
  warm. A young one has the look of one of its parents: of 144 calves, piglets and chicks of a
  cold and a warm one, 69 were cold. Cold chickens lay blue eggs and warm ones brown eggs
  (`loot_table/gameplay/chicken_lay.json`).
- Young pigs and chickens have sounds of their own, such as `entity.baby_pig.ambient`.

## Packets

The official server sends a mob every 3 ticks at most, with `Update Entity Position` (54),
`Update Entity Position and Rotation` (55) and `Update Entity Rotation` (57). RustMC uses
the same ones, and only sends a move that a player would not work out alone. It sends
less than the official server for that reason: about 54 bytes per second instead of 161
for a zombie that hunts. The 3 ticks are counted from the tick in which the mob appeared. After
400 of these reports the whole position comes again, so every 1,203 ticks for a mob that is not
struck (six cows, 130 seconds). Blows,
leaps and hops are sent at once, with the speed, and so are pushes: zombies that touched a player
were sent again after one tick 87 % of the time, and cows put 0.3 blocks apart in each tick until
they were apart. A mob whose entity data changes, such as when it gets angry, is sent in that tick
too: 596 times of 596 for cave spiders. What players and arrows do to a mob between two ticks is
told before its next step: the speed, the place where it was struck if that is not known yet, the
entity data, the head and the speed once more. The first place after the push follows with the next
regular report (24 blows on cows, 28 December 2026). The official server also sends the speed with every other move; players do not see
a difference, so RustMC does not.

## Whom it notices, and when it gives up

28 December 2026. Around each of ten players stood 40 monsters of a kind at distances up to a
little over their range (zombies and husks 35 blocks; creepers, skeletons, strays and spiders 16).
Those that came show from how far a player is noticed:

| Player | Part of the range | Zombies: official | Zombies: RustMC |
| --- | --- | --- | --- |
| stands | 1 | 36 of 40 came | 38 |
| sneaks | 0.8 | 28 | 30 |
| invisible | 0.07, but at least 2 blocks | 6 | 5 |
| invisible, four pieces of armor | 0.7 | 27 | 27 |
| invisible, one piece | 0.7 × 1/4 | 7 | 8 |
| invisible, sneaks, four pieces | 0.7 × 0.8 | 30 | 22 |
| wears a zombie head | 0.5 | 22 | 19 |
| wears a creeper head or a carved pumpkin | 1 | 37 | 36 |
| sneaks with a zombie head | 0.5 × 0.8 | 18 | 17 |

Some that wander come near by chance. Creepers are fooled by their own head as well; husks and
strays are not by those of zombies and skeletons. That skeletons are is from minecraft.wiki (`Mob
Head`), because they keep their distance and the way they go shows little.

None of this helps against a monster that hunts already. It gives up when the player is out of its
range, or when it has not seen them for 60 ticks: skeletons whose player was put behind a wall
lowered their bows after 62 to 67 ticks, RustMC's after 61 to 65. Players who came back after 40 or
55 ticks were still hunted.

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
| Cat | 19 of 19 | 21 of 22 | 19 of 19 | |
| Ocelot | 19 of 19 | 21 of 22 | 19 of 19 | |
| Fox | 22 of 22 | 22 of 22 | 22 of 22 | |
| Wolf | 25 of 25 | 30 of 30 | | 28 of 30 |
| Goat | 22 of 22 | 25 of 25 | | |
| Rabbit | 22 of 22 | 25 of 25 | 22 of 22 | |
| Phantom | 18 of 19 | | | 24 of 24 |

Those that hunt animals, and those that die from a blow, were compared in the same way:

| | Goes for prey 5 to 11 blocks away | Is killed |
| --- | --- | --- |
| Cat | 32 of 34 | 22 of 22 |
| Ocelot | 22 of 22 | 18 of 22 |
| Fox | 25 of 25, 22 of 22 and 21 of 22 | 20 of 22 |
| Fox near a stranger | 37 of 37 | |
| Wolf | 29 of 31 | 24 of 25 |
| Goat | | 22 of 22 |
| Rabbit | | 20 of 25 |

What differs among the hunts is the prey: a rabbit that was just summoned turns its body to one
side for its first ticks on the official server, and there 7 of 48 made their first hop after about
5 ticks and the others after about 12, while on RustMC 24 of 48 made it after 5. The killed rabbits were in another part of
their hop for the same reason. The other values of the killed are in which tick a place is told.

With 4,359 values about 17 differ by chance alone, such as those of the struck cats. The ocelots that run were 48, since
two of 19 values differed by chance with 16; of 48 foxes that run 21 of 22 values agree, and they turn
their heads a little more. The two values of the wolf are how long and how
often it walks without a stop while its foe steps aside: official ones bounce off a player faster
([hunts](#hunts)).

The other kinds were compared in the same way:

| | Stand | Are struck | Are killed | Hunt | In the sun |
| --- | --- | --- | --- | --- | --- |
| Cow | 22 of 22 | 25 of 25 | 21 of 22 |  |  |
| Pig | 22 of 22 | 25 of 25 | 17 of 19 |  |  |
| Sheep | 22 of 22 | 25 of 25 | 18 of 22 |  |  |
| Chicken | 22 of 22 | 25 of 25 | 18 of 19 |  |  |
| Armadillo | 22 of 22 | 36 of 37 | 26 of 28 |  |  |
| Zombie | 22 of 22 | 24 of 28 | 27 of 27 | 22 of 24 | 27 of 28 |
| Husk | 22 of 22 | 27 of 27 | 25 of 27 | 23 of 24 | 22 of 22 |
| Zombie villager | 22 of 22 | 27 of 27 | 23 of 27 | 22 of 24 | 28 of 28 |
| Drowned | 22 of 22 | 27 of 28 | 26 of 28 | 21 of 25 | 28 of 28 |
| Skeleton | 22 of 22 | 34 of 34 | 32 of 34 | 30 of 31 | 28 of 28 |
| Stray | 22 of 22 | 32 of 34 | 29 of 34 | 29 of 31 | 28 of 28 |
| Bogged | 22 of 22 | 30 of 34 | 31 of 34 | 28 of 31 | 28 of 28 |
| Parched | 21 of 22 | 28 of 34 | 30 of 34 | 28 of 31 | 22 of 22 |
| Spider | 22 of 22 | 25 of 28 | 25 of 28 | 21 of 25 | 22 of 22 |
| Cave spider | 22 of 22 | 24 of 28 | 26 of 27 | 16 of 24 | 22 of 22 |
| Creeper | 16 of 16 | 22 of 23 | 23 of 23 | 20 of 20 | 16 of 16 |
| Slime | 28 of 28 | 39 of 39 | 39 of 42 | 33 of 33 | 28 of 28 |
| Enderman | 19 of 19 | 26 of 28 | 21 of 24 | 19 of 19 | 19 of 19 |
| Witch | 19 of 19 | 28 of 31 | 27 of 31 | 27 of 28 | 19 of 19 |
| Silverfish | 19 of 19 | 20 of 25 | 20 of 22 | 17 of 22 | 19 of 19 |
| Endermite | 19 of 19 | 24 of 24 | 18 of 19 | 19 of 21 | 19 of 19 |

After the changes to [fights](fights.md) the 182 scenes below gave 4,533 of 4,777 values that agree,
and 96 scenes in full; there are more values because steps on soft paws and blows are now
heard. With 48 copies a struck fox ran more than an official one; that was corrected later
([foxes](foxes.md#after-a-blow-28-december-2026)).

On 28 December 2026 all scenes, now 192, were recorded twice on the official server, because chance
alone makes values differ. RustMC lies within what the two recordings show in 4,876 of 4,946 values
(98.6 %). Against the first recording alone it agrees in 97.5 % of 5,136 values, and the second
official recording in 99.3 %. After rabbits and the way monsters
notice players were corrected, it is 5,016 of 5,063 (99.1 %). Weakest are rabbits that follow food,
whose first turn of the head takes a tick longer, and silverfish that hunt. The 60 scenes with
struck, killed and frightened mobs were replayed after the changes for struck foxes: 1,743 of 1,752.
After the corrections of the same day to wolves, slimes and the ground all scenes, now 193, were
replayed once more: 99.8 % of 5,094 values.

Monsters above a player: 48 zombies stood on platforms 5 blocks up, 4.5 blocks from the edge, with a
player 12 blocks away below. Twice on each server, 26 and 27 of them reached the player within 20
seconds on the official one and 21 and 27 on RustMC; 30 and 31 against 30 and 28 raised their arms.
48 skeletons in closed corridors noticed a player through the same 16 kinds of gaps: over a slab,
through short grass, water, a cobweb and an open door, but not through glass, leaves, a fence, bars,
a gap at the feet or one above the head.

Beside a player: 48 of each, twice on the official server, with a player 12 blocks away who stands,
and one who steps 4 blocks aside six times. Values of 24 that agree:

| | Stands: before | Now | Steps aside: before | Now |
| --- | --- | --- | --- | --- |
| Zombies | 24 | 24 | 19 | 23 |
| Spiders | 20 | 23 | 20 | 23 |
| Cave spiders | 22 | 24 | 17 | 24 |

What is left: the heads of zombies point away from their bodies in 39 % of the ticks, and in 33 % on the
official server.

The older rounds, against one recording:

All 182 scenes of both rounds together: 4,124 of 4,359 values agree, and 97 scenes in every value.
What the others are:

- Those that are killed: in which tick a place is told, which also changes the highest one.
- Skeletons, strays, bogged and parched that are struck turn their heads a little more.
- Arrows: in the official recording skeletons of another scene shot nearby.
- Endermen that stood near endermites attacked them on the official server. RustMC's do so since then.

In the older table, the number of values differs where other mobs appeared nearby and were heard; those count
as different. So do the smaller numbers of packets and bytes, which are wanted.

24 mobs of all eight kinds that RustMC saved were there on the official server, with their
voice types, and 24 that the official server saved were there on RustMC.

What still differs:

- Hunted animals turn their heads a little faster.
- Endermen and phantoms were not tried with players who sneak, are invisible or wear a head.

## Our own choices

At most 8 bodies push one mob in a tick, so a dense crowd costs no more than a loose one.
Too many in one place are hurt ([game rules](game-rules.md)).
Young animals find the grown ones through squares of 8 blocks instead of comparing every
pair. Mobs that no player sees are not pushed.
