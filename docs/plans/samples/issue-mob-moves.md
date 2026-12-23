**Title:** Send mob moves as short steps, with a head of its own

**Labels:** `mobs`, `enhancement` · **Milestone:** 0.5 · **Part of:** #315

---

### Now

For every step of a mob, RustMC sends its viewers a whole position and a head that equals the
body:

- `server/game/animals/packets.rs`, `animal_movement_packets`: `entity_position_sync` (path
  type 0, three `f64`, two `f32`) and `rotate_head` with `animal.yaw`
- `server/game/monsters/packets.rs` does the same for monsters
- `track_animals` and `track_monsters` send both in each tick in which `moved` is set

One player who looks at 80 idle mobs, ten of each kind:

| | Official 26.3 | RustMC |
| --- | --- | --- |
| Packets a second | 689 | 2,556 |
| Bytes a second, without framing | 5,105 | 47,907 |

Part of the difference is that RustMC's mobs also walk more. This step does not change that.

### Expected

Recorded on the official server over 75 seconds, with the layout of minecraft.wiki
`Java Edition protocol/Packets`:

| Packet | Number | When |
| --- | --- | --- |
| `move_entity_pos` | 14,235 | the mob moved, its body did not turn |
| `move_entity_pos_rot` | 7,233 | it moved and turned |
| `move_entity_rot` | 228 | it only turned |
| `rotate_head` | 11,592 | the head turned |
| `entity_position_sync` | 744 | soon after it appears, then rarely |
| `set_entity_motion` | 17,839 | its speed changed |

A walking mob is sent every 3 ticks, sooner when it is pushed or hit.

```
move_entity_pos      id: VarInt, properties: VarInt, moves
move_entity_pos_rot  id: VarInt, properties: VarInt, moves, yaw: byte, pitch: byte
  properties: bit 0 = on the ground, the rest = number of steps
  moves:      no steps: dx, dy, dz as i16 in 1/4096 of a block
              else for each step: ticks VarInt, then dx, dy, dz
```

Example, one step of 3 ticks on the ground: `properties = 3`, `ticks = 3`.

### Proposal

A new `server/game/mobs/show.rs`, used by both kinds of mobs:

```rust
/// What the viewers of a mob believe.
struct Shown { position: [i64; 3], yaw: u8, pitch: u8, head: u8, on_ground: bool, tick: u64, whole_at: u64 }

fn next_packets(id: i32, now: &Pose, shown: &mut Shown, tick: u64) -> Vec<Packet>
```

1. `Animal` and `Monster` get `head_yaw`. Until the next step of #315 it follows `yaw`.
2. `next_packets` compares with `Shown`, in units of 1/4096 of a block, and picks the shortest
   packet that is true. It sends nothing between two sends unless the mob was pushed.
3. A move too long for an `i16` (8 blocks), a teleport and a fixed interval send the whole
   position.
4. The packets are made once for each mob and shared by all viewers, as today.
5. New viewers get `Shown` and not the real position, or their next short move would end in the
   wrong place.

### Edge cases

- **Rounding:** the sum of short moves must not drift. `Shown.position` holds what was sent, and
  the next move is counted from there.
- A mob that stops between two sends: its last move still has to arrive.
- A viewer who comes near between two sends (point 5).
- Knockback has to be seen in the same tick.
- Riding and leads do not exist yet; a comment marks the place.

### Tests

- Bytes of each packet against recorded official ones.
- 10,000 random moves through `next_packets` and a small decoder: the client's position is never
  further than 1/4096 of a block from what was sent.
- Each edge case.

### Done when

- The same mobs on the same walks need no more bytes than on the official server, plus 10%.
- In the 26.3 client mobs walk smoothly, and none stands in the wrong place after ten minutes.
- Ticks with 300 mobs and 100 players are not longer than before.

### Not in this issue

Where mobs go and look, sounds, players and items. Players use the same packets and can follow.
