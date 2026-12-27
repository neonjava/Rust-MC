# Cats and ocelots

Measured on the official Java 26.3 server on 24 December 2026, and how RustMC compares.
They were summoned on a plateau of stone and followed by their packets, with `/data get`,
`/attribute`, `/setblock` and a player who stood, stepped, turned, clicked and slept.

## Body

- Both have health 10, speed 0.3, attack damage 3 and no armor. They are 0.6 wide and 0.7
  high, and half of that when young. The eyes of a cat are at 0.35, those of an ocelot at
  0.595, and those of the young at 0.344.
- Cats leave 0 to 2 string (`loot_table/entities/cat.json`), ocelots nothing.
- Entity data of cats: 18 flags (1 sits, 4 tame), 19 owner, 20 coat, 21 lies, 22 is about to
  lie down, 23 collar, 24 voice. Of ocelots: 18 trusts. The pose is 5 while they creep.
- A cat without a coat in its tags is black. Of 200 new ones under a full moon each of the 11
  coats came 11 to 25 times; of 100 under a new moon none was `all_black`. Half of them have
  the voice `royal`.

## Strays

| | Official | RustMC |
| --- | --- | --- |
| Runs from players within, blocks | 16 | 16 |
| Pace, blocks a tick | 0.13 | 0.13 |
| Pace if the player is nearer than 7 blocks | up to 0.57 | up to 0.52 |
| Distance after 58 ticks of creeping to a fish 7 blocks away | 3.2 | 3.0 |

- They do not run from players in Creative.
- They come for cod and salmon. Within 6 blocks a player frightens them by a move of 0.12
  blocks or a turn of 6 degrees, but not by 0.08 blocks or 4 degrees.
- One fish in three tames a cat (24 cats took 65 fish), with entity event 7, otherwise 6. An
  ocelot trusts in one of three as well, with 41 or 40, but only while it comes for the fish:
  one that does not is only in love.

## Tame cats

- An empty hand makes it sit and get up, dye colors its collar, fish heals it by the hunger it
  would fill, and in full health it falls in love.
- It follows from 10 blocks on until it is within 5. From 12 blocks on it teleports to a block
  2 or 3 away from its owner.
- One call in four of a tame cat is `purreow`.
- The coat and the collar of a kitten come from its parents, and it is tame.

| | Official | RustMC |
| --- | --- | --- |
| Distance 20 and 38 ticks after the owner went 11 away | 7.5, 4.5 | 7.3, 4.7 |
| Pairs of cats, cows: ticks until the young one | 59, 60 | 60 by the same rule |

## Naps and nights

- After 40 ticks, and then again and again, it looks for a chest, a lit furnace or a bed
  within 8 blocks, goes there at 0.8 of its pace and sits. It does not go to a furnace
  without fire.
- Five naps took 1,284 to 1,883 ticks, and three were not over after 2,150. RustMC takes a
  number from 1,200 to 2,400. The next nap began 380 to 433 ticks later.
- It leaves when its owner goes away.
- When its owner sleeps it comes to the bed, purrs every 5 ticks and lies down 16 ticks later,
  in all of 42 nights.
- In 43 of 56 mornings there was a gift. RustMC takes a chance of 70 percent (minecraft.wiki,
  Cat) and the items of `loot_table/gameplay/cat_morning_gift.json`.

## Hunting

- Ocelots hunt chickens, and cats hunt rabbits, not the other way round.
- An ocelot creeps up from 14 blocks at 0.07 blocks a tick, rushes from 4 blocks on, and bites
  every 20 ticks.
- On the ground, 2 to 4 blocks away, both leap in one of five ticks: 0.3 blocks a tick upwards,
  0.65 to 0.70 blocks high. They bite when they are down again.

| 16 of each | Official | RustMC |
| --- | --- | --- |
| Cats that leapt on their way to a rabbit | 12 | 9 |
| Ocelots that leapt on their way to a chicken | 10 | 15 |
| Cats and ocelots that went for prey 14 blocks away, of 20 | 20 | 20 |

## Who fears them

| | Official | RustMC |
| --- | --- | --- |
| Nearest that three creepers came to a cat beside a player | 5.6, 4.1, 5.5 | 5.9, 6.4, 6.1 |
| Dives of three phantoms in 14 seconds beside a cat | 8 | 9 |
| Bites | 0 | 0 |
| Lowest above the player | 6 to 8 | 7 to 13 |

- A creeper runs from a cat or an ocelot 5.8 blocks away and not from one at 6.5. Its pace
  is 1.2 times as fast while the cat is nearer than 7 blocks.
- A phantom looks for cats once a second within 16 blocks. Each cat there hisses, and the
  dive is over.

## World files

A tame cat with a collar, a young ocelot that trusts and a stray went from the official
server to RustMC and back: coat, voice, collar, owner, sitting, health, trust and age were
kept, as were two more from RustMC.

## Not done

- Cats of villages and swamp huts and ocelots of jungles do not appear by themselves.
- Young turtles, which cats hunt.
- Whether an open chest keeps a cat away was not measured.
- That tame cats beg for fish with a sound of their own.
