# Mobs on ladders and vines

How monsters and animals climb on the official Java 26.3 server. Watched on 28 December 2026 in
two worlds made for it, with four mobs of each kind in shafts of one block and twelve zombies in pits
four blocks deep and two blocks long, at night.

## In a shaft

| Mob, height | What is in the shaft | Way down | Hurt |
| --- | --- | --- | --- |
| Zombie, 13 | nothing | free fall, 1.5 seconds | yes |
| Zombie, skeleton, creeper, enderman, rabbit, 13 | ladder, vine or twisting vines | 0.15 blocks a tick, 4.4 seconds | no |
| Chicken, 13 | ladder | 0.114 blocks a tick, as in the air | no |
| Zombie, 13 | ladder in the lowest block only | free fall up to there | no |
| Zombie, 14 | ladder with an open trapdoor on top, both facing south | slides from the trapdoor on | no |
| Zombie, 14 | the same, the trapdoor faces east | slides from the ladder on | no |

Pigs and cows are too wide for the shaft with a ladder and stay on top.

## Up

- Who is stopped by a wall while its feet are in such a block goes up by 0.1176 blocks a tick:
  0.2, less gravity (0.08), times 0.98.
- Spiders go up any wall with the same speed. Three of them needed 5.5 seconds for 12 blocks.

## Out of a pit

Zombies in a pit with a ladder at one end walked to the ladder. When they set off again, for the
other end, they jumped, went on to the side that they had turned to by then, and did not turn
any more until they landed. So they pressed against the wall beside the ladder and climbed up to
the edge. 10 of 24 had been at the top after 45 seconds.

With an open trapdoor instead of the ladder they jumped in the same way and came down again (6 of
6 pits). With vines none jumped, and none came up in 40 seconds.

## RustMC

The same speeds, and nobody is hurt. 9 of 24 zombies were at the top after 45 seconds, and 4 of 6
jumped at the trapdoor.

Not done: players are not held to 0.15 blocks a tick, and rabbits do not hop in a shaft with a
ladder.
