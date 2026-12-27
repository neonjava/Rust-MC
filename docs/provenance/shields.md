# Shields

What a shield does on the official Java 26.3 server, recorded on 23 December 2026 with
two scripted players, `/damage` from a set place, and mobs. How long it takes to go up,
its sounds and its wear also stand in the official item report
(`minecraft:blocks_attacks`), and RustMC reads them there.

| | |
| --- | --- |
| Up and down | with the use button; entity data index 8 becomes `01` or `03`, then `00` or `02`. Sneaking does nothing |
| It stops blows | from 5 ticks after the button went down |
| Protected side | the half in front of the player, by where they look sideways: a blow from 89 degrees is blocked, one from 91 is not. Looking up or down changes nothing |
| Blocked | blows, arrows, explosions, thorns and fireballs |
| Not blocked | magic, falls, lava, a warden's boom |
| Damage and push | none |
| Wear | none below 3 damage, then the damage plus 1, rounded down: 3 and 3.5 wear it by 4, 4 by 5, 7.6 by 8, 12 by 13 |
| Sound | `item.shield.block`, volume 1, pitch 0.8 to 1.2 |
| Worn out | `Entity Event` 47, no other sound of the shield, and the blow is still stopped |

- A blocked blow does not protect from the next one, as a hit does.
- After a blocked blow, zombies, husks, drowned and spiders push on against the player and
  strike again every 20 ticks, until a blow lands or the player is out of reach. Without a
  shield, or with one that points away, the second blow of a zombie that walked up to the
  player comes after 16 ticks. Cave spiders, silverfish and endermites do not push on
  (four to six copies of each, 27 December 2026).
- An arrow bounces off with a tenth of its speed and can be picked up.
- A blow with an axe is stopped, and takes the shield down: `Cooldown` with
  `minecraft:shield` and 100 ticks, `item.shield.break` at volume 0.8, and index 8 is
  cleared. `Cooldown` with 0 comes 100 ticks later. Until then the button does nothing.

RustMC gave the same for a sword from the front, from behind and too early, an axe, an
arrow, a zombie and a creeper.

Others near by hear a blocked blow also as `entity.player.hurt`, and a shield that breaks
shows as a hit: `Damage Event` without any damage.
