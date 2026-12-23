# Plan: structures and villagers

Version 0.8. Also finishes [#176](https://github.com/RustMC/RustMC/issues/176).

## Now

The Overworld has terrain, caves, ores, plants and trees. About 98% of the blocks equal
official worlds made without structures ([parity](../PARITY.md)). No structure is made. Villages
of worlds from the official server stay as they were saved.

## Expected

*Data*: 26.3 has 52 structures in 21 sets. 28 are put together from parts at joints; the
others are built by rules of their own.

- **Where:** a set says how often and with which salt. Villages: one try in each area of 34
  by 34 chunks, at least 8 apart. Strongholds: 128 in rings. Mineshafts: 4 in 1,000 chunks.
- **Whether:** the biome at the start has to be in the structure's list.
- **How:** parts, their weights and the changes made to them are in the official files
  (`template_pool`, `processor_list`, and the saved building blocks).
- **Ground:** some raise or dig the terrain around them, before caves and surface are made.

### To measure

- Start chunks of every set for several seeds, against `locate` and saved worlds.
- For structures without files (strongholds, mineshafts, fortresses, monuments, mansions):
  many samples of each, to work out rooms, sizes and chances. We do not read the official
  code, so this takes the most time in this plan.

## Design

A new folder `worldgen/structures/`:

| File | Task |
| --- | --- |
| `placement.rs` | Which chunks start a structure, for all kinds of placement |
| `template.rs` | Reads the official building blocks, turns and mirrors them |
| `pieces.rs` | Joins parts, with limits on size and depth |
| `processors.rs` | Aging, moss, random swaps |
| `shape.rs` | Raising and digging the ground |
| `kinds/` | One file for each structure built by rules |

- A structure reaches over many chunks, and chunks are made on several workers in any
  order. So the plan of a structure (its parts and boxes) is made first, from the seed
  alone, kept in a cache with a limit, and every chunk builds its own share of it.
- The official files are read from the server that the user downloaded, as other data is.
  They are not part of RustMC.
- Loot chests keep the name of their table and a seed, and are filled when opened (`loot`).
- Spawners: `game/spawners.rs`. Trial spawners and vaults follow.
- **Saved:** starts and references in the chunk, so that the official server and
  `locate` find them.

## Steps

1. `placement.rs` and the command `locate`, compared for all 21 sets.
2. `template.rs` and `pieces.rs`, with igloos and shipwrecks as the first small ones.
3. Villages of all five kinds, without villagers. Loot chests.
4. Pyramids, huts, ocean ruins, buried treasure, ruined portals, trail ruins, camps.
5. Outposts, ancient cities, trial chambers.
6. Mineshafts and strongholds. 7. Monuments and mansions.
8. The last differences of the terrain (#176).

Bastions, fortresses and end cities come with [their worlds](worlds.md).

## Villagers

- **Needs:** [mobs](mobs.md), [sleeping](sleeping.md) and step 3 above.
- 15 professions, of which `none` and `nitwit` have no work (*data*).
- Places that matter (beds, workstations, bells) are kept in an index for each region, in
  the official files, so that a villager does not search blocks.
- Parts, one issue each: a day (sleep, work, meet), taking and losing a job, trading and
  its prices, new stock, children, fear and golems, zombies and healing.
- **Raids** last (*wiki* `Raid` 3956620).

## Done when

The same seeds give the same structures in the same places on both servers, block by block
for those from files. For the others the counts of rooms and loot are within the spread of
official worlds. New chunks are made at least as fast as before, measured with and without
structures.
