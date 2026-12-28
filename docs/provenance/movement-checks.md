# Movement checks

Measured on 22 December 2026 on the official Java 26.3 server, on a flat world.
Test players sent moves and we noted whether the server took them, sent the
player back, or disconnected them. The cases are repeated in
`server/game/movement/pace.rs` and `server/game/movement/walls/tests.rs`.

## Moves in a tick

- Two changes of position without an end of the client's tick between them
  disconnect the player with `multiplayer.disconnect.invalid_player_movement`.
  Turning as well does not.
- The n-th move since the last server tick is undone if it ends further from
  where that tick began than the root of 100 × n blocks. With more than five
  moves, n is 1. So one move of 10 passes and one of 10.1 does not; two of 6
  pass, three do not; of ten moves of 2 the sixth is undone. This holds in every
  game mode.

## Blocks

- A move is undone if the player would reach into a block they were not in
  before. 0.0000001 of a block passes, 0.00001 does not. Who is inside a block
  already may move on.
- A move is undone if blocks on the way stop it more than a quarter of a block
  short of its end, sideways. The server moves up or down first and lets a player
  step up 0.6. Creative players may pass a wall this way, not end in it;
  spectators may do both.
- How far a move went up or down is not compared: a move through a ceiling to a
  free place passes.
- Stairs, slabs, carpets, ledges, jumps on a block and cobwebs pass at every
  speed tried.

## Hovering

- A player who for 80 ticks does not sink, or sinks 0.03 a move, is disconnected
  with `multiplayer.disconnect.flying`; one who sinks 0.05 is not.
- Creative players, and players on a ladder, in water, beside a block or with
  levitation are not. Slow falling is no excuse.

## Comparison

RustMC opened the world of the official server and got the same 112 cases. All
came out the same but hovering with levitation, which RustMC does not have. Moves
that are sent in one go can fall into two server ticks; then both servers accept
some they would undo otherwise.

The real 26.3 client then played a course on RustMC: it walked, sprinted, jumped,
swam, crawled, climbed and sneaked past stairs, slabs, doors, fences, walls,
panes, bars, water, ice, slime and ladders, and through a field of random blocks
for a minute. No move on the course was undone. One was undone after a teleport
to a place that was not generated yet: the client falls for one tick there, and
was put back where it should be.

## Shapes of blocks

Measured on 28 December 2026. 1,576 block states, one of each look, stood alone in the air. Players
in Creative tried to end a move beside, below, above and in each of them, and we noted which moves
were undone. First they searched for the outline of each block, to a sixteenth of a block. Then
they went to the same 40 places around each block, and to 100 around those that have several parts,
such as beds, bells, cauldrons and anvils, on both servers.

- Of 72,220 answers all but 259 are the same, those for bamboo, dripstone and sulfur spikes, which stand
  a little aside by a rule of their place.
- Open doors and trapdoors still stop a player at the side where they stand.
- The bulb of a pitcher crop reaches a part into the farmland and stops a player at every age.
- `server/game/movement/walls/around.txt` has the answers of the official server for 211 states.

## What others are told of

Measured on 27 December 2026 with two players: one moved, the other noted every packet.

- A jump is told with a speed of 0.42 upward, and 0.2 forward if the player sprints.
- Who enters water is heard with a volume of 0.2 × the root of 0.2 × (x² + z²) + y² of the
  speed at which the server thinks they fall, at most 1. Falls gave:

  | Blocks | 1 | 2 | 4 | 5 | 13 | 25 |
  | --- | --- | --- | --- | --- | --- | --- |
  | Volume | 0.016 | 0.031 | 0.061 | 0.075 | 0.181 | 0.311 |

  From 0.25 on it is `entity.player.splash.high_speed`.
- Swimming is heard every 5/3 blocks, by the same rule with 0.35 instead of 0.2: 0.028 in
  falling water and 0.009 in still water.
- Mobs and arrows splash and swim by the same rule, with the sounds of animals, of monsters
  or of their own.
- Who slides down honey is heard, and seen with Entity Event 53, in one of five ticks each,
  and does not fall.

## Not the same

- Bamboo, dripstone, sulfur spikes, scaffolding, powder snow and moving blocks do not stop a
  player. Their shape depends on their place, on who meets them or on time.
- The server takes the smaller body where the client may have changed it
  already, and a swimming one in water.
- There is no levitation in RustMC yet, and no `allow-flight` setting.
