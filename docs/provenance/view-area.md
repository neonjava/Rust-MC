# The chunks a player is sent

Which chunks the official Java 26.3 server sends to a player, counted on 28 December 2026
from the Level Chunk With Light and Forget Level Chunk packets of a test player who stood
still, with `view-distance=8` on the server.

## Shape

| View distance of the player | Chunks | Reach to each side, from the middle row to the last |
| --- | --- | --- |
| 2 | 49 | 3, 3, 3, 3 |
| 3 | 81 | 4, 4, 4, 4, 4 |
| 4 | 117 | not noted |
| 5 | 157 | 6, 6, 6, 6, 6, 5, 4 |
| 6 | 213 | not noted |
| 8 | 329 | 9, 9, 9, 9, 9, 9, 8, 8, 7, 5 |

One rule gives all of these: with the distances in chunks along each side, less 2 but not
below 0, a chunk is sent if the sum of their squares is below the square of the view
distance. RustMC uses it and sends the same numbers.

## Distance

- It is the smaller of what the server allows and what the player asks for: 12 gives 8.
- Who asks for 1 gets 2.
- The Login packet names the distance of the server (8), not that of the player (4).
- A player who changes it in the game gets the missing chunks and Forget Level Chunk for
  those that are too far, and nothing else. From 4 to 6, 3, 1, 12 and 5: 96 more, 132
  fewer, 32 fewer, 280 more, 172 fewer.

RustMC does the same, at most once a tick.

## Different

The official server also makes and keeps land outside of this area, in a square around
the player. RustMC does not.
