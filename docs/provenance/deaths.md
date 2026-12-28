# Deaths

Measured on 28 December 2026 on the official Java 26.3 server: two test players died in 90
ways, alone, after blows and after falls, and every packet about it was noted. The cases are
repeated in `server/game/dying/tests.rs`.

## Texts

`player_combat_kill` and the chat carry the same translated text. Its first argument is the
dead player, with a click that begins a message to them and what the client shows of them; the
second is the killer, if there is one.

| Death | Key |
| --- | --- |
| By the world | `death.attack.<message id>` of the damage type, such as `cactus`, `inFire` (also campfires), `onFire`, `lava`, `hotFloor`, `drown`, `inWall`, `cramming`, `freeze`, `starve`, `lightningBolt`, `outOfWorld`, `magic`, `wither`, `stalagmite` |
| The same, struck by somebody at most 100 ticks before | the key with `.player`, and that enemy |
| By a mob, a player, an arrow, a creeper, a bottle of a witch | `death.attack.mob`, `.player`, `.arrow`, `.explosion.player`, `.indirectMagic` |
| With a weapon that has a name | the key with `.item`, and the weapon |

After 95 ticks the enemy was named, after 105 not.

## Falls

If the longest fall since the first wound is more than 5 blocks:

| Before that fall | Key |
| --- | --- |
| No wound | `death.fell.accident.generic`, or `.ladder`, `.vines`, `.weeping_vines`, `.twisting_vines`, `.scaffolding` and `.other_climbable` after what they held on to |
| The last wound came from somebody | `death.fell.assist`, and that one |
| The last wound came from the world | `death.fell.killer`, also if somebody struck earlier |

Shorter falls are `death.attack.fall`. The keys for scaffolding and the vines of the Nether
come from the language file; they were not tried.

## Fights

- `player_combat_enter` is sent at the first wound by a living being, before its damage.
- `player_combat_end` carries the ticks since then. It is sent after the death, or when nobody
  was hurt for more than 300 ticks, which the server looks up every 20 ticks: fights in which
  one blow fell ended after 303 to 319.
- Wounds by the world alone are forgotten after 100 ticks.

## Dying and coming back

- The victim gets the damage, `player_combat_kill`, Entity Event 3, `player_combat_end` and
  then their health. Slots that got empty are sent one by one; experience only after the
  respawn.
- `respawn` and `login` carry the first eight bytes of the SHA-256 hash of the seed, the game
  mode before the present one, and the dimension and block of the last death. The player file
  keeps those as `previousPlayerGameType` and `LastDeathLocation`.
- After `respawn` come the abilities, place, spawn, difficulty, experience, border, time,
  weather, tick speed, permission level, commands and inventory, in this order.

## Comparison

RustMC and the official server ran the same 15 deaths by falls, blows, a zombie, a creeper, a
skeleton and lava: texts, order of packets and the fields of `respawn` agree. The length of a
fight that ends by itself differs by up to 16 ticks from run to run on both.

## Not the same

- Weapons of mobs are not named, and names are white whatever the rarity of the item.
- Of a named weapon with more than 4 KiB of data only the name is sent, and names that long are
  left out.

## What is left

- The things of a dead player start 0.3 below the eyes and fly 0 to 0.5 sideways, evenly spread,
  and 0.2 up (72 stacks). Others can take them after 40 ticks, the experience at once.
- The message in the chat comes before them.
- When the body goes, the dead player is told that everything they saw is gone, and is shown
  nothing more until they respawn.
- An animal or a monster that dies from a blow flies on, and its step is heard as it comes down:
  after 9 to 13 ticks for pigs, cows, sheep, goats and wolves, and 15 to 20 for chickens (32 of each).
