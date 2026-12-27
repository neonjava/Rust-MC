# Status effects and attributes

What effects and attributes do to a player on the official Java 26.3 server
(23 December 2026), and how RustMC was compared with it.

## How it was measured

Test clients joined the official server. `effect give` gave them each of the 40 effects
at strength 0, 1 and 4, and every packet was recorded with its time. The same steps
then ran on RustMC. Strength 0 is what players call level I.

## Potions

Each of the 46 potions of `minecraft:potion` was drunk once, and the packets that the drinker got
were read. `server/game/potions.rs` lists the effects, how strong they are and for how long.
Healing and harming work at once: 6 damage for `harming` and 12 for `strong_harming`. The three
kinds of turtle master give two effects, `water`, `mundane`, `thick` and `awkward` none.
Entity Event 9 comes first, then the effect, the particles and the glass bottle.

Not done: brewing, bottles thrown by players, colours and effects that stand in the item, and
what `wind_charged`, `weaving`, `oozing` and `infested` do when somebody is hurt or dies.

## Attributes

The modifier of an effect is called `minecraft:effect.` and the name of the effect. Its
amount is the one below times the level.

| Effect | Attribute | Amount | Way |
| --- | --- | --- | --- |
| `speed` | `movement_speed` | +0.2 | multiplied |
| `slowness` | `movement_speed` | -0.15 | multiplied |
| `haste` | `attack_speed` | +0.1 | multiplied |
| `mining_fatigue` | `attack_speed` | -0.1 | multiplied |
| `jump_boost` | `safe_fall_distance` | +1 | added |
| `health_boost` | `max_health` | +4 | added |
| `absorption` | `max_absorption` | +4 | added |
| `luck` | `luck` | +1 | added |
| `unluck` | `luck` | -1 | added |
| `strength` | `attack_damage` | +3 | added |
| `weakness` | `attack_damage` | -4 | added |

- `Update Attributes` tells the player and those who see them what changed, but never
  `attack_damage`.
- Creative adds `minecraft:creative_mode_block_range` (0.5) and
  `minecraft:creative_mode_entity_range` (2.0).
- Items add what their `minecraft:attribute_modifiers` say, from the tick after they are
  held or worn: a blow in the tick in which a player changes to a sword is one with the
  item before.
- Values stay within these limits:

| Attribute | Base | Least | Most |
| --- | --- | --- | --- |
| `armor` | 0 | 0 | 30 |
| `armor_toughness` | 0 | 0 | 20 |
| `attack_damage` | 1 | 0 | 2048 |
| `attack_speed` | 4 | 0 | 1024 |
| `block_interaction_range` | 4.5 | 0 | 64 |
| `entity_interaction_range` | 3 | 0 | 64 |
| `luck` | 0 | -1024 | 1024 |
| `max_absorption` | 0 | 0 | 2048 |
| `max_health` | 20 | 1 | 1024 |
| `movement_speed` | 0.1 | 0 | 1024 |
| `safe_fall_distance` | 3 | -1024 | 1024 |

- Files keep changed base values and the modifiers of effects and commands, not those of
  items and Creative. Joining sets the base of `movement_speed` back. Death takes all
  modifiers and leaves the base values.

## Two effects of one kind

| Active | Given | Result |
| --- | --- | --- |
| I for 60 s | II for 30 s | II; I waits and comes back |
| II for 30 s | I for 60 s | refused, but I waits and comes back |
| I for 30 s | I for 60 s | I for 60 s |
| I for 60 s | I for 30 s | refused |
| II for 60 s | I for 30 s | refused |
| I for 60 s | I without end | I without end |

An effect that is given again without particles changes how the active one looks, also
when it is shorter.

## Effects that act over time

They act when the ticks that are left can be divided by the interval, and change health
by 1. Poison for 7 seconds (140 ticks) acts for the first time in tick 16.

| Effect | Strength 0 | 1 | 2 | 4 |
| --- | --- | --- | --- | --- |
| `poison`, down to 1 health | 25 | 12 | 6 | 1 |
| `wither`, also to death | 40 | 20 | | |
| `regeneration` | 50 | 25 | | 3 |

Each strength halves the interval; strength 32 is as slow as 0 again. After a hit a player
cannot be hurt for 10 ticks, so strong poison takes health every 12 ticks (strength 2)
or 10 (strength 4).

- `hunger` adds 0.005 exhaustion per tick and level.
- `instant_health` heals 4 and `instant_damage` takes 6, twice as much with each strength.
  Commands count their time and that of `saturation` in ticks.

## Damage

- `resistance` takes a fifth per level, after armor, but nothing from `starve` and
  `out_of_world`.
- `fire_resistance` stops `in_fire` and `lava`.
- `absorption` is filled up when the effect is given, takes damage before health, also
  from `out_of_world`, and the effect ends in the tick after it is used up.
- When `health_boost` ends, health above the new most is lost.

## Digging

A player held the dig button on an oak log, which takes 60 ticks by hand, and another one
saw the cracks grow.

| Effects | Ticks |
| --- | --- |
| `haste` 0, 1, 4 | 50, 43, 30 |
| `mining_fatigue` 0, 1, 2, 3 | 200, 667, 2,222, 7,407 |
| `haste` 0 and `mining_fatigue` 0 | 167 |
| `conduit_power` 0 and `haste` 1 | 43 |

So a level of haste adds 20% to the speed and a level of fatigue leaves 30% of it; with
`haste` 255 this held up to `mining_fatigue` 6. Of haste and conduit power the stronger
counts.

## Packets

- `Update Mob Effect` (135): entity, effect, strength, ticks left (-1 without end) and
  flags: 1 faint, 2 particles, 4 icon, 8 fade in. The last one only comes with an effect
  that the player did not have. The packet comes again when a weaker effect is back, when
  600 ticks or a multiple of it are left, and after joining.
- `Remove Mob Effect` (79): entity and effect. Not sent at death.
- Entity data 0 has `0x20` for invisible and `0x40` for glowing. 10 holds the particles
  (type 17, a list), 11 whether all are faint (true as well when none has particles), 17
  the absorption.
- The particles are `entity_effect` with a color: `speed` 33ebff, `slowness` 8bafe0, `haste` d9c043, `mining_fatigue` 4a4217, `strength` ffc700, `jump_boost` fdff84, `nausea` 551d4a, `regeneration` cd5cab, `resistance` 9146f0, `fire_resistance` ff9900, `water_breathing` 98dac0, `invisibility` f6f6f6, `blindness` 1f1f23, `night_vision` c2ff66, `hunger` 587653, `weakness` 484d48, `poison` 87a363, `wither` 736156, `health_boost` f87d23, `absorption` 2552a5, `saturation` f82423, `glowing` 94a061, `levitation` ceffff, `luck` 59c106, `unluck` c0a44d, `slow_falling` f3cfb9, `conduit_power` 1dc2d1, `dolphins_grace` 88a3be, `bad_omen` 0b6138, `hero_of_the_village` 44ff44, `darkness` 292721, `breath_of_the_nautilus` 00ffee, `instant_damage` a9656a.
  `trial_omen`, `raid_omen`,
  `wind_charged` (`small_gust`), `weaving` (`item_cobweb`), `oozing` (`item_slime`) and
  `infested` have a particle of their own.

## Comparison

The same steps on both servers gave the same health in every tick and the same packets
for poison, wither, hunger, absorption, resistance, health boost, a weaker effect that
comes back, harming, jump boost, levitation, invisibility with glowing, and Creative. Only
the order of attributes within a packet differs.

Seven foods and drinks that always do the same were eaten on both servers: golden and
enchanted golden apple, pufferfish, spider eye, milk, honey and an ominous bottle sent the
same effects. Rotten flesh, poisonous potatoes and chicken give theirs by chance, from
the numbers of the official item reports.

Packets of these effects reach the players who see somebody as well, as recorded on the
official server. The time left is told again at the same tick, and joining and respawning
send the same values, but RustMC spreads them over more packets.

## Not measured, or missing

- Effects of mobs, potions, tipped arrows and lasting clouds.
- What bad omen, raid omen, trial omen, hero of the village, wind charged, weaving, oozing
  and infested do, and the sounds of the omens.
- The fainter swirls of beacons and conduits.
- That fire resistance also stops burning, magma blocks and campfires follows from the
  official damage type tag `is_fire`, not from a test. What slow falling and levitation do
  to a fall, and that three effects give air under water, is from minecraft.wiki `Effect`.
