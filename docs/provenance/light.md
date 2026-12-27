# Light

Part of the [sources](../PROVENANCE.md) of RustMC.

## Directional light occlusion for slabs, stairs, and partial blocks (17 December 2026)

Measured directly on the official Java 26.3 server by building enclosed stone
chambers in chunk `(0, 0)` with sky light above or glowstone outside each of
the six cardinal faces and reading the resulting `level_chunk_with_light`
packets:

- **2x2 quadrant face-union rule.** Light stepping from block `A` to adjacent
  block `B` in direction `dir` is blocked iff the union of `A`'s outgoing face
  and `B`'s incoming face covers the full `1x1` square (`4/4` quadrants in
  shared world coordinates). Verified across single blocks and adjacent pairs
  (e.g., `bottom` slab beside `top` slab seals horizontally while two `bottom`
  slabs stay open; complementary stairs and `farmland`/`dirt_path` beside `top`
  slabs seal horizontally).
- **Snow layers** (corrected 19 December 2026). Every layer covers the full
  bottom face. Beside a `top` slab, layers `4..=7` seal the shared side and
  `1..=3` let light through; the first version of this note said all of them
  did. Two snow blocks side by side stay open. `snow[layers=8]` absorbs all
  light.
- **Comparison.** `814` sky and block light values in `77` cases: `53` single
  blocks (all 40 `oak_stairs` states, 5 `stone_slab` states including
  waterlogged, `snow[layers=1..=8]`) and `24` adjacent pairs, including
  `farmland`, `dirt_path` and every snow layer beside a `top` slab: **814 / 814
  matched (0 differences)**. The official values are in
  `worldgen/light/testdata/official_26_3_partial_light.json`, and the comparison
  runs with the normal tests.
- **Speed** (22 December 2026, i7-13650HX, one thread, release build). Lighting a
  chunk whose surroundings hold 16 full 48x48 rows of partial blocks takes
  0.57 ms; searching the neighbours in a list, as the first version did, took
  60.7 ms. `cargo test --release -p rustmc-server --lib shaped_rows_cost --
  --ignored --nocapture` repeats it.

## Every block state (28 December 2026)

The official 26.3 server built a block of stone with each of the 35,723 block states in it
three times: in a hole of its own, below glowstone with air under it, and beside glowstone with
air behind it. The world was saved, and both servers loaded it and sent its chunks. The light
in the holes, in the blocks and behind them was read from `level_chunk_with_light`:

- **35,723 of 35,723 states the same** in all five places. Before, 2,171 differed: 15 kinds of
  lamps gave no light, and pistons with their arm out, shelves, cakes, shulker boxes, copper
  chests, copper grates, lightning rods, dead corals and others stopped all of it.
- What each block gives is in `worldgen/blocks/shine.rs`. Vaults give 6 while inactive and 12
  otherwise, trial spawners 4 while they wait for players and 8 while they are at work, glow
  lichen 7 only if it covers a side.
- Pistons with their arm out cover the side away from it, the arm the side it pushes to,
  shelves their back, and enchanting tables, end portal frames, stonecutters, sculk sensors,
  shriekers, lecterns and daylight detectors the ground.
- Two such blocks next to each other: 5,082 of 5,124 pairs the same. The other 42 have a piston
  or its arm beside something that fills exactly the quarter it leaves open. RustMC divides a
  side in halves and lets light through there.
