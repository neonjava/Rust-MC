# Fights

What the official Java 26.3 server does when players and mobs strike, recorded on 26 and
27 December 2026 with two scripted players, one who fights and one who watches from a few
blocks away. The same steps were then played on RustMC. Attack speeds, damage and which
damage type has which sound come from the official item and registry reports.

## A blow of a player

A blow does `damage * (0.2 + 0.8 * f * f)`, with `f = min(1, (t + 0.5) / (20 / speed))`:
`t` are the ticks since the last blow and `speed` is the attack speed of the weapon.

| | |
| --- | --- |
| What starts the time anew | every blow, also one that does no damage; a swing in the air; another item in the hand. Wear on the weapon does not |
| Strong | `f` above 0.9: from 5 ticks with a hand, 11 with a sword, 23 with a wooden or stone axe |
| Critical | strong, while falling, not sprinting, not in water, on a ladder or blind: 1.5 times the damage, `Animate` 1 |
| Sprinting | strong: 0.5 more push along the look, and the sprint ends |
| Sweep | strong, with a sword, on the ground, not critical, not sprinting, and slower than 2.5 times the walking speed. Everybody else in the box of the target, grown by 1 block sideways and 0.25 up and down, and less than 3 blocks from the striker, takes 1 damage and a push of 0.4 |
| Costs | 0.1 exhaustion; a sword wears by 1, axes and other tools by 2 |
| Marks | `damage_indicator` particles for more than 2 damage, half as many as the damage |

RustMC counts at most ten blows and swings of one player in one tick.

Sounds are `entity.player.attack.*` in the category of players at the striker, who hears
them too: `knockback` first for a sprinting blow, then one of `crit`, `sweep`, `strong`,
`weak`, or `nodamage` alone.

- `Set Entity Motion` of a struck mob comes at the start of the next tick, before the mob
  moves, and again after it. A mob that dies gets `Entity Event` 60 after 20 ticks, just
  before it is gone.

## A hit on a player

| | |
| --- | --- |
| `Damage Event` | names the damage type, and who struck and with what: for an arrow both the archer and the arrow |
| `Hurt Animation` | only for the one who is hit, with the angle from which the blow came, less their yaw |
| `Set Entity Motion` | in the next tick for mobs and arrows, with a tick of gravity and friction in it; at once for slimes, magma cubes and players. Damage by the world stops the player, except drowning |
| Sound | `entity.player.hurt` or `entity.player.death` for the others; the client of the one who is hit plays its own. `hurt_on_fire`, `hurt_drown` or `hurt_freeze` instead by the damage type |
| Armor | every piece wears by a quarter of the damage, rounded down, but at least by 1. Elytra do not |
| Death | `Entity Event` 3 at once, 60 about 19 ticks later, then the body is gone |

Blows count from up to 6 blocks between the eyes and the box of the mob, and 8 in Creative. Clicks
reach as far: creepers were lit at each quarter block from 3 to 9 (28 December 2026).

Damage that takes no health, because of Resistance V or because absorption takes it all, is told
with `Damage Event` and the motion only: no `Set Health` and no `Enter Combat`.

## Mobs that strike

The arm of a mob swings (`Swing Animation`) with each blow of zombies and their kin,
spiders, silverfish, endermites, endermen and wolves. Slimes, creepers, phantoms, cats,
ocelots and foxes do not show one.

An enderman hunts every endermite it sees within its range, tried from 4 to 50 blocks:
it sets off with its next round, strikes every 20 ticks for 7 damage, and its scream and
open mouth show it until the endermite is dead. The endermite stands still until it is
hit, and then bites back every 20 ticks. How long mobs wait between blows at a shield:
[shields](shields.md).

## Mining and landing

| | |
| --- | --- |
| Mining | `Level Event` 2019 every tick with the side that is hit, 2020 instead in every fourth tick, for everybody within 64 blocks |
| Dust of a fall | `block` particles from more than 3 blocks on: 30, and 10 more for each block of the fall that is not safe |
| Sound of a fall that hurts | `entity.player.small_fall` up to 4 damage and `big_fall` above, for monsters `entity.hostile.*`, for animals and slimes `entity.generic.*`, together with the [fall sound of the block](block-sounds.md) |
| Worn out armor | `Entity Event` 49 to 52 for head, chest, legs and feet |

RustMC gave the same in the cases above.
