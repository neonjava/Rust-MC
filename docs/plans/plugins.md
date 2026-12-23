# Plan: plugins

Version 0.10. [ADR-0007](../decisions/ADR-0007.md) deferred the choice of a runtime. The first
step below decides it, and changes that record.

## Goal

People can add to a server without changing RustMC, and a bad plugin can be stopped without
stopping the server. Plugins for Paper and other Java servers do not run on RustMC.

## Proposal

WebAssembly modules in a sandbox. They can be written in several languages, run on every
system that RustMC runs on, and reach only what they are given.

| Alternative | Why not first |
| --- | --- |
| Native libraries | One mistake takes the server down, and a new build is needed for each version |
| Separate processes | Safest, but every event has to wait for an answer from outside |
| A scripting language | Easy to start with, but binds everybody to one language |

## Design

- A new crate `rustmc-plugin-api`: the interface that plugins are built against, with its
  own version number.
- `server/plugins/`: finding, checking, starting and stopping plugins.
- **Events** are sent at named points of a tick. A plugin can change or refuse some of them
  (a chat line, a broken block). The rest are news.
- **Changes** are requests that go through the same checks as those of players and commands.
  A plugin never holds a reference into the world.
- **Limits** on memory and time for each call and tick. A plugin that passes them is stopped
  and named in the log.
- **Rights** are listed in the plugin's own file and shown to the operator: files, network,
  commands, player data. Nothing is allowed by default.
- **Own data** in `plugins/<name>/`, with a size limit.

## Steps

1. An experiment: two runtimes, 1,000 events a tick, with time and memory measured, and a
   plugin that loops, one that fills memory and one that crashes. Then the decision.
2. Loading, stopping, limits, the log, the command `plugins`.
3. Events of players: join, leave, chat, commands, breaking, placing, damage.
4. Requests: messages, blocks, items, teleports, own commands.
5. Settings, saved data, permissions.
6. Timers and work outside the tick.
7. The guide and three examples that people really use: homes, protected areas, a
   scoreboard.

## Promise

From 1.0 on, a plugin built for version 1 of the interface runs on every RustMC 1.x. What is
still open to change is marked in the interface.

## Done when

The three examples are built by somebody who did not write the interface, using only the
guide. The three bad plugins of step 1 cannot make a tick longer than their limit.
