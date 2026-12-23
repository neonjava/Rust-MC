# Plan: status effects and attributes

Version 0.5. Also solves [#227](https://github.com/RustMC/RustMC/issues/227).
Potions, beacons, witches, enchantments and several kinds of food need this first.

## Now

- There are no effects. Food that gives one (golden apple, rotten flesh) only feeds.
- Speed, reach, health and damage are constants, for example in `game/reach.rs`,
  `game/movement/pace.rs` and `MonsterKind::max_health`.
- `game/digging.rs` and `game/hunger.rs` have `TODO:` lines where effects belong.

## Expected

- 40 effects and 40 attributes are registered in 26.3 (*data*, `reports/registries.json`).
- An effect has a strength of 0 to 255, a duration that can be endless, and flags for
  particles and the icon (*wiki* `Effect` 3953679).
- A stronger effect replaces a weaker one. A weaker one that lasts longer waits hidden
  and comes back afterwards (same page).
- An attribute is a base value and named modifiers, each with one of three ways to
  count (*wiki* `Attribute` 3955838).

### To measure

- For each effect: what it does at strengths 0, 1 and 4, and on which ticks poison,
  regeneration, wither and hunger act.
- The base values of every attribute for players and for each kind of mob.
- What is sent to the player, to others, and after death and respawn.
- How often an entity with effects shows particles, and in which colour.

## Design

| File | Task |
| --- | --- |
| `game/attributes.rs` | Base values, modifiers and the final value, kept until something changes |
| `game/effects.rs` | Active effects of a player or mob: add, run down, act, end |
| `game/effects/kinds.rs` | What each effect does: a modifier, an action every N ticks, or a rule that others ask for |

```rust
struct Effect { kind: EffectKind, strength: u8, left: Option<u32>, flags: Flags, hidden: Option<Box<Effect>> }
struct Attribute { base: f64, modifiers: Vec<Modifier>, value: f64 }
```

- The chain of hidden effects has a limit, because commands and saved files can build it.
- Damage, digging, hunger, reach and the movement checks ask `attributes` instead of
  using constants. The movement check has to accept the new speed from the tick in which
  the client learns of it, or fast players are pulled back.
- **Packets:** `update_mob_effect`, `remove_mob_effect`, `update_attributes`, and the
  particles in `set_entity_data`.
- **Saved:** effects and attributes under the official tags of players and mobs.
  `Monster::other` and `Animal::other` already keep unknown tags; these then get read.
- **Commands:** `effect` and `attribute`.

## Steps

1. **Attributes** for players and mobs, with reach (#227), speed, health and armor read
   from them.
2. **Effects**: adding, ending, saving, packets, the `effect` command, and those that are
   only modifiers (speed, slowness, haste, strength, weakness, health boost).
3. **Effects that act over time**: poison, regeneration, wither, hunger, saturation.
4. **Effects that others ask for**: fire resistance, water breathing, invisibility, night
   vision, jump boost, slow falling, levitation, resistance, absorption.
5. **Food and mobs** that give effects.
6. The rest, each with the thing that gives it (raids, trials, conduits).

## Tests

Strength and time for each effect side by side; two effects of one kind in both orders;
leaving and joining, dying, and a restart in the middle of an effect; a speed effect while
the movement checks watch.

## Done when

Health, speed and digging times with each effect equal the official server, tick by tick
for those that act over time.
