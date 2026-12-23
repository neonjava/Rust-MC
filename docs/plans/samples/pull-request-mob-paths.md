**Title:** Let mobs find their way around walls and dangers

**Base:** `dev/26.3` · **Labels:** `mobs` · **Milestone:** 0.5

---

Fixes #310.

### Problem

Mobs walked straight at what they wanted. A fence between a zombie and a player stopped it for
good, and in front of lava or a drop it stood still even if there was a bridge.

### Solution

An A* search among the places that the mob's body fits into, by the real shapes of the blocks.
Water, fire and other dangers add to the length of a way, so a mob takes a detour that is
shorter than the danger is bad.

- **Why places and not blocks:** slabs, farmland and carpets have their own heights, and a spider
  is wider than a block. The search asks `movement::room`, which already knows the shapes.
- **If the goal cannot be reached,** the way leads to the nearest place.
- **Limits:** 8 places for each block of range, 1,500 for all mobs in a tick, and at least 10
  ticks between two searches of one mob. A mob that has to wait keeps its old way.
- **Before each step** the next place is looked at again, because players dig and pour lava.

### Changes

| File | What |
| --- | --- |
| `game/paths.rs` | The search |
| `game/paths/ground.rs` | What a place costs, and whether a body can be there |
| `game/paths/route.rs` | The way of one mob, when to search again, the limit for a tick |
| `game/animals.rs`, `game/monsters.rs` | Ask for the next step instead of walking straight ahead |
| `game/stride.rs` | Says whether a mob got nowhere |

### Compared with the official server

18 rooms on a copy of the same world. *Same* means that the mob gets to the player on both
servers or on neither.

| Mob | Same before | Same now |
| --- | --- | --- |
| Zombie | 8 of 18 | 17 of 18 |
| Cow | 10 of 18 | 15 of 18 |
| Spider | not measured | 16 of 18 |
| Creeper | not measured | 15 of 18 |

All rooms, and why the rest differs: `docs/provenance/mob-paths.md`.

### Speed

Mean tick over 30 seconds:

| Mobs | Before | Now |
| --- | --- | --- |
| 300 cows that wander | 0.8 ms | 1.1 ms |
| 200 zombies around a player walled in | 0.6 ms | 1.5 ms |
| Both | 1.3 ms | 2.6 ms, longest 6.5 ms |

### Tests

11 in `game/paths/tests.rs`: around walls and out of a trap, steps, ditches, lava and magma,
fences and narrow gaps, drops, the limit of a search, and a place that is dug away while the mob
is on its way.

### Security

Players can build rooms that make searches long. The limits above hold for all mobs together, so
the worst case is the second row of the table. The search does not recurse.

### Still missing

- Zombies and skeletons swim instead of sinking.
- Doors that zombies break and villagers open; fish and flying mobs.

### Sources

minecraft.wiki `Mob AI`, revision 3929102, for the costs. The rest was measured on the official
server. How the search works is our own.
