# Plan: redstone

Version 0.7.

Goal: machines that players know from the official server work on the same ticks,
including the odd behaviour that farms rely on.

## Now

- `game/use_block.rs` switches levers, buttons, doors, trapdoors and gates by hand.
  They get `powered=true`, but nothing around them notices.
- `game/ticks.rs` has delayed block ticks with priorities, saved with the chunk. This is
  what repeaters and torches need.
- `game/later.rs` releases buttons. It becomes part of `ticks.rs`.
- There is no `block_event` phase, no moving block and no hopper.

## Expected

| Part | Rule | From |
| --- | --- | --- |
| Dust | Loses one level for each block, 15 at most; points at what it connects to, a cross when alone | wiki `Redstone Dust` 3939978 |
| Repeater | Delay of 2, 4, 6 or 8 ticks; a repeater or comparator from the side locks it | wiki `Redstone Repeater` 3952754 |
| Comparator | 2 ticks; compares or subtracts; containers give `floor(1 + 14 * average fullness)` | wiki `Redstone Comparator` 3952763 |
| Torch | 2 ticks; burns out after more than 8 switches in 60 ticks | wiki `Redstone Torch` 3931211 |
| Observer | Strong power 15 for 2 ticks | wiki `Observer` 3939955 |
| Piston | Pushes up to 12 blocks, moves for 2 ticks, starts at once or a tick later depending on the phase in which it got power | wiki `Piston` 3955125 |
| Slime and honey | Carry the blocks beside them; not each other | wiki `Piston` 3955125 |
| Hopper | Pushes, then pulls, then waits 8 ticks; stops while powered | wiki `Hopper` 3933525 |

### To measure

- The exact order in which neighbours are told, for a changed block, a changed dust and
  a moved piston. This decides whether complex machines work.
- Which blocks conduct power, and which are moved, broken or stop a piston, for every
  block of the block report.
- Quasi-connectivity of pistons, dispensers and droppers.
- Short pulses: what a repeater, comparator, torch, lamp and sticky piston do with one
  or two ticks.
- The order of hoppers in one tick, and of minecarts and items above them.

## Design

A new folder `server/game/redstone/`:

| File | Task |
| --- | --- |
| `power.rs` | Weak and strong power of a state in a direction, power reaching a position |
| `update.rs` | The queue of neighbour updates of a tick |
| `kinds.rs` | A table from block state to its part, built once from the registry |
| `dust.rs` | Shape and level of dust |
| `gates.rs` | Torch, repeater, comparator |
| `sensors.rs` | Observer, plates, tripwire, daylight detector, target, lightning rod |
| `piston.rs` | What moves, moving blocks, pushing entities |
| `movers.rs` | Hopper, dropper, dispenser, crafter |
| `rails.rs` | Powered, detector and activator rails |
| `users.rs` | Lamps, doors, trapdoors, gates, note blocks, bells, TNT |

```rust
trait Component {
    fn weak(&self, state: u32, to: Direction) -> u8;
    fn strong(&self, state: u32, to: Direction) -> u8;
    fn neighbour_changed(&self, game: &mut Game, pos: Pos, from: Pos);
}
```

Whether this is a trait or a `match` over `kinds.rs` is decided in step 1, by measuring
both on a field of dust.

**Order inside a tick.** Today's order is in `Game::tick`: scheduled ticks, falling
blocks, mobs, furnaces. Pistons need a phase for block events after the scheduled ticks,
and hoppers one after the entities. `Game::tick` gets these as named phases, and the
order is recorded in a test.

**Limits.** Updates run from a queue instead of recursion, so depth cannot crash the
server. A tick handles a fixed number of them; the rest is dropped with one line in the
log that names the place. The number is chosen so that the largest test machines stay
far below it.

**Packets.** `block_update` and `section_blocks_update` as now, `block_event` for
pistons and note blocks, `sound` for clicks.

**Saved.** Scheduled ticks exist. New are moving blocks, hopper cooldowns, comparator
output and the contents of dispensers, droppers and crafters, in the official tags.

## Steps

1. **Power and updates.** `power.rs`, `update.rs`, `kinds.rs`; levers, buttons and
   redstone blocks power lamps and iron doors. Needs the update order measured.
2. **Dust and torches.**
3. **Repeater and comparator,** with containers read by comparators.
4. **Hopper, dropper and dispenser,** first with items, then with what dispensers do
   (arrows, water, bone meal, armor).
5. **Pistons.** Pushing, then sticky, then slime and honey, then entities.
6. **Observer, plates, tripwire, target, daylight detector.**
7. **Rails and minecarts,** on the riding base of [boats](items.md#boats).
8. **TNT, note block, bell, crafter,** using `game/explosion`.
9. **Sculk sensors,** which need the 61 game events of the registry.

Steps 4, 6 and 8 do not depend on each other.

## Tests

- Every part alone on both servers, all states against all neighbours, like the 610 cases
  of doors and levers.
- Block changes tick by tick for machines: clocks, pulse makers, a 2x2 and a 3x3 door, an
  item sorter, a cane farm with observers, a flying machine.
- A server that stops in the middle of a machine goes on where it was.
- A lag machine: 10,000 dust that switch every tick must not make a tick longer than its
  limit allows.

## Done when

All machines above give the same changes on the same ticks as on the official server, and
differences that are left are listed in `docs/PARITY.md`.
