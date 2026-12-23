# Beds and sleeping

How beds work on the official Java 26.3 server (23 December 2026), and how RustMC
was compared with it.

## How it was measured

Two test clients joined the official server and clicked beds. Limits, such as times and
distances, were found by halving the range between a click that worked and one that did
not. Every packet to both clients was recorded with its time.

## When somebody can sleep

A click on either half checks these in order. The first that fails is shown above the
hotbar, and nothing after it happens.

| Check | Message (`block.minecraft.` …) | Limit |
| --- | --- | --- |
| The bed is free | `bed.occupied` | the block state decides, also when nobody lies in it |
| The player is near | `bed.too_far_away` | 3 blocks sideways and 2 up or down from the middle of the bottom of either half |
| There is room | `bed.obstructed` | no suffocating block above either half |
| The bed becomes the respawn point | `set_spawn`, in the chat | also by day; told only when it changes |
| It is dark | `bed.no_sleep` | from 12523 to 23477 of a day |
| No monster is near | `bed.not_safe` | its body reaches less than 8 blocks sideways and 5 up or down from the pillow; not checked in Creative |

Half a bed does nothing. Neither does another free bed while the player sleeps. Sneaking
with an item in the hand places the item.

With rain players could sleep from 12002 to 23998, and in a thunderstorm at any time.
RustMC has no weather yet.

Zombies and endermen kept a player awake. Calm zombified piglins, cows, slimes, ghasts
and wolves did not.

## Asleep

- The player is teleported 0.6875 above the bottom of the bed, 0.375 on straw, in the
  middle of the half with the pillow. Entity data 6 becomes the pose 2, and entity data
  14 the place of that half.
- Moves are not accepted, and a client that goes away is put back. Sneaking changes
  nothing.
- Leaving the bed, damage, a teleport, daylight and a broken bed wake the player.
- The number of sleepers and how many are needed go to everybody (`sleep.players_sleeping`,
  or `sleep.skipping_night` when there are enough) each time somebody lies down or
  gets up.
- When enough players have slept for 100 ticks, the clock goes to the start of the next
  day and everybody wakes, without another message. Spectators do not count.

The rule `players_sleeping_percentage` was measured too: 34% of three players are two,
0% is one, and more than 100% ends the skipping (`sleep.not_possible`). RustMC has
no game rules yet and always uses 100%.

## Where players stand up

Seen from the pillow, *side* is to the right of who lies on their back with the feet at
the foot of the bed. If the player looks to that side, both sides are swapped.

1. Beside the pillow, beside the foot, and past the corner of the foot, on *side*
2. Behind the foot
3. Past the other corner, beside the foot and beside the pillow, on the other side
4. Behind the pillow: the corner on the other side, the middle, the corner on *side*
5. On top of the pillow

The first place that fits is taken. The ground there is at the height of the bed's or at most
the top of a fence below it. A block in the place itself carries the player if it is
lower than a whole one. Slabs, soul sand or a path in the ground are too low. Nobody is
put into or onto lava, fire, campfires, magma, cactus or powder snow, or where the
body has no room. Berries, cobwebs and wither roses do not count as dangerous.

Looking exactly along the bed decides for a side as well: with yaw 180 on a bed that
faces south, and yaw 90 on one that faces east, the sides are swapped. For the six other
such directions they are not. This is what an angle in 65536 parts of a turn gives, with
the sine of half a turn a little above zero.

After death the same places are tried with the direction the player looked in when they
clicked the bed. If the bed is gone or closed in, the client is told so (`game_event` 0),
the respawn point is forgotten and the world spawn is used.

## Straw beds

`straw_bed` has the same rules but never becomes the respawn point. When its sleeper
leaves, also after a full night, it breaks without a drop: `block.straw_bed.break_leave`
at the pillow and `level_event` 2014 at the foot.

## Files

A player file holds `respawn` (`pos`, `dimension`, `yaw`, `pitch`) and, while the player sleeps,
`sleeping_pos`. Somebody who leaves the game asleep gets up first. A file with
`sleeping_pos`, from a save during the night, puts the player beside the bed when they join.

## Comparison

A world with 82 beds was built on the official server: all four directions with four
views each, one to ten taken places, 23 blocks in and 14 under the first place, low
ceilings, eight blocks above the bed, straw beds, half a bed, a taken bed, and players near
the limits. In both servers the same client lay down in each and got up again. Every
position, turn, message, sound and pose was the same, and so were the beds afterwards.

Two players then went through whole nights in Creative and Survival, damage, daylight, a
teleport, a broken bed, leaving asleep, death near the bed, 3800 blocks away and with the bed gone. The
messages, poses and places were the same, except for:

- The world spawn after a lost bed is a random block around the same spot on both.
- The official server also sends the clicked block again after a refused click. The client
  has not changed it, so RustMC does not.
- Health that comes back in Peaceful was up to one point apart, by the time a step took.

A world that the official server saved during the night was then opened with RustMC. The player
stood beside the bed.

## Not measured

- Which blocks above a bed other than stone, glass, slabs, leaves, torches, fences and soul
  sand are in the way. RustMC uses its list of suffocating blocks.
- Dangerous blocks other than those named above.
