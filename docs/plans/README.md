# Plans

How each part of RustMC is going to be built, up to version 1.0 for Minecraft
Java 26.3. [Where RustMC is now](../STAGE.md) says what works today; these pages
say what comes next and how.

| Version | Plan | Tracks |
| --- | --- | --- |
| 0.5 | [Mobs](mobs.md) | [#315](https://github.com/RustMC/RustMC/issues/315), [#310](https://github.com/RustMC/RustMC/issues/310) |
| 0.5 | [Farming](farming.md) | [#313](https://github.com/RustMC/RustMC/issues/313) |
| 0.5 | [Status effects and attributes](effects.md) | [#227](https://github.com/RustMC/RustMC/issues/227) |
| 0.5 | [Sleeping](sleeping.md) | |
| 0.5 | [Weather](weather.md) | |
| 0.6 | [Items and workstations](items.md) | [#258](https://github.com/RustMC/RustMC/issues/258), [#254](https://github.com/RustMC/RustMC/issues/254), [#204](https://github.com/RustMC/RustMC/issues/204) |
| 0.7 | [Redstone](redstone.md) | |
| 0.8 | [Structures and villagers](structures.md) | [#176](https://github.com/RustMC/RustMC/issues/176) |
| 0.9 | [The Nether and the End](worlds.md) | |
| 0.10 | [Plugins](plugins.md) | [ADR-0007](../decisions/ADR-0007.md) |
| 1.0 | [Final version for 26.3](final.md) | |

## How to read a plan

- **Now**: what the code does today, with the file.
- **Expected**: what the official 26.3 server does. Each number says where it is
  from: *measured* (recorded on the official server), *data* (the official data
  files and reports) or *wiki* (minecraft.wiki, with the revision). A number from
  the wiki is measured before code depends on it.
- **To measure**: what nobody has recorded yet. Good work for somebody who does
  not want to write Rust.
- **Design**: modules, data, packets and what is saved.
- **Steps**: each one is one issue and one pull request, in this order.
- **Done when**: how it is checked against the official server.

File names in a design are proposals until the first pull request of that plan is
merged. A plan is changed in the pull request that departs from it.

## How to take a step

1. Pick a step whose dependencies are done and comment on its issue. If it has no
   issue, open one with the form *Vanilla behaviour*.
2. Measure first. Put the numbers and the method into `docs/provenance`.
3. Write the code and its tests, then run the same scene on both servers.
4. Open a pull request against `dev/26.3`.

The [rules](../../CONTRIBUTING.md#rules) apply to every step: no code from other
servers and nothing decompiled.

## What every step has to keep

- One thread owns the world (see [how the server works](../ARCHITECTURE.md#how-the-server-works-now)).
  New state lives in `Game` and changes only inside a tick.
- Work per tick has a limit, and what a player can make the server do has one too.
- Randomness comes from the game's own generator, so that tests can repeat it.
- What changes in a tick is written to the journal together, so that a crash
  neither copies nor loses items.
- Worlds of the last release still open.
