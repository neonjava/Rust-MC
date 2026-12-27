# Commands

The commands the server accepts, typed by players with `/` or at the server
console with or without it.

## The playable server

The playable server ([SERVER.md](SERVER.md)) runs its own commands against the
shared world. Players have their level from `ops.json` (0 if they are not an
operator); the console has level 4. Levels follow the vanilla command pages
on minecraft.wiki.

| Command | Level | Arguments | Effect |
| --- | --- | --- | --- |
| `help` | 0 | optionally a command | Lists the commands the sender may use, or the ways to write one |
| `version`, `ver` | 0 | none | RustMC's version and commit, the Minecraft version, how long the server has run, its tick speed, and players and chunks loaded |
| `list` | 0 | optionally `uuids` | Players online and the limit, with their UUIDs if asked |
| `say` | 2 | a message | Shows the message as `[sender] message` to everyone |
| `gamemode` | 2 | a mode (name, abbreviation or 0 to 3), optionally a target | Changes the game mode; abilities and the tab list follow |
| `tp`, `teleport` | 2 | a location or a player, optionally targets first; with targets, after the location also a rotation, `facing <location>` or `facing entity <player> [eyes\|feet]` | Teleports; `~` is relative to the sender, `^` goes along where the sender looks, the console needs absolute coordinates |
| `give` | 2 | targets, an item and optionally a count (1 to 100 stacks) | Adds stacks of the item's vanilla stack size; what does not fit is dropped at the player |
| `time` | 2 | `set` (ticks, `d`/`s`/`t` units, or `day`, `noon`, `night`, `midnight`, `wake_up_from_sleep`), `add`, `query time`/`gametime`/a timeline such as `day` or `moon` | Changes or reports the clock of the world; names go on to the next such time; every client is updated |
| `weather` | 2 | `clear`, `rain` or `thunder`, optionally how long (ticks, `d`/`s`/`t` units, at least 1) | Changes the weather for that time, or for as long as it lasts by itself |
| `gamerule` | 2 | A rule, with or without `minecraft:`, optionally its new value | Shows or changes a [game rule](provenance/game-rules.md); the reply says if RustMC does not act on it yet |
| `difficulty` | 2 | optionally `peaceful`, `easy`, `normal` or `hard` | Reports or changes the world difficulty |
| `summon` | 2 | an entity (cow, pig, sheep, chicken, cat, ocelot, wolf, rabbit, fox, goat, armadillo, zombie, husk, zombie_villager, drowned, skeleton, stray, bogged, parched, spider, cave_spider, creeper, slime, enderman, witch, silverfish, endermite, phantom, lightning_bolt) and optionally a position | Spawns the entity |
| `effect` | 2 | `give` with players, an effect, and optionally seconds or `infinite`, a strength from 0 to 255 and `true` to hide it; `clear` with optional players and an effect | Gives players an effect or takes it away |
| `attribute` | 2 | a player, an attribute, and `get`, `base get`, `base set`, `base reset`, `modifier add`, `modifier remove` or `modifier value get` | Shows or changes a number of a player, such as `max_health` |
| `kick` | 3 | a target and optionally a reason | Disconnects the player |
| `ban` | 3 | targets and optionally a reason | Adds the players to `banned-players.json` and disconnects them if online |
| `pardon` | 3 | targets | Removes the players' bans |
| `ban-ip` | 3 | an IP address, or a player who is online, and optionally a reason | Adds the address to `banned-ips.json` and disconnects everybody who plays from it |
| `pardon-ip` | 3 | an IP address | Removes the ban of the address |
| `banlist` | 3 | optionally `players` or `ips` | Lists the bans |
| `whitelist` | 3 | `on`, `off`, `list`, `reload`, or `add`/`remove` with targets | Manages `whitelist.json`; with `enforce-whitelist`, turning it on or reloading disconnects players not on it (operators stay) |
| `op`, `deop` | 3 | targets | Grants or removes operator level 4 and saves `ops.json` |
| `stop` | 4 | none | Saves and shuts the server down |

Selectors: `@a`, `@s`, `@p`, `@r` and player names, with arguments such as
`@a[distance=..5,limit=1]`; `@e` and `@n` only with `type=player`, as commands
cannot be about mobs yet. The client is told which commands the player may use,
so it suggests and colours them while they are typed.

In brackets stand `name`, `distance`, `x`, `y`, `z`, `dx`, `dy`, `dz`, `level`,
`gamemode`, `x_rotation`, `y_rotation`, `limit`, `sort` and `type`. RustMC has no
tags, teams and predicates, so nobody fits `tag=red`. `scores`, `advancements`
and `nbt` are only taken with empty braces. The console stands where the world
has its spawn.

Answers and mistakes are the ones of the official server, and each player reads
them in their own language ([sources](provenance/commands.md)). Other operators
are told what worked, unless the game rule `send_command_feedback` is off.
Commands that need a higher level are unknown to who does not have it.

`ban`, `pardon`, `whitelist add`, `whitelist remove`, `op` and `deop` also work
for players who are not online. In online mode the server then asks Mojang whose
name it is, unless the player has joined since the start or is on the list; the
reply comes when Mojang answers, and the game goes on meanwhile. If Mojang
cannot be reached, nothing changes and the reply says so.

`whitelist on` and `off` are saved in `server.properties`. A server started with
a TOML file keeps them only until it stops, and the reply names the setting to
change.

An address ban stops everybody behind that address, such as a family or a
school, and many people get a new address now and then. If players reach the
server through a proxy or tunnel, they all share its address: do not ban it.
Operators are not spared, so banning your own address locks you out; the server
console can lift it with `pardon-ip`.

