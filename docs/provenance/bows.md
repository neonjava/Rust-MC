# Bows and arrows

What a bow and its arrows do on the official Java 26.3 server, recorded on 23 December
2026 with scripted players on flat ground, and what RustMC does with it.

## Drawing and shooting

A player held the bow for 1 to 30 ticks, three shots each.

| | |
| --- | --- |
| Button down | `Use Item`; entity data index 8 becomes `01` (`03` for the off hand) |
| Button up | `Player Action` 6; index 8 becomes `00` (`02`) |
| Strength after `t` ticks | `(f² + 2f) / 3` with `f = t / 20`, at most 1 |
| Under 3 ticks (strength below 0.1) | no shot |
| Speed | 3 blocks per tick times the strength, plus how far the shooter moved in that tick |
| Spread | up to 0.0172275 of the speed on each axis, more often less |
| Start | 0.1 below the eyes |
| From 20 ticks | critical: index 8 of the arrow is `01` |
| Sound | `entity.arrow.shoot`, for players, volume 1, pitch `1 / (0.4 r + 1.2) + strength / 2` with a random `r` from 0 to 1 |

- The arrow taken is the one in the off hand, then the first in the hotbar and the bag.
  Tipped and spectral arrows count.
- Without an arrow the bow is not drawn. In Creative it is, no arrow is taken and the
  bow does not wear; only players in Creative can pick these arrows up.
- Each shot wears the bow by 1. When it breaks, all see `Entity Event` 47.
- Changing the slot stops the drawing without a shot.

## Flight

Arrows were summoned with a set speed and followed tick by tick with `/tick step`. The
values are in the tests of `game/arrows/flight.rs`.

- Each tick: the arrow moves by its speed, then the speed is multiplied by 0.99 and
  loses 0.05 upwards. If the arrow began the tick in water, 0.6 instead of 0.99.
- It stops where it meets the shape of a block, 0.05 back on each axis, also on slabs
  and fences. Index 10 becomes `true`.
- It cannot be picked up for 7 ticks. After that, players take it from up to 1.55 blocks
  to the side.
- When the block is gone, the arrow falls and sticks again.
- After 1,200 ticks in a block it vanishes (minecraft.wiki `Arrow`; not timed here).

## Hits

- Bodies are hit 0.05 blocks further to the side for each tick of flight after the
  second, up to 0.3. Measured beside a cow, whose half width is 0.45: 0.45, 0.45, 0.50,
  0.60, 0.70, 0.75 after 1, 2, 3, 5, 7 and 9 ticks.
- Damage is the speed times 2, rounded up. A critical hit adds a random whole number from
  0 to half of the damage and 1.

| Ticks drawn | Damage to a cow |
| --- | --- |
| 4 to 7 | 2 |
| 10 | 3 |
| 12, 14 | 4 |
| 17 | 5 |
| 19 | 6, 7 |
| 22 | 6 to 11 |

- A hit pushes by 0.4 to the side and 0.3608 up, however fast the arrow was. Players are
  told 0.2184 and 0.2752: what is left of that after a tick on the ground.
- Who is still protected by an earlier hit, or cannot be hurt, is not hit: the arrow
  bounces off with a tenth of its speed.
- The shooter of an arrow that hits a player gets `Game Event` 6, the "ding".
- An arrow shot straight up hits its shooter when it comes down.

RustMC gave the same packets in the same order for shots after 1, 10 and 30 ticks, hits
on a cow, a zombie and a player, picking up, Creative and a slot change.

## In files

An arrow has `Motion`, `Rotation`, `item`, `damage`, `crit`, `inGround`, `shake`,
`pickup` (0 nobody, 1 everybody, 2 Creative), `life` (ticks in the block), `Owner` and
the tags all entities have. RustMC reads and writes these. It does not write `weapon`
and `inBlockState`; the official server opened a world of RustMC with 42 arrows in the
ground and had all 42, still stuck.

## Not done

Enchantments, crossbows, the effects of tipped and spectral arrows, burning arrows,
arrows that show in the body they hit, and buttons, targets and bells that arrows
trigger.
