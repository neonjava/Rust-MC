# Breaking, placing and using blocks

Part of the [sources](../PROVENANCE.md) of RustMC.

## Player actions (16 December 2026)

The status numbers of the serverbound Player Action packet were checked because
blocks did not break in Survival with the official 26.3 client.

- A relay between the official client and RustMC recorded 0 when a dig starts, 2
  when the button is released early, 3 when the block breaks, 5 for the drop key,
  4 for the drop key with Control, and 7 for the off-hand key.
- A bot sent each number to the official 26.3 server. Only 0 followed by 3
  broke a block, and 1 did nothing (see "Digs that are interrupted" for 2); 4 threw the whole stack, 5 one
  item, and 7 swapped the hands.

The minecraft.wiki page `Java Edition protocol/Packets` lists "cancelled" as 1
and every later status one lower, which does not match protocol 777.

## Block placement (16 December 2026)

Measured on the official 26.3 server with bots, as a black box, by sending
identical rotations, clicks and held items to both servers and comparing every
resulting state name from Block Update packets.

- **Part 1 (single-block direction, shape, slabs, wall/other-name items and
  replaceable blocks):** 8,545 cases (29 block kinds across all 6 faces, 8 yaw
  angles `0, 45, 90, 135, 180, -135, -90, -45`, 3 pitch angles `-80, 0, 80`,
  and lower/upper cursor heights `0.25` and `0.75`; slab bottom/top/double
  merges from both the slab and a neighbour; alternate-name items including
  wall torches, signs, banners, heads, coral fans, redstone, string, crops,
  cocoa and bamboo; replacing `short_grass`, `fern` and 1-layer `snow`; and
  Survival item consumption on valid vs refused placement): 0 differences.
- **Measured rules:**
  - Horizontal cardinal facing follows `floor(yaw * 4 / 360 + 0.5) & 3`
    (`0=south, 1=west, 2=north, 3=east`).
  - 3D nearest looking direction (`piston`, `observer`, `dispenser`, `dropper`,
    `barrel`, `command_block`, `crafter`) compares view-vector components using
    65,536-step quantized sine/cosine on `f32` radians, matching all diagonal
    45-degree tie-breaks (`yaw=45, pitch=0` -> west; `yaw=-45, pitch=0` -> south;
    `yaw=±135, pitch=0` -> north; `yaw=0, pitch=45` -> south; `yaw=0, pitch=-45`
    -> up).
  - `oak_trapdoor` faces the clicked face on horizontal clicks and opposite the
    player on top/bottom clicks; `half` and slab `type` use `cursor_y > 0.5`
    (exact `0.5` is bottom).
  - `oak_sign` and `white_banner` use `floor((180 + yaw) * 16 / 360 + 0.5) & 15`;
    skulls and heads use `floor(yaw * 16 / 360 + 0.5) & 15` and also place on
    ceilings.
  - `snow` is replaceable only at `layers=1` (`layers=2` places adjacent).
  - Waterlogging triggers only for `water[level=0]` (flowing `water[level=1]`
    leaves `waterlogged=false`), and merging into a double slab clears
    `waterlogged`.

## Blocks that look at what is beside them (28 December 2026)

Two servers with the same flat ground, one player who clicks, and the blocks around the click
read back afterwards:

- Every item that places a block, clicked at a floor, a second time at the same place, at four
  walls, a ceiling, and with four other views: 17,169 blocks compared, 41 differ. Those are ages
  that are drawn by chance, signals of sensors, vaults and daylight detectors, the tops of pale
  moss carpets, and `light`, which only operators change.
- 1,808 rows of clicks one after the other: piles, sides, rails, dust, spikes, scaffolding,
  stems, and a click with a stone, a flower and an empty hand at each block that reacts. What
  differs is listed below.
- 200 random layouts of 3 to 9 rails on uneven ground: 197 the same. The other three have
  detector rails beside plain ones.
- Dust beside each of 23,349 block states: all the same.
- Note blocks above and below 1,273 blocks: the instrument of each.

Rules that these clicks show:

- **Piles.** Up to 4 candles, sea pickles, turtle eggs, petals and leaf litter, and 8 layers of
  snow. A click at a neighbour leads into the pile as well. Who sneaks places beside it, except
  for snow.
- **Sides.** Vines, lichen, veins and resin take the next free side in the order in which the
  player looks. Who looks level along an axis looks at the floor before the walls beside.
- **Nothing replaces itself.** A flower on the same flower, or a plant that could give way, is
  refused.
- **Rails.** A new rail lies the way the player looks unless it joins one. Where three or four
  meet, south comes before north and east before west. Rails beside it turn to it while they
  have a free end. A rail climbs to one that lies a block higher only if it joins any at all.
  Powered, detector and activator rails make no curve: a new one keeps its way, one that was
  there runs east and west.
- **Dust.** Alone it is a cross. It joins dust, and what gives or takes a signal; repeaters only
  at their ends, observers only at their back. It climbs a solid block with dust on it, unless a
  solid block lies on the lower one, and is shown as `up` only at a full side.
- **Dripstone and sulfur spikes** hang for who looks up. From the tip back: tip, frustum,
  middle, base. Two tips that meet merge, unless the player sneaks.
- **Scaffolding** on scaffolding goes on top, or ahead for a click on the top. It reaches out 6
  blocks.
- **Dirt paths and farmland** turn to dirt a tick after a solid block comes to stand on them,
  and at once if they are put under one. Fence gates do not count.
- **Suspicious sand and gravel** fall and are gone when they land.
- **Clicks on air** put the block where the click was.

Clicks on blocks that react, by one player beside another:

| Block | What happens |
| --- | --- |
| Repeater | delay 1 to 4 and back to 1, without a sound |
| Comparator | mode; click at volume 0.3, pitch 0.55 for subtract and 0.5 for compare, for others only |
| Daylight detector | `inverted`, power 0 |
| Note block | note + 1 of 25; block event 0 0, sound of its instrument at volume 3 and pitch 2^((note - 12) / 12). A block on it keeps it silent, a head changes the sound. The first blow plays it too |
| Dust | a cross turns into a dot and back; dust that joins something stays |
| Cake | one bite: 2 food, 0.4 saturation. Who is full only takes one in Creative |
| Statue of a copper golem | standing, sitting, running, star |
| Flower pot | takes the plant in the hand, or gives it back into an empty one |
| Bell | block event 1 with the clicked side, sound at volume 2, for clicks below 0.8124 at the sides that let it swing |
| Dragon egg | flees up to 15 blocks to the sides and 7 up or down |
| Redstone ore | lights up, also from a blow, and goes out by a random tick; the held block is placed |
| Blocks with a menu, lecterns, decorated pots, the front of shelves and bookshelves | take the click, so nothing is placed |

Not covered: the menus and stores of the blocks in the last row, candles on cakes, plants in
composters, signals, scaffolding that falls after a seventh block, and the tops of pale moss
carpets.

## Where a click may be (23 December 2026)

The real 26.3 client sometimes sends a place slightly outside of the clicked block
(seen: `-2.2e-16` for 0 while opening a door). 81 clicks with a block in the hand on
the official 26.3 server, 27 values on each axis:

- From `-0.5` to `1.5` on every axis, both included, the click counts.
- Anything further, `NaN` and infinity included, is acknowledged and does nothing.
  The player stays connected.

## Acknowledgements (28 December 2026)

The changed blocks come first (`Block Update`), then one `Block Changed Ack` with the highest
number at the end of the tick, also for several actions in one tick. The client drops its own
picture of the block with the acknowledgement, so it must know the new one by then. An action out
of reach is only acknowledged.

## What a click is answered with (28 December 2026)

One test client clicked and another one watched, on both servers.

- `Use Item On` within reach is answered with two `Block Update`: the clicked block and the one next
  to the clicked side. They come after sounds and `Open Screen`, whatever the click did, also in
  Adventure and Spectator mode, for the off hand and for a click on air.
- Whoever places a block in Survival mode gets the slot it came from.
- Whoever places or uses a sign gets its block once more before `Open Sign Editor`.

## Changed blocks of a tick (28 December 2026)

Recorded for fills, doors, beds, signs, falling blocks, water, plants without ground and explosions:

- Changes are sent once per tick, after commands, actions and scheduled block ticks and before
  entities move. So a sound or a World Event comes before the block it belongs to.
- One changed block of a section is a `Block Update`, several are one `Section Blocks Update`, up to
  all 4,096. A block that changed twice is sent once. The body is the section (x and z in 22 bits, y
  in 20), the count, and a VarLong for each block: the state, then x, z and y in 4 bits each.
- What is written on a sign follows its block as `Block Entity Data`.
- What entities and digging players change is sent in the next tick. Only a block that lands is also
  sent at once to those who see it fall, for its entity goes in the same tick.

The same steps gave the same packets on RustMC. The order of the blocks within `Section Blocks
Update` differs, which means nothing to a client. RustMC sends no `Bundle Delimiter` around new
entities yet.

## Digs that are interrupted (28 December 2026)

31 digs of dirt with bare hands (15 ticks), recorded for the player who digs and for another one:

- A start or finish out of reach, a finish of another block, status 1, another held item, a change to
  Creative mode or a teleport do not end a dig.
- A start on another block sends the first one again, and the cracks move to the new one. A start on
  air shows others crack stage 10 and then none.
- Who cancels and finishes later still breaks the block if the whole time is over.
- A finish before 70 % of the time is only acknowledged, and the server breaks the block by itself.
  Another finish that comes too early changes nothing while it does.
- The official server does that in the next tick, however long the block takes: the stages it sent
  (31 to 219) show that it counts from an earlier time. RustMC waits for the rest of the time
  instead, for a changed client could otherwise break every block at once.

## Doors and beds (16 December 2026)

- **Which blocks are full.** A door was placed on the official 26.3 server beside
  every one of the 1,286 blocks, clicked on the half away from it. It hung on the
  side of the block, and so counted it as full, for 455 of them. All are in the
  official `causes_suffocation` tag except `chorus_flower`; the properties, tags
  and names in `placement/double.rs` take the partial blocks out again and give
  the measured answer for every block.
- **Hinges, beds and breaking.** Random doors and beds were placed between random
  neighbours on both servers, with the click at random points and the player
  turned in ten directions, and one half was broken again. Of 90 checks (seed 11)
  one differed, where the official server had turned farmland under a block back
  into dirt.

## Switchable blocks (16 December 2026)

Measured on the official 26.3 server with two bots (`Actor` and `Obs`) as a black
box, then compared side-by-side against RustMC on identical worlds copied from the
official server.

- **Sneak bypass.** `Player Input` bit 5 (`0x20`) sets sneaking; sneaking skips
  block interaction only when at least one hand holds an item. Sneaking with both
  hands empty still toggles the block.
- **Actor sound exclusion.** Doors, trapdoors, fence gates and button presses send
  `Sound Effect` (source `4`, Blocks, range 16 blocks) only to nearby players other
  than the actor (the client plays its own sound). Levers (volume `0.3`, pitch
  `0.6` on / `0.5` off) and scheduled button releases send `Sound Effect` to
  everyone in range, the actor included.
- **Fence gate direction.** Opening a closed gate flips `facing` to the player's
  horizontal facing (`floor(yaw / 90 + 0.5) mod 4`: 0 south, 1 west, 2 north,
  3 east) only when the gate currently faces the opposite direction.
- **Button timing.** Stone and polished blackstone buttons release after 20 ticks;
  all wooden buttons (including cherry, bamboo, crimson, warped, pale oak and
  poplar) release after 30 ticks. Clicking an already-powered button consumes the
  click without placing a held block or replaying the sound.
  The release is one of the chunk's `block_ticks`, named by the button, so it outlives a restart
  (RustMC since 28 December 2026).
- **Side-by-side check.** 610 cases covering all 22 doors (both halves, iron left
  closed), 22 trapdoors, 13 fence gates (both sides), levers (floor/wall/ceiling),
  15 buttons, sounds, timing and sneaking: 0 of 610 differed.

## Block reach distance (17 December 2026)

Measured directly on the official Java 26.3 server with a test client sending
`player_action` and `use_item_on` packets:

- **AABB reach boundaries.** With a target block at `(10, 101, 5)` and player
  standing on `y = 100`, Survival accepted `x = 4.51` (distance `5.49` to AABB)
  and rejected `x = 4.49` (`5.51`); Creative accepted `x = 4.01` (`5.99`) and
  rejected `x = 3.99` (`6.01`). This confirms Euclidean distance from the eye
  to the target's unit AABB against `block_interaction_range + 1.0` (`5.5`
  Survival, `6.0` Creative).
- **Sneaking eye height.** Overhead target at `y = 107` from `y = 100` was
  reachable while standing (`eye = 101.62`, distance `5.38`) and rejected while
  sneaking (`eye = 101.27`, distance `5.73`), while `y = 106` succeeded while
  sneaking.
- **No line-of-sight check (#174).** Official 26.3 does not test for walls
  between the player and the block: a modified client can break or place
  blocks behind a 3x3 stone wall within distance. RustMC matches this and
  checks distance only (`server/game/reach.rs`).

## Survival digging, tools and harvest drops (17 December 2026)

All 1,280 non-air, non-fluid blocks of Minecraft Java 26.3 were measured live
on the official 26.3 server by timing bare-hand digging (with `Block Destruction`
stage packets) and probing drops by hand vs. with a Netherite tool:

- **Hardness and tool requirement.** Every one of the 1,280 blocks was assigned
  its exact hardness (`-1.0` for unbreakable, `0.0` for instant, positive
  values including 26.3 additions such as `sulfur_*`, `*_wool_slab`,
  `*_wool_stairs`, and `*_copper_chest`) and `requires_correct_tool_for_drops`
  flag in `server/game/digging/hardness.rs`: **1,280 / 1,280 matched** (0
  differences).
- **Rules measured on official 26.3.**
  - `FinishedDigging` is `Player Action` status `3` (`CancelledDigging` is `2`).
  - Early-finish headroom is `0.7` (`oak_log` 60-tick break accepted at tick
    `41 + 1 = 42` -> `0.70`, not at tick `38 + 1 = 39` -> `0.65`).
  - `Block Destruction` (clientbound packet `5`) broadcasts unclamped
    `floor(delta * (elapsed + 1) * 10)` to viewers within 32 blocks on each
    stage change, and `255` on cancel/finish.
  - `minecraft:tool` rules apply the first matching `speed` rule even when a
    preceding `incorrect_for_*_tool` rule sets `correct_for_drops: false`
    (which switches the divisor from `30.0` to `100.0` and suppresses drops).
  - Tool wear uses `damage_per_block` from `minecraft:tool` (`0` on
    zero-hardness blocks except `minecraft:shears`, which wears `1`), reduced
    by `minecraft:unbreaking` (`1 / (level + 1)`), and sends `Entity Event 47`
    to both the digger and viewers when `damage >= max_damage`.
  - Wall variants (`*_wall_sign`, `*_wall_hanging_sign`, `*_wall_banner`,
    `*_wall_torch`, `*_wall_head`, `*_wall_skull`, `*_wall_fan`, `wall_torch`)
    resolve to their standing block's loot table, and `minecraft:dynamic`
    entries evaluate their conditions before falling through in `alternatives`
    (needed for uncracked `decorated_pot`).
- **Live comparison against official 26.3.**
  - 68 `(block, tool, Efficiency, airborne)` pairs compared live over TCP at
    20 TPS plus tool-break `Entity Event 47` and crack clear: **68 / 68
    matched (0 differences)**; events `(True, True, True)` on both servers.
  - All 1,265 breakable blocks broken once by hand on official 26.3 and
    compared against RustMC's harvest gating + loot evaluator: **1,264 / 1,265
    matched** (1,257 deterministic + 7 random-chance pools); 1 known
    difference (`minecraft:dragon_egg`, which teleports on Survival left-click
    on official 26.3 instead of being dug).

## Signs (22 December 2026)

Measured on the official 26.3 server with one or two test clients that sent
packets by hand; the server's answers, `/data get block` and the saved chunk
files were read.

- **Packets.** Open Sign Editor is the position and whether it is the front.
  Update Sign is the position, the four lines and then the side. The side in front
  of the lines, as older protocol pages have it, is refused.
- **Lines.** Up to 384 characters each, counted as Java does; 385 disconnect the
  player. `§` with a code (`0`-`9`, `a`-`f`, `k`-`o`, `r`) is taken out; `§` alone
  or with another letter stays, as do line breaks and control characters.
- **Placing** opens the editor for the front, for the player who placed it.
- **Using** a sign opens it on the side the player stands at, whatever they hold,
  also when they sneak with an empty hand. Front and back are divided by the plane
  of the sign: through the middle of the block for standing and hanging signs, 1/16
  from the wall for signs on a wall.
- **One writer.** While someone writes, the editor does not open for others. The
  first text ends it. It also ends when the writer dies or is more than 4 blocks
  beyond their reach (8.92 blocks from the eyes accepted and 9.22 refused in
  Creative), also if they come back, and when the sign is replaced. Text that
  comes after that is ignored. The side that counts is the one in the packet.
- **Dyes, glow ink, ink sacs** change the side the player stands at if it has text
  and would look different, and one is used up; else the editor opens. Honeycomb
  waxes a sign, also a blank one. A waxed sign only makes a sound. All sounds and
  the wax particles go to everyone near, the player included.
- **Sneaking with an item** skips the sign, so a block can be placed against it.
  In Adventure and Spectator nothing happens.
- **Hanging signs.** With a hanging sign in the hand, using one that hangs from
  the ceiling from below, or one on a wall anywhere but on its two faces, places
  another one.
- **Files.** `minecraft:sign` and `minecraft:hanging_sign` have `front_text`,
  `back_text` (each `messages`, `color`, `has_glowing_text`), `is_waxed`,
  `components` and `keepPacked`. If one of the lines is formatted, the plain ones
  stand in a compound under an empty name.

A world with signs went from the official server to RustMC, was written on, had
its server ended with `kill -9`, and went back: the official server read every
text, color, glow and wax as RustMC had shown them.

## Double chests (22 December 2026)

A test client placed a chest on the official 26.3 server in 620 situations: two
view directions, with and without sneaking, one chest on each side in every
facing and type, chests on two sides, and every pair of the ten kinds of chests.
The block updates it got are in `server/placement/chest/recorded.txt`, and a test
replays them all.

- A chest joins a single one beside it that faces the same way: first the one
  clockwise of its facing, then the one counter-clockwise.
- A player who sneaks gets a single chest, unless they click the side of a single
  chest. It then joins that one and turns the way it faces.
- Only equal chests join, but copper chests of any age do, waxed or not. Both
  become the younger of the two, and are waxed only if both were.
- When one half is replaced by air or another block, the other is `single` and
  keeps its name and contents: 160 of 160, over all kinds, facings and halves.
