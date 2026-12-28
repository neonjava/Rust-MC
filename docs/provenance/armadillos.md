# Armadillos

Measured on the official Java 26.3 server on 24 December 2026, and how RustMC compares.
They were summoned on a plateau of stone with others to fear, and followed by their packets
and with `/data get`.

## Body

- Health 12, speed 0.14, no armor and no attack. They are 0.7 wide and 0.65 high with eyes at
  0.26, the young 0.42, 0.39 and 0.21875.
- They follow and breed for spider eyes, with factor 1.25, and run from fire with factor 2.
  Their loot table is empty; a player who kills one gets experience.
- Entity data: 18, of type 36, tells how far they are rolled up. World files keep `state`
  (`idle`, `rolling`, `scared`, `unrolling`) and `scute_time`. One that is summoned or loaded in
  another state than `idle` stands within two ticks, unless there is danger.

## Rolling up

- They fear monsters of the undead, players who sprint or ride in any game mode, even
  invisible or behind a wall, and whoever hit them. Creepers, spiders, wolves, cows and
  players who walk, stand or sneak do not matter.
- Danger is a body that overlaps their own grown by 7 blocks to the sides and 2 up and down: a
  zombie 7.6 blocks away yes, 7.9 no; 2.5 above yes, 3.1 no; 3.3 below yes.
- They look every 5 ticks, and notice monsters that came every 20.
- Rolling up takes 11 ticks. They stay so for 50 ticks after the last danger and unroll within 30
  more. Danger while they unroll sends them straight back.
- A blow by somebody rolls them up at once, and they do not run. If that one stays near they are
  feared for 100 ticks more. Damage without somebody behind it does not roll them up, and fire
  makes one that is rolled up stand and run.
- They do not start in the air or in water.
- Rolled up, a blow of `n` only does `(n - 1) / 2`, whatever the source, and sounds different
  (`hurt_reduced`). The blow that rolls them up counts in full.
- They glance at a place one block away at the height of their eyes, at most 30 degrees to a side
  of their body, for 45 to 90 ticks (57 new ones that stood, 28 December 2026). The place stays
  where it is: who falls looks up at it, by 40 degrees at most, and who walks past it turns the
  head. While they walk the neck lets the head turn by 32 degrees at most.
- One that a blow rolls up turns its head to where its body points, and tips it to the place of
  its last glance: down by 33 degrees in the second tick of its flight, 40 until it is about to
  land, 21, and 0 on the ground (32 of them, and the same angles in RustMC).
- While danger lasts they peek out every 150 to 450 ticks (entity event 64). Their heads do not
  turn, they are silent, and nobody can feed them.

| | Official | RustMC |
| --- | --- | --- |
| Rolled up after a player began to sprint, in ticks | 15 to 18 | 12 to 16 |
| Unrolls after that player sprinted for 30 ticks | 79 to 82 | 76 to 80 |
| Unrolls after a blow by a player who stays | 148, 151 | 149 |
| Unrolls after a second blow 20 ticks later | 169 | 169 |
| Peeks of 12 armadillos among zombies in 36 seconds | 25 | 21, 25 |
| Fist on one that is rolled up | no health, `hurt_reduced` | the same |

The first two rows start when the script told the server to sprint, so they move by a few ticks
from run to run.

## Scutes

- A grown one sheds a scute every 6,000 to 12,000 ticks (60 new ones lay between 6,108 and
  11,670). The young count down as well, below zero, and shed when they are grown.
- A brush takes a scute off a grown one, rolled up or not, and as often as one likes. It wears
  the brush by 16 and does not touch `scute_time`.

## Spiders

Spiders and cave spiders run from armadillos within 6 blocks: from one 5 blocks away yes, 6.5 no.
They do not mind one that is rolled up.

## World files

A grown and a young armadillo went from the official server to RustMC and back: state, age,
health and `scute_time` were kept, as was one more from RustMC.

## Not done

- Armadillos do not appear by themselves.
- Players who ride count as danger, and armadillos on a leash do not roll up; RustMC has
  neither yet.
- The advancement for brushing one.
