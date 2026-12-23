# Game rules

What the 58 game rules of the official Java 26.3 server do (23 December 2026), and how
RustMC was compared with them.

## How it was measured

Every name in the `game_rules.dat` of a new world was asked for with `gamerule <rule>` and
set to a value below, at and above its limits, while a client recorded the packets. The
registry `game_rule` of the official reports names one more, `max_minecart_speed`, which
needs an experiment to be switched on.

Then the same script ran on both servers at once, on copies of one world built by the
official server, with each rule off and on.

## The command

- A rule is asked for and set by its name, with or without `minecraft:`.
- Replies: `Game rule pvp is currently set to true`, `Game rule pvp is now set to false`,
  and as an error `Game rule pvp is already set to false`.
- All numbers go up to 2147483647, except `max_snow_accumulation_height`, which ends at 8.
  They start at 0; `fire_spread_radius_around_player` at -1, `max_block_modifications` at 1.

## What clients are told

| Rule | When it changes | On joining |
| --- | --- | --- |
| `immediate_respawn` | `game_event` 11 with 1 or 0 | the login packet's respawn screen, reversed |
| `limited_crafting` | `game_event` 12 with 1 or 0 | the login packet |
| `reduced_debug_info` | `entity_event` 22 (on) or 23 (off) for the own player | the login packet |
| `advance_time` | `set_time` with the clock at rate 0 or 1 | `set_time` with that rate |

## What the rules do

| Rule | Measured |
| --- | --- |
| `keep_inventory` | nothing is dropped or lost, neither items nor experience |
| `show_death_messages` | off: no message in the chat, and the death screen gets an empty text |
| `respawn_radius` | nobody appears further from the spawn, sideways, than this many blocks |
| `natural_health_regeneration` | off: no healing from food, and on Peaceful neither health nor food come back |
| `pvp` | off: a blow of a player does no damage to another |
| `fire_spread_radius_around_player` | how near a player must be for fire to be alive; see [Fire](fire.md) |
| `drowning_damage`, `fall_damage`, `fire_damage`, `freeze_damage` | off: players take none; `fire_damage` includes magma blocks. Mobs still take fall damage |
| `mob_drops` | off: a killed cow leaves neither items nor experience |
| `block_drops` | off: a broken block leaves nothing, but what a chest holds is still dropped |
| `mob_griefing` | off: creepers hurt but break nothing, though the packet still counts the blocks they reach. Of 20 sheep all kept their grass, but got their wool back |
| `mob_explosion_drop_decay` | off: each block a creeper breaks drops |
| `max_entity_cramming` | of 12 cows in one block with the rule at 3, three stay alive; the damage type is `cramming`. 0 switches it off |
| `max_snow_accumulation_height` | at 3, all snow of a field had exactly three layers after 60,000 ticks of snowfall. Snow that was higher before stayed |
| `advance_weather` | off: rain neither ends nor begins by itself or after a night, but its strength still follows a command |
| `advance_time` | off: sleeping does not move the clock, but everybody wakes up |
| `players_sleeping_percentage` | the share is rounded up, at least one. Above 100 the sleeper alone is told `sleep.not_possible` |
| `water_source_conversion`, `lava_source_conversion` | whether a gap between two sources becomes one |
| `player_movement_check` | off: a move of 200 blocks is accepted; on, one of more than 10 is not |
| `send_command_feedback` | off: who types a command is not told that it worked |
| `spawn_monsters` | off: none came in 20 seconds of a night; on, some did |

The harm in a crowd (6 points, in one tick of four) is from minecraft.wiki
`Entity cramming`; how fast the cows died fits it. That trampled farmland and `mob_griefing`
belong together is from minecraft.wiki `Farmland`.

## Where RustMC differs

- `random_tick_speed`: at most about four million blocks are looked at in a tick. A lone
  player gets all of any speed up to about 1,000. The official server stood still for
  minutes at 2147483647.
- `respawn_radius` counts up to 32, because the chunks there stay loaded.
- `log_admin_commands` decides whether commands of players are logged. The official server
  logs their replies.
- `gamerule` with a rule that does nothing yet says so. These are `limited_crafting` (only
  told to clients) and the 28 others whose subject RustMC does not have, such as raids,
  portals, TNT and command blocks.

## The file

`data/minecraft/game_rules.dat` holds one entry for each rule under `data`: a byte for
`true` and `false`, an int for numbers. RustMC reads and writes it, keeps entries that it
does not know, and limits numbers that are out of range. The official server read four
rules changed by RustMC with their new values.
