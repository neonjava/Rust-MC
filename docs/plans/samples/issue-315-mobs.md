**Title:** Tracker: mobs behave as on the official server

**Labels:** `mobs`, `enhancement` · **Milestone:** 0.5

---

The eight kinds of mobs that RustMC has do not move, look, sound or fight as on the official
26.3 server. This issue collects the steps. Design and measurements are in
[`docs/plans/mobs.md`](../mobs.md).

### Differences

| | Official 26.3 (measured) | RustMC | Where |
| --- | --- | --- | --- |
| Walking speed | 0.088 (cow, creeper) to 0.138 (pig, chicken, skeleton) blocks a tick | 0.10 for all animals | `animals.rs`, `WALK_SPEED` |
| Fleeing | cow 0.35, pig 0.21, sheep 0.18, chicken 0.27, in changing directions | 0.20, one straight line for 60 ticks | `PANIC_SPEED`, `PANIC_TICKS` |
| Pause between walks | half under 66 ticks, one in ten over 222 | 40 to 119 ticks, all equally likely | `idle_ticks` |
| Head | turns by itself, about 10 degrees a tick, looks at players | always equal to the body | `animal_movement_packets` |
| Creeper | hisses from 2.7 blocks, explodes 29 ticks later | from 3.0 blocks, 30 ticks | `CREEPER_IGNITE_RANGE` |
| Skeleton | circles its target | stands still within 10 blocks | `tick_monsters` |
| Spider | leaps from about 3.5 blocks | walks up to the player | `tick_monsters` |
| Crowds | push each other apart | stand inside each other | not there |
| Steps | a sound for all but creepers, volume 0.15 | none | not there |
| Traffic for 80 idle mobs | 5.1 kB a second | 47.9 kB a second | `animals/packets.rs`, `monsters/packets.rs` |

### See it yourself

On a flat world at midnight, in Creative, on both servers:

1. `/summon cow` ten times and stand still for a minute. Watch the heads.
2. `/gamemode survival`, `/summon skeleton ~ ~ ~14`. The official one walks around you.
3. `/summon spider ~ ~ ~14`. The official one jumps at you.

### Steps

Each one gets its own issue and pull request, in this order.

- [ ] Short moves and a head of its own ([sample](issue-mob-moves.md))
- [ ] Wandering and looking around
- [ ] Animals: food, fleeing, young and parents
- [ ] Zombie and creeper: noticing, chasing, hitting
- [ ] Skeleton circles, spider leaps
- [ ] Crowds push each other apart
- [ ] Voices and steps
- [ ] Zombies and skeletons sink in water

Already done: ways around obstacles, #310.

### Good to start with

- **Voices and steps** needs only `monsters.rs`, `animals.rs` and a sound table.
- **Measuring** needs no Rust: the list *To measure* in the plan.

### Done when

- Every row above agrees with the official server within the spread of its own runs.
- Ticks with 300 mobs and with 100, 300 and 500 players are not longer than before.
- `docs/provenance/animals-and-monsters.md` has the numbers and how to get them again.
