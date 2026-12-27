# Sounds of blocks

What blocks sound like when somebody puts them down, walks or falls on them, on the
official Java 26.3 server. The clients hear their own player by themselves; what the
server sends is for all others near by. Recorded on 27 December 2026 with two scripted
players: every block that an item places was placed, 390 blocks were walked on, and mobs
and players fell from 2 to 9 blocks. The 1,214 blocks are listed with their group in
`crates/rustmc-server/src/server/game/block_sounds.txt`.

A block has the sounds `<group>.place`, `.step` and `.fall`, a volume and a pitch.

| | Category | Volume | Pitch |
| --- | --- | --- | --- |
| Placed | blocks | (volume + 1) / 2 | 0.8 of its own |
| Step | who walks: players, hostile or neutral creatures | 0.15 of its own | its own |
| Fall that hurts | who falls | 0.5 of its own | 0.75 of its own |

- The block that counts is the one 0.2 blocks below the feet. Carpets, snow and others of
  the tag `inside_step_sound_blocks` count instead of it when the feet are in them, and
  those of `combination_step_sound_blocks` sound together with it, which then has a volume
  of 0.05 and a pitch of 0.8 of its own.
- A player is heard once for about every 1.7 blocks they walk, and not while they sneak.
- Creepers, slimes, endermen, witches, cats, ocelots, foxes and rabbits sound like the
  block below them; other mobs have steps of their own, and silverfish and endermites
  make none.
- Some groups are not what one expects: frosted ice sounds like glass, cauldrons and
  infested blocks like stone, and candle cakes like wool. A block on a wall sounds like
  the one that stands on the ground.

Not done: steps in water and on ladders, sliding down honey, and the sound with which a
dried ghast is placed.
