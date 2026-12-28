# How mobs find their way

What animals and monsters do on the official Java 26.3 server when something is
between them and where they want to go, and what RustMC does (23 December 2026).

## What blocks cost

The costs come from minecraft.wiki `Mob AI`, revision 3929102, `Pathfinding
penalties`. A mob adds them to the length of its way, so it takes a detour that is
shorter than the cost.

| Place | Cost |
| --- | --- |
| Lava, cactus, berry bush, powder snow | nobody goes there |
| Fire, lit campfire, on magma | 16; animals do not go there |
| Beside lava, fire, magma, cactus or berry bush | 8 |
| Water, or beside water | 8; nothing for chickens |
| On honey | 8 |

## The shape of a way

352 walks of 10 kinds without a goal, on flat ground, were laid over the ways a search on the
grid finds (25 December 2026). They fit an A* search that goes to all eight neighbours and
counts the straight distance to the goal one and a half times. That gives the order of
slanted and straight steps: fox 54 of 54, wolf 49 of 49, pig 49 of 53, sheep 39 of 41, zombie
36 of 41, cat 31 of 37 and cow 26 of 37. The other walks were cut short.

- The distance to the goal is that to the middle of its block, wherever in it the goal is.
- A mob that sets off from the edge of its block, farther from the middle than where it would turn to
  the next place, goes for that middle first: 11 of 11 walks. It does not if the middle is behind it.
- The way is over as soon as at most one step along an axis is left to the goal. Goats and
  armadillos go all the way.
- A mob turns to the next place when it is within half its width of this one along both axes, or
  within 0.75 less half its width if it is narrower than 0.75: 0.45 for pigs and zombies, 0.55
  for chickens.
- Wide mobs rub past corners for that reason, slowly at the end.
- The height counts as well: less than one block may be missing. With 0.9 rabbits in flight turned
  back in the air to places below them, and their hops were 0.1 to 0.2 blocks shorter.
- One that a leap or a blow took past a place does not go back to it. In RustMC a place is behind
  a mob that is nearer to the one after it than from that place, or than to that place.
- A mob that does not get to the next place in time gives up, for example because a player stands
  in its way. It has 60 ticks for each block that was left when it turned to that place, divided by
  its speed attribute: 200 ticks a block for a cave spider with 0.3. 27 of 29 that pressed at a
  player for 101 to 215 ticks gave up after 197 to 224 ticks a block.

## Open doors

An open door leaves 13/16 of a block, and its leaf stops mobs. In corridors of one block with an open
door half way, zombies, husks and skeletons came through; ten cows, pigs and sheep that walked up to
it stood before it, whichever side it hung on and whichever way it faced (28 December 2026). RustMC
does the same; there they stop a quarter of a block earlier. An open trapdoor stops mobs in the
same way, an open fence gate does not.

## How spiders end a way

76 spiders and cave spiders that hunted a player, on the official server (27 December 2026):

- When its way is behind it, a spider runs on with full speed towards the north-west corner of the
  block its goal is in, and turns by 90 degrees in a tick at most.
- It is there when its feet are less than its width from the middle of that block: 1.4 blocks for
  spiders, 0.7 for cave spiders. The height counts with half a block if it stands on that block. Of
  the corner itself a cave spider is 0.87 away, so it circles there with a radius of about 0.05.
- One that got there and is pushed away stays where it is until it looks for a way again.
- A leap ends the way as well. The body turns to that corner in the air, and its legs push it a
  little that way: 0.12 blocks to the side in 12 ticks.
- A spider goes for the middle of the two cells it is wide, but gets to a place when it is within
  half its width of the middle of the first of them: 7 of 7 had got there at 0.62 to 0.70 blocks
  and not at 0.70 to 0.77.
- If it looks for a way again from the same cell, it gets the way it already went, and that is
  behind it. So it only runs on, and turns round at 0.90 blocks from the player where one on a new
  way comes as near as 0.70: 203 times of 213.
- One that finds the way it is on goes on with it, and does not get more patient. A cave spider that
  circled at the corner and then went for the middle pressed at the player for 147 to 156 ticks in 30
  of 42 cases, and circled again.

- The pause until a spider looks for a way again begins when it sets off, not when it gets there.
  Of 53 cave spiders that gave up, 13 came again within 5 ticks and half within 13. Those that got
  there came again after 28 ticks in the middle.

## How it was compared

18 rooms of 17 by 11 blocks were built on the official server with `/fill`. In each
one a mob stood 12 blocks from a player who did not move, on Easy. The player's own
client recorded where the mob was. RustMC then ran on a copy of the same world. Cows
followed a player with wheat and began 9 blocks away.

A run counts as the same if the mob gets to the player on both servers or on neither
(cows and creepers stop a little before).

| Room | Zombie on the official server | Zombie on RustMC |
| --- | --- | --- |
| Open | there after 10.5 blocks | 10.3 |
| Wall, gap at the side | 13.4 | 13.3 |
| Trap with its opening behind the mob | 14.5 | 14.6 |
| Fence, gap at the side | 13.4 | 13.3 |
| Ditch 6 deep with a bridge | 14.3 | 15.4 |
| Ditch 2 deep, no bridge | stays in the ditch | stays in the ditch |
| Lava with a bridge | 14.3 | 15.4 |
| Water 1 deep | 10.4, through the water | 10.4, through the water |
| Water 2 deep | sinks and stays | sinks and stays |
| Steps to a platform 3 high | 13.6 | 13.6 |
| Tunnel through a wall, away from the straight way | 19.1 | 19.2 |
| Player walled in | waits at the wall | waits at the wall |
| 3 down | 10.4 | 10.4 |
| 5 down, steps at the side | jumps, 1 hit | jumps, 1 hit |
| Magma with a bridge | 14.3, over the bridge | 14.4, over the bridge |
| Cactus with gaps | 14.5, around them | 14.4, around them |
| Maze of three walls | 29.0 | 30.2 |
| Slabs and carpet | 10.5 | 10.3 |

| Mob | Same end | Before mobs looked for ways |
| --- | --- | --- |
| Zombie | 17 or 18 of 18 | 8 of 18 |
| Cow | 15 of 18 | 10 of 18 |
| Spider | 16 of 18 | not measured |
| Creeper | 15 of 18 | not measured |

One run each; the official zombies ran twice, with the second run shown. RustMC's
zombies ran again on 24 December 2026, when they had learned to sink. The runs differ in
one room, 5 down, where the edge hides the player at first. There 42 of 54 official
zombies arrived within 20 seconds, most of them straight away, and 197 of 378 on RustMC,
which wander about until they see the player.

## What differs, and why

- How far a mob sees (`follow_range`) limits how much of its surroundings it looks
  through. Official zombies with a range of 16 instead of 35 stayed in the trap and
  ran over the magma; with 20 they got out of the trap; with 25 they also took the
  bridge. RustMC's limit grows with the range too, but its search needs fewer places,
  so cows and creepers get out of the trap and through the tunnel where official ones
  stay, and creepers walk around a pool where official ones swim.
- Official spiders and creepers did not jump 5 blocks down. A cow up there is too far
  from the wheat and comes only if it happens to wander closer, on both servers.

## Our own choices

The way is searched with A* among the places a body of that size really fits into, by
the shapes in [explosions.md](explosions.md). One search looks at no more than 8 places
for each block of range, all mobs together at about 1,500 in one tick, and a mob waits
at least half a second between two searches. Before it goes to the next place it looks
whether that is still safe, since players dig and pour lava. The way to somebody in the air
leads to the ground below them. The tests in
`crates/rustmc-server/src/server/game/paths/tests.rs` walk through the same kinds of
rooms.
