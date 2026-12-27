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

- A dried ghast is placed with `block.dried_ghast.place`, or `.place_in_water`, at volume
  and pitch 1 for everybody, as the client does not play it. The others hear
  `intentionally_empty` at pitch 0.8 as well.

## Blocks that break

`Level Event` 2001 with the block state shows the pieces of a block and lets it be heard.
Recorded on 28 December 2026 with 30 small buildings, in Survival and in Creative.

| What breaks | Who is told |
| --- | --- |
| The block that a player mines | all but that player |
| What falls with it: torches, carpets, plants, cacti, and the other half of a door, bed or tall plant | everybody |
| In Creative the upper half of a door or tall plant, or the foot of a bed | the others: this half, the other one, and this half again; the player: this half |
| Fire, by hand or with the block below it | nobody; the hand gives 1009 |
| Blocks taken by an explosion | nobody, but everybody for the half that is left of a door or bed |
| Torches washed away by water | nobody |

World Events reach players less than 64 blocks away, measured from their feet to the
corner of the block with the lowest coordinates: 63.8 is near enough, 64.2 is not.

Not done: steps in water and on ladders.
