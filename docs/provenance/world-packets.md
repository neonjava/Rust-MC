# What a player hears from the server without doing anything

Watched on the official Java 26.3 server on 27 December 2026, with 16 players who stood still.
The layouts are those of minecraft.wiki `Java Edition protocol/Packets`.

| Packet | When | RustMC |
| --- | --- | --- |
| `Set Time` | every 20 ticks, with the age of the world and no clocks | the same |
| `Keep Alive` | every 15 seconds | the same |
| `Waypoint` | where other players are, for the locator bar | not yet |

`Set Time` with the clock of the world follows only when somebody joins, or when the time jumps or
stops.
