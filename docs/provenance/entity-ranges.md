# From how far away entities are seen

How far away the official Java 26.3 server shows entities to a player, and what RustMC does
(27 December 2026).

## How it was measured

One entity of each kind stood every 4 blocks along a straight line. A scripted player with a
view distance of 14 chunks asked for 15, stood at one end and recorded which of them the server
sent. A second run had a view distance of 4 chunks.

| Range | Shown |
| --- | --- |
| 160 blocks | cows, pigs, sheep, chickens, ocelots, wolves, goats, armadillos, slimes, lit TNT, falling blocks, armor stands, boats |
| 128 blocks | cats, rabbits, foxes, all other monsters, minecarts |
| 96 blocks | items, experience orbs |
| 64 blocks | arrows, tridents, splash potions |

- The range is a circle. The height does not count.
- It is never more than the view distance: with 4 chunks nothing farther than 64 blocks away was
  sent.
- An entity must also stand in a chunk that the player has.

## What RustMC does

The same, for the kinds it has. Players see each other as far as their chunks reach, and
lightning is sent as far. How far official players see each other was not measured.

## How a new entity is shown (28 December 2026)

Recorded on the official 26.3 server for 12 kinds of mob, a thrown item, an
experience orb, falling blocks and a player who joined, each with another player
who watched.

- All packets that show an entity stand between two `Bundle Delimiter`: `Add
  Entity`, then its entity data, attributes and equipment, as far as they are not
  the default. A client applies a bundle in one go, so nobody sees a sheep in
  white before its color comes. An orb, which has no more to tell, is a bundle of
  one packet.
- For an entity that is new in the world the official server sends the same data,
  attributes and equipment again in the next step. RustMC leaves that out, since it
  tells clients nothing.
- The official server also tells the walking speed of zombies, slimes and
  endermen as an attribute. RustMC leaves it out: clients do not move mobs by it.

RustMC sends the same bundles for all entities it has. No packet can get between
the parts, since a bundle waits in the queue of a connection as a whole.
