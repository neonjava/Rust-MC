# Plan: the Nether and the End

Version 0.9. After it, the game can be played from a new world to the credits.

## Now

RustMC has one world, the Overworld. `Game` owns one chunk store, one set of entities and
one queue of block ticks, and positions do not say in which world they are.

## Step 1: several worlds in one server

The largest change that is left, and nothing in it is visible to players. It gets its own
design record before any code.

- **Proposal:** a `World` that owns what belongs to one world: chunk store, entities, block
  ticks, journal keys, light, weather, spawn. `Game` keeps players, chat, commands and
  access, and has a small list of worlds.
- Code that works inside one world gets `&mut World` instead of `&mut Game`. Its type then
  prevents mixing two worlds by accident.
- `Player` gets the world it is in. Seeing others, sounds and explosions look only there.
- **Saved:** the official folders `dimensions/minecraft/overworld`, `the_nether` and
  `the_end`. Worlds of older RustMC versions still open.
- **Order:** entities first, then block ticks, then the store, each as its own pull request
  that changes nothing a player can see. All tests and the numbers for speed stay the same.
- Worlds that nobody visits cost nothing per tick.
- Whether each world later runs on its own thread is decided by
  [ADR-0005](../decisions/ADR-0005.md), not here.

## Step 2: the Nether

1. Terrain, five biomes, ceiling and lava sea, with the generator that makes the Overworld
   from the official noise files.
2. Travelling: portals from 4x5 to 23x23, 80 ticks inside, linking within 128 blocks, a pause
   of 300 ticks for other entities (*wiki* `Nether portal` 3946267). `respawn` for the client.
3. Rules of the world: no water, faster lava, beds that explode, no weather, compass and
   clock.
4. Fortresses, bastions, fossils.
5. Mobs: piglins and trading with them, hoglins, ghasts, blazes, magma cubes, striders,
   wither skeletons. The Wither.
6. Plants, netherite, respawn anchors, lodestones.

## Step 3: the End

1. Terrain: the main island, the empty ring, the outer islands. Portal frames in strongholds.
2. The dragon: its flight, crystals, breath, the way it dies, and calling it again
   (*wiki* `Ender Dragon` 3956556), saved in `ender_dragon_fight.dat`.
3. Gateways, cities, ships, shulkers, chorus.
4. Elytra and rockets, with their own movement checks: gliding is faster than anything the
   checks allow today, so this is measured with great care. Game rule
   `elytra_movement_check`.
5. The credits.

## To measure

- Terrain of both worlds for several seeds, block by block as for the Overworld.
- Where a portal leads for hundreds of places, near each other and far apart.
- What the client is sent when it changes worlds, in order.
- The dragon's phases, times and damage.

## Done when

One person plays from a new world through both worlds to the credits without commands, on a
server that is restarted several times on the way. A second test moves such a world to the
official server and back.
