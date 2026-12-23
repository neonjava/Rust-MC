# Plan: items and workstations

Version 0.6. Tracks [#258](https://github.com/RustMC/RustMC/issues/258),
[#254](https://github.com/RustMC/RustMC/issues/254) and
[#204](https://github.com/RustMC/RustMC/issues/204).

## Now

- The inventory, chests, crafting table and furnaces work and share `game/windows.rs`.
  26.3 has 25 kinds of windows (*data*).
- Items keep their components, also those RustMC does not use.
- Data of blocks from saved worlds is shown (`storage/shown.rs`), but a placed item does
  not leave its data with the block.
- `world/enchantment.rs` reads the official enchantment files. Nothing enchants yet.

## One way to add a window

Each workstation needs the same parts. They are written down once here:

1. A kind in `OpenKind` with its slots: what may go in, how many, what shift-click does.
2. What the window computes from its slots, without touching the world.
3. What happens when the result is taken: inputs, experience, wear, sound.
4. What happens on closing: slots without storage go back to the player.
5. The same random clicks on both servers, as for chests and crafting (1,870 clicks there),
   until no difference is left.

A full inventory, two players at one block, a block that is broken while open, and a
disconnect with items in the slots are tried for each window. This is where items are
duplicated or lost.

## Blocks that keep what their item carries (#258)

- **Expected:** a banner keeps patterns, a head its owner, a pot its sherds, a shulker box
  its content, and chests and furnaces their name. Breaking gives it back.
- **Design:** `storage/shown.rs` gets a way from item components to block data and back.
  Placing (`game/blocks.rs`) and drops (`game/drops.rs`, `loot`) both use it. Unknown
  components are kept as they are.
- **Campfire:** four slots with their own times, built like `game/furnaces.rs` without a
  window.
- **To measure:** what is saved and sent for each of these blocks, and which data gets lost
  on purpose.

## Enchanting table and anvil (#254)

- **Expected** (*wiki* `Enchanting mechanics` 3956548, `Anvil mechanics` 3921312): up to 15
  bookshelves count, two blocks away, with nothing in between. The anvil charges
  `2^uses - 1` levels for earlier work, refuses from 40 levels on in Survival, and wears
  down in 12% of uses.
- **To measure:** the three offers for known seeds, items and shelf counts, since a wrong
  use of the random numbers shows at once; the price of every pair of items.
- **Design:** `game/enchanting.rs` and `game/anvil.rs` for the windows; prices and choices
  as plain functions in `world/enchantment.rs`, tested without a server. The seed is saved
  with the player.
- **What enchantments do** is separate work: one issue for each group (damage, protection,
  digging, bows, movement, loot), read from the official enchantment files where they say
  it.

## Stonecutter, smithing, loom and others (#204)

- 351 stonecutter and 30 smithing recipes, which `recipes/load.rs` skips today. It has to
  read them; the windows follow the way above.
- Then grindstone, loom, cartography table and lectern.
- Special crafting recipes that are left: banner copies, shields with patterns, larger maps,
  decorated pots, in `recipes/special.rs`.

## Brewing

- **Expected** (*wiki* `Brewing Stand` 3933515): 400 ticks for a brew, blaze powder as fuel.
  26.3 has 46 kinds of potions (*data*).
- **Design:** `game/brewing.rs`, with time and saving like `game/furnaces.rs`. Splash and
  lingering potions fly with `game/arrows/flight.rs`, with their own weight and drag.
- **Needs:** [effects](effects.md).

## Fishing

- **Expected** (*wiki* `Fishing` 3912288): 100 to 600 ticks until a bite, 5 seconds less for
  each level of Lure, slower under a roof, faster in rain; 85% fish, 10% junk, 5% treasure,
  treasure only in open water.
- **Design:** `game/fishing.rs`: the float, the wait, the bite, reeling in. Loot from the
  official tables (`loot_table/gameplay`).
- **To measure:** how the float flies and swims, and how it pulls mobs and items.

## Boats

- **Design:** `game/vehicles/`: who rides what, the seats, getting on and off, and the
  floating of a boat. Minecarts and animals that can be ridden use the same base.
- The client moves a boat itself (`move_vehicle`), so the server checks its speed and the
  blocks in its way as it does for players in `game/movement`.
- **Packets:** `set_passengers`, `move_vehicle`, `paddle_boat`.
- **To measure:** speed on water, ice and land; where riders get off; what breaks a boat.

## Steps

1. Blocks that keep their data (#258), then the campfire.
2. Anvil and grindstone. 3. Enchanting table. 4. Effects of enchantments, by group.
5. Stonecutter, smithing, loom, cartography table, lectern.
6. Brewing and thrown potions. 7. Fishing. 8. Boats.
9. Trading window, filled by villagers in [0.8](structures.md#villagers).

Steps 2, 5, 7 and 8 do not depend on each other.

## Done when

The random clicks of each window end without a difference, prices and offers agree for all
recorded cases, and items survive every way of leaving a window.
