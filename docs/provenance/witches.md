# Witches

Measured on the official Java 26.3 server on 24 December 2026, and how RustMC compares.
Witches were summoned on a plateau of stone at height 200 and followed by their packets, with
`/attribute`, `/data get`, `/damage`, and players with known health and effects.

## Body

- Health 26, speed 0.25, follow range 16, no armor. It is 0.6 wide and 1.95 high, and its eyes
  are 1.62 above its feet.
- Entity data 17: whether it drinks. 16 belongs to raids.

## What it throws

It throws 60 ticks after it noticed a player and every 60 ticks from then on, but not while it
drinks. It comes up to 10 blocks near. The first rule that fits decides:

1. The player is at least 8 blocks away and not slowed: slowness.
2. The player has at least 8 health and is not poisoned: poison.
3. The player is at most 3 blocks away and not weakened: weakness, in a quarter of the cases.
4. Harming.

Most frequent first bottles of eight witches in a circle around a player with 20 health; where
a bottle hit before the last witch threw, the others followed the new state:

| Player | Distance | Official | RustMC |
| --- | --- | --- | --- |
| no effects | 6 | poison | poison |
| no effects | 9 | slowness | slowness |
| poisoned | 2.5 | 3 harming, 3 weakness | 5 harming, 2 weakness |
| poisoned | 6 | harming | harming |
| poisoned | 9 | slowness | slowness |
| slowed | 9 | poison | poison |
| slowed and poisoned | 9 | harming | harming |

- A bottle leaves 0.1 below its eyes, towards a place 1.1 below the eyes of the player and
  higher by 0.2 for each block of distance. Its speed is 0.75, and 0.45 if the player is nearer
  than 2 blocks: 47 of 48 bottles from 1.0 to 1.96 blocks had 0.41 to 0.51, and 36 from
  2.05 to 4.4 blocks 0.66 to 0.83.

| Bottles from | Official, forward and up | RustMC, forward and up |
| --- | --- | --- |
| less than 2 blocks | 0.409 and 0.187 | 0.407 and 0.186 |
| 4 to 7.5 blocks | 0.708 and 0.204 | 0.726 and 0.209 |
| 7.5 to 12 blocks | 0.736 and 0.186 | 0.728 and 0.172 |

## Bottles

- In each tick a bottle loses 0.05 of its upward speed, keeps 0.99 of the rest (0.8 in water),
  and then moves. The first three places of one were equal to four digits.
- A splash reaches bodies up to 4 blocks to the sides and 2 up and down. The share of a body is
  1 − gap / 4, where the gap is that between the box of the bottle and the box of the body, less
  what makes projectiles hit a little beside their way.

Poison works on mobs as well: 1 health every 25 ticks, but never the last one. A witch loses 0.15
for it. Undead monsters and spiders are immune.

Ticks of poison for a player so many blocks from the bottle:

| 0 | 0.5 | 0.8 | 1 | 2 | 3 | 4 | 4.2 | 4.5 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 900 | 894 | 827 | 782 | 557 | 332 | 107 | 62 | none |

- Slowness and weakness last 1,800 ticks from close by. Harming takes 6 and healing gives 4, by
  the same share, in full points. Harm of a witch's bottle follows the difficulty.
- Harming heals zombies and skeletons, and healing hurts them. Spiders, cows and witches are
  hurt by harming.
- Clients get the level event 2002, or 2007 for harming and healing, with the colour of the
  potion, and 1053 or 1054 for the sound.
- The damage type is `indirect_magic`, and the message `Sa was killed by Witch using magic`.

## What it drinks

It looks for a reason in this order in each tick, takes 33 ticks and stands still:

| Reason | Chance in a tick | Potion |
| --- | --- | --- |
| Its eyes are under water | 0.15 | water breathing |
| It burns | 0.15 | fire resistance |
| It misses health | 0.05 | healing, 4 health |
| Its target is more than 11 blocks away | 0.5 | swiftness |

One that came from 15 blocks away began to drink after 7 ticks, had emptied the bottle after 40,
and was within 9.7 blocks after 70. In RustMC these were 15, 48 and 9.8 blocks after 76. The
chances and that the last effect is 20% more speed are from minecraft.wiki (Witch).

It takes 15% of the harm of magic (the tag `witch_resistant_to`), and none of its own bottles.

Harm from a bottle pushes mobs by 0.4 away from where it broke, as a blow does. That is so for the
witch as well when she stands within reach of her own splash: 9 of 16 that were pushed to 3.6 blocks
from a player were thrown back to about 5.5 blocks within 17 seconds, without a hurt sound.

## Not done

- Swirls around a witch that drank, and her effects in the world's files.
- Lasting effects of a splash on mobs, which have no effects yet.
- The anger of mobs at the witch whose bottle hurt them.
- Bottles in the world's files, and those of players: brewing comes later.
- Raids, and villagers that lightning turns into witches.
