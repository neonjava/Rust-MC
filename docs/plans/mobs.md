# Plan: mobs

Version 0.5. Tracks [#315](https://github.com/RustMC/RustMC/issues/315). Ways around
obstacles are [#310](https://github.com/RustMC/RustMC/issues/310) and already built.

Goal: a player who knows the official server cannot tell from a mob's behaviour
which server they are on.

## Now

`server/game/animals.rs` (`tick_animals`) and `server/game/monsters.rs`
(`tick_monsters`) each decide, move and send everything in one function.

| Part | What RustMC does |
| --- | --- |
| Wandering | Picks a point 2 to 7 blocks away (monsters 3 to 9), then waits 40 to 119 ticks |
| Speed | 0.10 blocks a tick for every animal, 0.125 towards food, 0.20 in panic; `MonsterKind::move_speed` for monsters |
| Head | Always equal to the body: `animal_movement_packets` sends one yaw for both |
| Turning | At once, to any angle |
| Panic | One straight direction for 60 ticks |
| Melee | From 2.1 blocks, every 20 ticks |
| Skeleton | Stands still within 10 blocks, backs off under 4.5 |
| Spider | Runs at the player like a zombie |
| Packets | A whole `entity_position_sync` and a `rotate_head` for every step |
| Sounds | Fixed pitch 1.0, volume 0.4 for animals and 0.7 for monsters, no steps |
| Other mobs | Walk through each other |

## Expected

Measured on 23 December 2026 on the official 26.3 server, on a flat world, by the
player's own client. Idle: ten of each kind for 75 seconds at midnight.

| | Walking | Hurrying | When |
| --- | --- | --- | --- |
| Cow | 0.088 | 0.35 | flees |
| Pig | 0.138 | 0.21 | flees |
| Sheep | 0.117 | 0.18 | flees |
| Chicken | 0.138 | 0.27 | flees |
| Zombie | 0.117 | 0.117 | chases |
| Skeleton | 0.138 | | |
| Spider | 0.127 | 0.20 | chases |
| Creeper | 0.088 | 0.138 | chases |

(Blocks per tick.)

- **Wandering:** 5 to 7 walks a minute, half of them longer than 5.4 to 7.7 blocks
  depending on the kind, up to about 12. Pauses are uneven: half are shorter than 66
  ticks, one in ten is longer than 222.
- **Head:** turns by itself, at most about 10 degrees a tick, and points more than 5
  degrees away from the body for 41 to 50% of the time. Mobs look at a player near them for 15 to
  180 ticks, half of the times for more than 57.
- **Panic:** legs in changing directions until 40 to 65 ticks after the blow.
- **Zombie:** hits every 20 ticks while it touches the player, who does not move.
- **Spider:** leaps from about 3.5 blocks, 1.1 blocks high.
- **Creeper:** starts to hiss at 2.7 blocks and explodes 29 ticks later.
- **Skeleton:** circles its target and changes direction; one arrow in 60 ticks on
  Normal ([bow timings](../provenance/animals-and-monsters.md)).
- **Crowds:** six cows put 0.1 blocks apart are about one block apart after 15 ticks.
- **Sounds:** steps at volume 0.15 and pitch 1.0 for all but creepers; voices at
  volume 1.0 (cow 0.4) and pitch 0.8 to 1.2. Cows, pigs and chickens have voice types
  (`entity.cow_moody.ambient`, `entity.pig_big.ambient`).
- **Packets:** a moving mob is sent mostly every 3 ticks as `move_entity_pos` or
  `move_entity_pos_rot`, now and then as `entity_position_sync`, with `rotate_head`
  and `set_entity_motion` beside them.

Layout of the short moves (minecraft.wiki `Java Edition protocol/Packets`, and equal
to what was recorded):

```
move_entity_pos      id: VarInt, properties: VarInt, moves
move_entity_pos_rot  id: VarInt, properties: VarInt, moves, yaw: byte, pitch: byte
  properties: bit 0 = on the ground, the rest = number of steps
  moves:      no steps: dx, dy, dz as i16 in 1/4096 of a block
              else for each step: ticks VarInt, then dx, dy, dz
move_entity_rot      id: VarInt, on the ground: bool, yaw: byte, pitch: byte
rotate_head          id: VarInt, yaw: byte
```

### To measure

- From how far each kind notices a player, through what, and how soon it gives up.
- At what distance an animal stops in front of food, and what happens if the player
  moves away or puts the food back.
- How far young animals stay from their parent.
- Reach of a zombie and a spider at different angles and heights.
- When a spider is peaceful, and what light has to do with it.
- What makes a creeper stop hissing.
- Which mobs help each other when one is hit.
- How voice types are chosen (biome or chance) and saved.

## Design

A new folder `server/game/mobs/`, used by animals and monsters:

| File | Task |
| --- | --- |
| `goals.rs` | What the mob does now. Each kind has an ordered list; the first that applies wins, and a goal says whether it needs legs, head or both |
| `senses.rs` | Nearest player it may notice, line of sight, memory of who hit it |
| `look.rs` | Turns the head towards what it looks at, and the body after the head and the walk |
| `steer.rs` | Speed from the kind and the goal, turning while walking |
| `crowd.rs` | Pushes mobs and players apart, found through the chunk they stand in |
| `voice.rs` | Voices with type and pitch, and steps by the block below |
| `show.rs` | Remembers what viewers were last told and picks the shortest packet that is true |

```rust
struct Mind {
    goal: Goal,
    look: Look,          // head yaw and pitch, what it looks at, until when
    target: Option<Target>,
    seen: Option<u64>,   // tick at which it last saw its target
    voice_in: u32,
}
```

- `Animal` and `Monster` each get a `Mind`. Their own data (wool, eggs, fuse, bow)
  stays where it is.
- `tick_animals` and `tick_monsters` become: notice, choose a goal, look, steer,
  `stride`, show. `paths` and `stride` are used as they are.
- Goals do not touch the world while they decide. They return what should happen
  (a hit, a shot, a sound), which is applied after all mobs have moved, as now.
- **Limits:** sight lines are checked for a mob at most every few ticks and never for
  mobs nobody watches. Pushing looks only at the chunks around a mob and at a limited
  number of neighbours.
- **Saved:** nothing new, except the voice type, under the name the official server
  uses.

## Steps

1. **Short moves and a free head.** `show.rs`, both packet files. Mobs still behave as
   before; the traffic falls. Measure bytes per second before and after.
2. **Wandering and looking around.** `goals.rs`, `look.rs`, `steer.rs`, speeds of all
   eight kinds.
3. **Animals.** Food, panic, young that follow their parents, partners.
4. **Zombie and creeper.** `senses.rs`, chasing, reach, hissing.
5. **Skeleton and spider.** Circling, leaping, spiders by day.
6. **Crowds.** Pushing mobs and players apart, and the game rule `max_entity_cramming`.
7. **Voices and steps.** Can be done at any time after step 1.
8. **Hidden differences.** Zombies and skeletons sink in water instead of swimming,
   as the comparison for [#310](https://github.com/RustMC/RustMC/issues/310) showed.

After that, more kinds, one family per issue in `server/game/mobs/kinds/`:

1. Kinds close to what exists: husk, stray, bogged, cave spider, drowned, zombie
   villager, baby zombies.
2. Enderman, slime, witch (needs [effects](effects.md)), silverfish, phantom.
3. Wolf, cat, ocelot, fox, rabbit, goat, armadillo, polar bear, panda, frog.
4. Horse, donkey, mule, camel, llama (need riding, see [boats](items.md#boats)).
5. Fish, squid, dolphin, turtle, axolotl, guardian, nautilus.
6. Bee, bat, parrot, allay, golems.

## Tests

- Unit tests with a fixed random generator: the order of goals, the largest turn of a
  head, a creeper that stops hissing, a limit on pushes.
- Packet tests against recorded bytes of the official server.
- Side by side: the same scenes on both servers, comparing speeds, distances,
  timings, sounds and packets, each official scene recorded several times to know its
  own spread.
- Tick times with 100, 300 and 500 test players, before and after each step
  ([how](../BENCHMARKS.md)).

## Done when

Every number above and every answer under *To measure* agrees with the official
server within the spread of its own runs, no tick gets longer than before, and
`docs/provenance/animals-and-monsters.md` has the measurements.
