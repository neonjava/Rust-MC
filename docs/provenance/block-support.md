# Block support

What holds attached blocks on the official Java 26.3 server, what falls when
it is gone, and how it was found out (22 December 2026).

## How it was measured

On a fresh flat world of the official server, each attached block was set in
place first and the block that should hold it second, so that its arrival made
the server check the attached block again. The world was then saved and read
back. Random ticks and block drops were off.

| Run | Attached blocks | Holding blocks |
| --- | --- | --- |
| Shapes | 27 kinds: torch, lantern, rail, snow and others on the floor or ceiling; wall torch, ladder, button and wall sign in four directions | 4,304 states: every block, and each of its properties changed one at a time |
| Combined shapes | the same 27 kinds | 445 states of 23 kinds of part block with all their properties combined |
| Needs | 64 kinds of attached block and plant | the default state of 1,286 blocks |

## What it showed

A block offers up to four things to what is fixed to it:

| Hold | Needed by | Given by |
| --- | --- | --- |
| A whole face | buttons, levers, ladders, wall torches, tripwire hooks, doors, redstone dust | full blocks; the back of stairs, the flat side of slabs, closed trapdoors and doors; the back of an extended piston |
| The middle of the top or bottom | torches, lanterns, pressure plates | also fences, panes, bars, chains, anvils, and walls that have a post or an arm |
| The rim of the top | rails, repeaters, comparators, pressure plates | also hoppers, composters and cauldrons |
| Being solid | signs and banners | everything but air, fluids, plants and small attached things |

- Leaves hold signs and snow, but nothing that needs a face.
- Redstone dust lies on hoppers too.
- Carpets lie on anything but air. Snow follows the official tags
  `cannot_support_snow_layer` and `support_override_snow_layer`.
- Plants stand on what their official tag names, such as
  `supports_vegetation`, `supports_crops` or `supports_nether_wart`.
- The upper half of a door or a tall plant needs its lower half.

The rules in `server/placement/surfaces.rs` and `support.rs` were compared with
all of these. The answers that differ belong to blocks that did not stay as
they were set, so they say nothing about the rule: dripstone and spikes that
fell, extended pistons that drew back, frosted ice that melted, and dirt paths
that turned to dirt under a block. Air as the second block gives no update, so
it was left out.

## Which side is taken

A torch, sign, banner, lever, button, ladder or lantern that the clicked block
cannot hold looks for another block around its cell. This was read from
clicks sent to both servers with the same view:

- The clicked side comes first, then the others in the order the player looks.
- What has a form of its own for walls (torches, signs, banners) tries all four
  walls once it comes to one. After a click on a side the floor therefore comes
  last, even for a player who looks down; after a click on a ceiling it comes
  first for them.
- The official server turns the head of a player one tick after their packet
  says so. A test that turns and clicks at once measures the view before.

## What drops

A fallen block drops what its loot table says, with no tool and nobody who
broke it. That matters for snow, whose table asks for somebody: a layer that
loses its ground drops nothing.

## When it drops

Measured on 28 December 2026: the hold of 49 kinds of block was taken away, and
the packets show in which tick each block went.

- Columns go one block per tick, from the hold outwards: bamboo, cactus, sugar
  cane, kelp, chorus, scaffolding, stalagmites and sulfur spikes on the floor,
  dripleaf stems, pale hanging moss, and the vines of caves and of the nether.
- What hangs from a ceiling, pointed dripstone and sulfur spikes, falls as a
  whole after 2 ticks (see
  [falling blocks](fluids-and-falling-blocks.md#harm-wear-and-packets-of-falling-blocks-28-december-2026)).
- All others go at once with their hold, also the flower on a cactus and the big
  leaf on its stem.

## Side by side with RustMC

The same clicks went to both servers, each run on a fresh world.

| Run | Checks | Differ |
| --- | --- | --- |
| Random placing and breaking of 26 kinds of block in a box of 5 × 3 × 5, every cell compared after each step | 1,512 | 2 |
| Side taken by torch, sign, banner, lever and ladder: 5 directions × 5 heights of view, clicked from the side and from below | 250 | 0 |
| Hinge of a door clicked against each side of a hopper: 4 sides × 4 directions of view × 2 places on the side | 32 | 0 |
| Items dropped when the holding block or one half of a plant or door is broken | 51 | 0 |

The two that differ are signals: a pressure plate with an item on it powers the
repeater or hopper beside it, and RustMC has no redstone yet.

## Growths and hanging blocks

Vines, water plants, dripstone and the like have rules of their own. They were
measured on 28 December 2026 in the same way: 47 growths with every block and
its shapes beside, below or above them, 432,086 answers in all.

| Growth | Stays with |
| --- | --- |
| Glow lichen, sculk vein, resin clump | a whole face or leaves behind each side; a side without one vanishes, and the block goes with its last side |
| Vine | the same, or a vine above with the same side |
| Hanging roots, amethyst, corals and coral fans, leaf litter, shelf mushrooms, nether vines, bells on a floor or one wall | a whole face |
| Seagrass and kelp | a whole face, but not magma |
| Spore blossom, hanging signs, bells on a ceiling | the middle of the face |
| Cactus flower | the middle of the face, or `support_override_cactus_flower` |
| Pale hanging moss | a whole face, leaves or more of itself |
| Pointed dripstone, sulfur spike | a whole face or its own kind |
| Mushrooms | `overrides_mushroom_light_requirement` in any light; other whole blocks that let no light through only where the light is below 13 |
| Sea pickle | any block that reaches the top of its cell |
| Lily pad, frogspawn | still water; lily pads also on ice |
| Small dripleaf | clay and moss, or under water whatever holds plants |
| Big dripleaf and its stem | itself or its tag; a stem also needs a stem or leaf above |
| Cakes | a solid block |
| Chorus plant | end stone or a chorus plant below, or one beside that stands on either, unless it has blocks both above and below |
| Chorus flower | end stone or a chorus plant below, or exactly one plant beside it with air on the other sides |
| Scaffolding | a whole face or scaffolding below, or scaffolding beside it with a distance below 6 |
| Candles, turtle and sniffer eggs, flower pots, hanging signs on walls, tripwire | nothing |

The rules in `server/placement/growths.rs` were compared with all answers. The
ones that differ belong to test cells that did not stay as they were set:
waterlogged blocks whose water washed the growth away, observers and targets
that sent a signal.

A block that loses its hold shows the breaking effect, except rails, which come
down in silence. This was seen for 350 blocks.

## Not covered

- Scaffolding drops at once; on the official server it falls first.
- A bell between two walls does not change its form when one of them goes.
