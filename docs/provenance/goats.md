# Goats

Measured on the official Java 26.3 server on 24 December 2026, and how RustMC compares.
They were summoned on a plateau of stone with pillars, walls and others to ram, and
followed by their packets and with `/data get`. The breaks between rams and jumps are in
their memories, so both could be started at will.

## Body

- Health 10, damage 2 and of the young 1, speed 0.2, no armor. They are 0.9 wide and 1.3 high
  with eyes at 1.105, the young 0.45, 0.65 and 0.594. They fall 13 blocks unhurt.
- Entity data: 18 whether they scream, 19 and 20 the left and the right horn. World files
  keep `IsScreamingGoat`, `HasLeftHorn` and `HasRightHorn`, and in `Brain.memories`
  `ram_cooldown_ticks` and `long_jump_cooling_down`.
- Of 1,000 new ones 26 screamed, 44 had no left and 63 no right horn, none lacked both. RustMC
  lets 2 in 100 scream and one in ten grown ones lack a horn.
- The young have both horns. Of 48 with one parent that screams 30 did as well, of 48 with two
  all: they have the voice of a parent.
- They follow and breed for wheat, from 10 blocks away. A bucket takes milk from grown ones.
  Whoever milks hears it from their own client; the server only tells the others.

## Rams

- They ram players, animals but no goats, monsters and armor stands up to 16 blocks away, 600 to
  6,000 ticks after the last time, those that scream after 100 to 300. If there is nobody they
  look again after 600 or 100 ticks.
- They start from the middle of the block that is 7 blocks from that of the target along the
  x or z axis, the one of the four that is nearest. They walk there with factor 1.25.
- There they lower their head for 21 ticks, with entity event 58 in each, then run with factor
  3 to a block beyond the middle of the target's block. Event 59 raises the head again.
- Until it runs it follows a target that moves to another block: it goes to the new start and
  lowers its head anew. Once it runs it goes straight on and misses.

| | Official | RustMC |
| --- | --- | --- |
| Speed of a cow thrown by a grown goat | 2.65 to 2.67 | 2.67 |
| Speed of a cow thrown by a young goat | 0.79 to 1.20 | 1.00 to 1.20 |
| Rams of 36 goats in 150 seconds, by run | 10, 11 | 15, 11, 12, 13, 11 |
| Jumps of these goats, by run | 26, 37 | 30, 31, 27, 29, 26 |
| Highest place they were at, in blocks above the ground | 10.17 | 10.03 |

- RustMC tells clients of about two throws in three a tick later, when the cow has slowed down to
  0.91 of that already. All 12 official throws that were compared came at full speed.
- One that runs into a block of `snaps_goat_horn` loses a horn, which falls as an item with one of
  the four instruments of its kind. Other blocks only stop it. Young ones lose none.

## Long jumps

- They jump to places up to 5 blocks to each side, up and down that they cannot walk to: never
  on flat ground or up a single block, never 6 blocks up or down.
- They stand for 40 ticks first. Only one try in five comes to a jump, however many places
  there are, since something else comes up; RustMC lets one in four go on. The next try is 300
  to 600 ticks later, after a jump 600 to 1,200.
- The angle is 65, 70, 75 or 80 degrees; of 226 jumps these were 51, 51, 48 and 76. With `d` the
  distance to the middle of the place less half a block, and `h` its height plus half a
  block, the speed is `0.95 * sqrt(0.08 * d^2 / (2 * cos^2 * (d * tan - h)))`. This gives the speeds
  of 210 jumps to eight digits.
- In the air they lose 0.08 blocks a tick upwards and nothing else. Their pose is that of a
  long jump. A flight that is clear for a body of 0.7 of their size explains best which jumps
  they try, but the body itself stays whole: four that flew against pillars were held 0.45
  blocks from them.

## World files

A goat that screams and lacks a horn and a young one went from the official server to RustMC
and back: horns, voice, age and both breaks were kept, as was one more from RustMC.

## Not done

- Goats do not appear by themselves.
- Damage events name the wrong type of damage, as for all blows of mobs (issue 348).
- Players cannot blow the horns.
- Armor stands, which goats ram, do not exist in RustMC.
- Jumps that clip an edge: about one in ten official jumps passes a corner that RustMC holds
  for a wall.
- Goats look for a jump from a ledge that is 3 blocks high or lower only 4 or more blocks away.
  On the official server most of these jumps went that far.
