# Status effects

What the 40 effects of the official Java 26.3 server do to a player (23 December 2026).
RustMC does not have them yet; this page is the measure for
[#319](https://github.com/RustMC/RustMC/issues/319).

## How it was measured

`effect give` gave a player in Survival each effect at strength 0, 1 and 4, and every
packet was recorded. Twelve players then had one effect each for 25 seconds, and the
time between two `Set Health` packets was counted in ticks.

## Attributes

The modifier is called `minecraft:effect.` and the name of the effect. Its amount is the
one below times the strength plus one. `Update Attributes` tells the player.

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

No other effect sends an attribute to its player. Strength and weakness change the damage
of blows without a packet.

## Effects that act over time

They act in the first tick and then at even intervals, and change health by 1.

| Effect | Strength 0 | 1 | 2 | 4 |
| --- | --- | --- | --- | --- |
| `poison`, down to 1 health | 25 | 12 | 12 | 10 |
| `wither`, also to death | 40 | 20 | | |
| `regeneration` | 50 | 25 | | 3 |

The interval halves with each strength. After a hit a player cannot be hurt for 10 ticks, so
poison at strength 2, which acts every 6 ticks, only hurts with every second one.

`instant_damage` takes 6 health at strength 0 and 12 at 1.

## Packets

- `Update Mob Effect`: entity, effect, strength, ticks left and flags (`0e`: particles, icon and
  a blend, for `effect give`). `Remove Mob Effect`: entity and effect.
- Entity data 10 holds the particles: type 17, a list. `entity_effect` (28) comes with the
  colour of the effect: `speed` 33ebff, `slowness` 8bafe0, `haste` d9c043, `mining_fatigue` 4a4217, `strength` ffc700, `jump_boost` fdff84, `nausea` 551d4a, `regeneration` cd5cab, `resistance` 9146f0, `fire_resistance` ff9900, `water_breathing` 98dac0, `invisibility` f6f6f6, `blindness` 1f1f23, `night_vision` c2ff66, `hunger` 587653, `weakness` 484d48, `poison` 87a363, `wither` 736156, `health_boost` f87d23, `absorption` 2552a5, `saturation` f82423, `glowing` 94a061, `levitation` ceffff, `luck` 59c106, `unluck` c0a44d, `slow_falling` f3cfb9, `conduit_power` 1dc2d1, `dolphins_grace` 88a3be, `bad_omen` 0b6138, `hero_of_the_village` 44ff44, `darkness` 292721, `breath_of_the_nautilus` 00ffee, `instant_damage` a9656a.
- `bad_omen`, `trial_omen` and `raid_omen` play a sound when they begin.

## Not measured yet

Two effects of one kind at once, hunger and saturation, the effects on mobs, and what
happens at death, after leaving and in the saved files.
