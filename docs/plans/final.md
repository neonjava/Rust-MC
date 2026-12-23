# Plan: the final version for 26.3

Version 1.0. Every other plan is done before it.

## What "final" means

No known crash, no known way to lose or copy items, no known way to damage a world, and a
public list of the differences that are left. It does not mean that there are no unknown
bugs.

## What is still missing then

- **Game rules:** 26.3 has 59 (*data*). Those that belong to a feature come with it; the rest,
  the command `gamerule` and `game_rules.dat` are finished here.
- **Commands:** the remaining ones, with full selectors such as `@a[distance=..5]`.
- **Advancements** from the official files, with `update_advancements`.
- **Statistics:** 9 kinds, 78 of them of the general kind (*data*), with `award_stats`.
- **Scoreboards, teams, boss bars, titles, world border.**
- **Data packs** in the world folder, functions included, with limits on their length.
- **Playing together:** sprinting, swimming and gliding of others, books, maps, the locator
  bar.

Game rules are the first of these and useful early: several plans above need one.

## Before the release

1. No new features.
2. A security review of everything that reads from the network or a file.
3. Every page in `docs/provenance` and every license read again.
4. 100, 300, 500 and 1,000 players, with the numbers and the machine published. 1,000 players
   is a goal and not a promise.
5. Several communities play on it for weeks. Only fixes after that.
6. Worlds of every release since 0.3.0 open.

## Afterwards

26.3 gets fixes. Newer Minecraft versions start on their own branch
([branches](../../CONTRIBUTING.md#branches-and-versions)). Bedrock Edition is planned after 1.0.
