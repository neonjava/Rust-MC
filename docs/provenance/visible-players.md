# Visible players

Part of the [sources](../PROVENANCE.md) of RustMC.

## Visible players: sneak, swing, equipment and skin layers (17 December 2026)

Onlooker packets for remote player appearance were captured live on the official
26.3 server:

- **Wire formats measured on official 26.3.**
  - `Set Entity Data` (clientbound `101`): index `0` Byte (`0x02` crouching),
    index `6` Pose serializer `20` (`0x14`: `0` Standing, `5` Crouching),
    index `9` Float serializer `3` (health), index `15` (`0x0f`) HumanoidArm
    serializer `42` (`0x2a`: `0` Left, `1` Right), and index `16` (`0x10`)
    Byte (the displayed skin parts, as the client sent them).
  - `Swing Animation` (clientbound `123`): `entity_id: VarInt`,
    `hand: VarInt` (`0` main hand, `1` offhand), `type: VarInt`,
    `duration: VarInt`. Sent to viewers on `serverbound::PUNCH` (`46`,
    0-byte payload) and `Use Item On` block use/placement.
  - `Set Equipment` (clientbound `104`): `entity_id: VarInt`, followed by
    `(slot_id | 0x80_if_more, Slot)` for slots `0` (main hand), `1` (offhand),
    `2` (feet), `3` (legs), `4` (chest), and `5` (head). On spawn only
    non-empty slots are sent; on `SwapItemInHand`, `Entity Event 55` (`0x37`)
    swaps hands visually on viewers without resending `Set Equipment`.
- **Second measurement on official 26.3 (19 and 22 December 2026)**, two or more
  scripted offline-mode clients on a flat world, every clientbound packet logged:
  - Entity data goes to the player and to its viewers, with only the changed
    entries. At join and when a player comes into view, every entry that
    differs from its default: health `20.0` and skin parts `0x7f` give
    `09 03 41a00000 10 00 7f ff`; a client that never sent `Client Information`
    gives the health entry alone.
  - Sneaking sends the flag, then the pose one tick (50 ms) later. While
    flying only the flag is sent; the pose follows when the player lands.
  - After a respawn the player gets all of its own entries again (health
    `20.0`, left arm, skin parts `0x35`) without the sneaking flag it died
    with. Viewers get `remove_entities` 20 ticks after the death and the player
    as new at the respawn; RustMC keeps the player in view instead.
  - `Client Information`: skin parts `0xff` and `0x80` come back unchanged;
    main hands `2` and `-1` become left (`0`). One byte too few or too many
    disconnects, and so does a `punch` with a body.
  - A punch swings with type `1` for `6` ticks with an empty hand and with
    type `2` for `13` ticks with a wooden spear, whose item report has
    `attack_animation` `stab`, `13`.
  - A successful use (chest, crafting table, furnace, trapdoor, fence gate,
    barrel, oak door, button, also one that is already pressed) or placement
    sends the swing twice at the same moment. An iron door and an empty off hand send none.
- **Live comparison against official 26.3 (17 December).**
  - 10 live checks (two `Client Information` skin/hand updates, sneak on/off,
    `PUNCH` arm swing, equipping all 6 slots, hotbar switch to empty, hand
    swap `Entity Event 55`, late-joining viewer spawn metadata and equipment):
    **10 / 10 matched (0 differences)**.

## Putting armor on (28 December 2026)

A player put items on in 28 ways while a second one stood 3 blocks away, on both servers.

- The one who puts it on and everybody near get the same `Sound Effect`: category `7`, volume and
  pitch `1.0`, at the feet of the player.
- The sound is `equip_sound` of the item's `minecraft:equippable`, or
  `minecraft:item.armor.equip_generic` without one: carved pumpkins, heads, and shields in the off
  hand.
- Every way counts: using the item, a click, shift-click, a number key, the off-hand key, and the
  Creative inventory. Only the slot that the item is worn in counts: a torch in the off hand is
  silent.
- Silent: taking armor off, putting on the same item again, damage to it, coming back after death,
  joining, and spectators.
- RustMC sent the same in all of them that it can do; it has no commands that put armor on.

## Poses, moves, latency and spectators (28 December 2026)

Two or three scripted clients on a flat world with a pool, the same steps on both servers, every
packet logged with its tick.

**Flags and poses.** The flags in index `0` are sent in the tick of the input, the pose in index
`6` one tick later:

| | Flag | Pose |
| --- | --- | --- |
| sprints | `0x08` | |
| swims | `0x10`, with `0x08` | `3` |
| sneaks | `0x02` | `5`, on foot only |
| no room to stand, 1.5 blocks high | | `5` |
| no room to crouch, 1 block high | | `3` |

- Swimming begins when a player sprints with the eyes and the feet in water. It goes on while
  any part of them is in water, and ends when they stop sprinting, leave the water or fly.
- The body gives way to blocks in every game mode but Spectator, in Creative too.
- Reach and sight start at the eyes of the body: 1.62 above the feet, 1.27 crouching, and 0.4
  swimming or crawling.

**Moves.** A player is told like a mob ([packets of mobs](mob-behaviour.md#packets)), but every
second tick, counted from when they appeared:

- The whole position (`Entity Position Sync`) only comes when the feet leave or touch the ground,
  or after more than 8 blocks. It did not come again by itself in 130 seconds of walking.
- A jump sends the speed and the whole position in the same tick.
- The head follows the body one tick later, so its last turn comes with the next report.
- 12 steps of a walk take 66 bytes on both servers.

Two differences are left, which players do not see: the official server also sends an empty move
once in a while for a player who stands, and a teleport shows the player in the air until the next
packet of the client.

**Latency.** It goes a quarter of the way to each new measurement: with answers after 300 ms the
tab list shows 75, 131 and 173 ms, with answers after 800 ms 200, 350 and so on. `Player Info
Update` with the latency of everybody (action `0x10`) goes to all players every 601 ticks. One who
joins gets the latest numbers with the list.

**Spectators.** Players who are no spectators are not told of spectators:

- One who changes to Spectator mode is removed (`Remove Entities`) for them, and stays for other
  spectators. On the official server that happens with the first move or turn after the change;
  RustMC does it in the same tick.
- Whoever joins or comes near later does not get them either.
- After the change back they appear again.
