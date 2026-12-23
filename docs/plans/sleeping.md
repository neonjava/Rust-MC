# Plan: sleeping

Version 0.5.

## Now

A bed is a block of two halves that can be placed and broken. Using it does nothing.
Players always come back at the world spawn (`game/world_spawn.rs`).

## Expected

*Wiki* `Bed` 3954155 for all of it; each one is measured before it is built.

- Sleeping is possible from 12523 to 23477 of the day clock in clear weather, from 12002
  to 23998 in rain, and at any time in a thunderstorm.
- A monster within 8 blocks to the sides and 5 up or down prevents it.
- The night is skipped once enough players have slept for 100 ticks. The game rule
  `players_sleeping_percentage` says how many that are.
- Damage wakes a player.
- Using a bed sets the place to come back to, also by day. It counts only while the bed is
  there and has room beside it.
- Beds explode where sleeping is not allowed (the [Nether and the End](worlds.md)).

### To measure

- Every message, and the order in which the refusals are checked.
- Where exactly a player stands after waking and after respawning, for all four directions
  and with blocks around the bed.
- What the clock, the weather and phantoms do after the night.
- What other players see.

## Design

- `game/sleep.rs`: who sleeps since when, the refusals, skipping the night, waking.
- `Player` gets a `respawn` place, saved under the official tags. `respawn_player` in
  `game/health.rs` asks it first and falls back to the world spawn.
- **Packets:** the sleeping pose and the bed position in `set_entity_data`, `animate` for
  waking, `system_chat` for messages, `set_time` for the new day.
- `game/reach.rs` needs the eye height of a sleeping player (0.2).
- A player who leaves while asleep must not keep the `occupied` state of the bed.

## Steps

1. The respawn place, with its checks and messages.
2. Sleeping, waking and skipping the night.
3. The game rule, and the count shown to waiting players.

Depends on [weather](weather.md) for thunderstorms only; steps 1 to 3 work without it.

## Done when

All refusals, places and times agree with the official server, with one, two and five
players, and a world with an occupied bed opens on both servers.
