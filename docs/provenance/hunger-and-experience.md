# Hunger, eating and experience

Part of the [sources](../PROVENANCE.md) of RustMC.

## Survival hunger, healing and starving (17 December 2026)

Hunger, saturation, exhaustion, natural healing, starving by difficulty,
sprinting, and `player.dat` persistence were measured live on the official 26.3
server:

- **Protocol and numeric rules measured on official 26.3.**
  - `serverbound::PLAYER_COMMAND` (packet `42`) toggles sprinting with action
    `1` (`START_SPRINTING`) and `2` (`STOP_SPRINTING`).
  - `clientbound::CHANGE_DIFFICULTY` (packet `10`) carries `[difficulty_id,
    locked]` (`0` Peaceful, `1` Easy, `2` Normal, `3` Hard).
  - Exhaustion rates: walking on ground `0.0`; sprinting on ground
    `0.1 * round(horizontal_m * 100) * 0.01`; moving in water
    `0.01 * round(dist_m * 100) * 0.01`; normal jump `0.05` and sprint-jump
    `0.20` (on `prev_on_ground && !on_ground && dy > 0`, with no horizontal
    sprint cost while airborne); breaking any block in Survival `0.005`
    (including zero-hardness blocks); fall damage `0.0`.
  - Per-tick drain: when `exhaustion > 4.0`, subtract `4.0` once per tick and
    decrement `saturation` by `1.0` (floored at `0.0`), else decrement `food`
    by `1` unless Peaceful.
  - Natural healing: fast heal (`food == 20 && saturation > 0.0`) every 10
    ticks adds `min(saturation, 6.0) / 6.0` HP and `min(saturation, 6.0)`
    exhaustion; slow heal (`food >= 18`) every 80 ticks adds `1.0` HP and
    `6.0` exhaustion.
  - Starving (`food == 0`): every 80 ticks deals `1.0` damage down to `10.0`
    HP on Easy, `1.0` HP on Normal, `0.0` (`death.attack.starve`) on Hard,
    and never on Peaceful.
  - Peaceful passive recovery: `+1.0` health every 20 ticks, `+1` food every
    10 ticks, `+1.0` saturation (up to `food`) every 20 ticks.
  - `Set Health` is sent only when health, food, or `(saturation == 0.0)`
    changes since the last packet.
- **Live comparisons against official 26.3.**
  - 5-minute (6,000-tick, 300 checkpoints every 20 ticks) identical movement
    sequence at 20 TPS covering walking, fall damage, fast healing, ground
    sprinting, slow healing, 120 real 12-tick sprint-jump arcs, `food <= 6`
    sprint cutoff, 100 real 12-tick normal jump arcs, and Peaceful recovery:
    **293 / 300 checkpoints matched identically** (all 270 non-Peaceful
    checkpoints 270/270 identical, 0 differences; the 7 transient Peaceful
    checkpoints differed by one 0.5 s `tick_count % 20` phase step with
    identical `+1.0 HP / +2 food / +1.0 sat` per 20 ticks, converging back to
    exact `(20.0, 20, 7.0)` for all remaining 23 checkpoints).
  - Starving & `player.dat` interoperability: Official 26.3's saved
    `players/data/<uuid>.dat` (`hp=12.0, food=0, sat=0.0`) loaded identically
    on RustMC; Easy stopped at `10.0`, Normal stopped at `1.0`, Hard starved
    to death (`0.0`) and respawned to `(20.0, 20, 5.0)` with **0 differences**.

## Exhaustion from fights (28 December 2026)

Read from `foodExhaustionLevel` in the saved players of the official server, before and after single
blows:

- A blow that counts costs the striker 0.1. One that comes too early, or hits somebody in Creative
  mode, costs nothing.
- Whoever loses health pays the `exhaustion` of the damage type: 0.1 for blows, arrows, explosions,
  fire, lava, cactus and lightning, 0 for falls, drowning, magic, burning and starving.
- Nothing is added when absorption or resistance takes all of the harm.

## Eating and drinking (17 December 2026)

Eating and drinking wire packets, durations, food/saturation restoration,
remainders, cancellation, and Creative behavior were measured live on the
official 26.3 server:

- **Wire protocol and rules measured on official 26.3.**
  - Only items carrying `minecraft:consumable` can be eaten or drunk by
    players (fish buckets carry `minecraft:food` without
    `minecraft:consumable` and cannot be eaten).
  - Starting consumption sends `Set Entity Data` (packet `101`), LivingEntity
    index `8` (Byte): `0x01` (main hand) or `0x03` (offhand) to both actor
    and viewers; stopping or finishing clears bit `0` (`0x00` main hand,
    `0x02` offhand).
  - Duration is `round(consume_seconds * 20)` ticks (`32` standard foods, `16`
    `dried_kelp`, `40` `honey_bottle`). Others hear `consumable.sound`
    every 4 ticks once 7/32 of that are over (at ticks 9 to 29, 5 to 13 and
    13 to 37), and when it ends. Chewing is at volume 0.5 or 1.0 with a pitch
    of 1 ± 0.2, drinking at 0.5 and 0.9 to 1.0 (28 December 2026).
  - Completion sends `Entity Event 9` (`FinishUsingItem`) to the actor,
    updates `food = min(20, food + nutrition)` and
    `saturation = min(food, saturation + food.saturation)`. For foods
    everybody hears `consumable.sound` (sound source `6`, pitch 1 ± 0.4) and
    `minecraft:entity.player.burp` (source `7`). It clears hand-active metadata, and in Survival/Adventure
    consumes 1 item while placing `minecraft:use_remainder` (`bowl`,
    `glass_bottle`, `bucket`) in-place when count hits 0 or granting it to
    the inventory when items remain. Creative players may eat at full hunger
    without consuming the item or creating a remainder.
  - Cancellation on `Player Action` status `6` (`ShootArrowOrFinishEating`),
    hotbar slot switch, drop/swap, slot mutation, death, or disconnect clears
    hand-active metadata immediately.
- **Live comparison against official 26.3.**
  - All 47 26.3 items carrying `minecraft:food` or `minecraft:consumable`
    (40 edible foods, 3 non-food drinks `milk_bucket`/`ominous_bottle`/`potion`,
    and 4 non-edible fish buckets) compared live over TCP at 20 TPS from a
    shared `food=6, saturation=0.0` `player.dat`: **47 / 47 matched (0
    differences)** on consume eligibility, duration (ticks), resulting
    `(food, saturation)`, and remainder item.
  - The effects of food are compared in [status effects](effects.md). The
    effects of `potion` are missing.
- **Chorus fruit** (28 December 2026, 15 teleports on the official server).
  - It looks up to 16 times (minecraft.wiki `Chorus Fruit`) for a place at most
    8 blocks away along each axis, and goes down from there to the ground. The
    fraction of the height stays, so the player drops the rest.
  - `player_position`, Entity Event 46, `item.chorus_fruit.teleport` at the new
    place and Level Event 2017 at the old block follow. Its data holds the way in
    whole blocks plus 127, one byte for each axis.
  - It cannot be eaten again for the 20 ticks of its `use_cooldown`.
- An ominous bottle is heard from the middle of the block of the player, after
  `event.mob_effect.bad_omen`.

## Experience orbs and `Set Experience` (17 December 2026)

Measured live on the official Java 26.3 server alongside `reports/registries.json`:

- **Experience orb entity.** `minecraft:experience_orb` has entity type ID `50`.
  `set_entity_data` encodes index `8` (`DATA_VALUE`, serializer `1` VarInt) as
  `08 01 <value:VarInt> ff`.
- **`Set Experience` (`105`).** Wire layout is `progress: f32` (`0.0..1.0`),
  `level: VarInt`, `total_experience: VarInt`. Measured live after picking up
  5 XP from level 0: `3f36db6e 00 05` (`5.0 / 7.0`, level `0`, total `5`).
- **Sounds.** `minecraft:entity.experience_orb.pickup` (`622`) and
  `minecraft:entity.player.levelup` (`1321`) verified from `reports/registries.json`.

## How orbs move and are taken (28 December 2026)

Orbs of a chosen value were summoned on the official 26.3 server beside a player who stood
still, and everything two players were told of them was recorded. An orb tells its place
every 20 ticks; the rules below give every recorded place to a thousandth of a block.

| | |
| --- | --- |
| Each tick | the speed changes, the orb moves, then the speed shrinks to 0.98, on ordinary ground sideways to 0.98 × 0.6 |
| Falling | 0.03 more each tick |
| Landing | it bounces with 0.4 of its speed |
| In water, up to its eyes | 0.0005 more upward each tick, at most 0.06; sideways 0.99 |
| Towards a player | 0.1 × (1 − distance / 8)² more each tick, towards half the height of their eyes |
| Which player | the nearest within 8 blocks, until they are farther away than that; a nearer one who comes later does not matter |

| Start | After 20 ticks | After 40 ticks |
| --- | --- | --- |
| 4, 5, 6 and 7 blocks from the player | 2.665, 4.286, 5.703, 6.933 | taken, 3.043, 5.269, 6.849 |
| 3, 4, 8, 12, 16 and 20 blocks high | 0.315, 0.335, 2.431, 6.431, 10.431, 14.431 | 0, 0, 0, 1.041, 0.91, 0.741 |
| Thrown with 0.2 sideways and 0.4 up | 3.324 far, 1.079 high | 4.519 far |
| In water, at the ground | 0.093 high | 0.321 high |

- **New orbs** appear at the feet of who died, with up to 0.2 to each side and 0 to 0.4 up.
  They are shown at once, before they move. Two animals that have young leave a single orb
  worth 1 to 7, whatever the value; other experience is split.
- **Mined blocks** leave their experience in the middle of the block. 36 to 60 of each were mined
  with a diamond pickaxe:

  | Block | Points |
  | --- | --- |
  | Coal ore | 0 to 2 |
  | Nether gold ore | 0 or 1 |
  | Redstone ore | 1 to 5 |
  | Lapis ore, nether quartz ore | 2 to 5 |
  | Diamond ore, emerald ore | 3 to 7 |
  | Sculk | 1 |
  | Sculk sensors, sculk shrieker, sculk catalyst | 5 |
  | Spawner | 17 to 41, on average 28; RustMC rolls 15 and twice 0 to 14 |
  | Iron, copper and gold ore, ancient debris, trial spawner, sculk vein, amethyst, bookshelf | none |

  Deepslate ores give what the others do. All values of an ore came about equally often.
  48 creepers in ores, spawners and sculk left no experience, although the blocks dropped items
  (28 December 2026).
- **Taking.** A player takes one orb every 2 ticks, 45 orbs in 90 ticks. An orb is touched
  from 1 block to the side and half a block above and below. Everybody who sees it gets
  `take_item_entity`; the client makes the sound.
- **Merging.** Of 60 orbs of the same value in one place 40 were left a second later: orbs
  merge if they are of one value and their ids differ by a multiple of 40. Each looks for
  others every 20 ticks. A merged orb is taken as often as it had orbs.
- **Lava.** An orb whose feet are in a block of lava gets a speed of 0.2 upward and of up to
  0.2 to each side, instead of what it had. The surface of lava is lower than its block, so
  one that falls from one block above hops off unhurt, 13 or 14 ticks from hop to hop; from
  three blocks above it sinks in and burns. Fire, cactus and burning are those of
  [items](items-on-the-ground.md).
- **Streams.** A stream adds 0.014 to its speed once in a tick, to that of an item twice.
- **In the world.** An orb in an entity file has `Value`, `Age` and `Health` as shorts and
  `Count` as an int. RustMC reads and writes them, and leaves an orb that is worth nothing in
  its file.
- **Level up.** `entity.player.levelup` is heard at the player, at every fifth level, with
  a volume of `min(level / 30, 1) × 0.75`. An orb worth 2,000 points, which passes several,
  is heard once, with the volume of level 5.
- **Progress.** `Set Experience` after one orb of 7, 60, 200 and 2,000 points carries
  `00000000`, `3e969695`, `3ee58461` and `3f3229ad` at the levels 1, 5, 11 and 34. That is
  what adding shares of a level gives; the sum of the points divided by the level does not.
