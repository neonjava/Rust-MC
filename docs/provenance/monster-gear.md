# What monsters hold and wear

Measured on the official Java 26.3 server on 28 December 2026.

## New monsters

2,000 of each kind were summoned on each difficulty in a new world, and 2,000 zombies and skeletons on
Normal on day 104 under a full moon.

| | Measured | RustMC's rule |
| --- | --- | --- |
| Zombie, husk or zombie villager with something in the hand, Easy and Normal | 113 of 12,000 | 1 % |
| The same on Hard | 295 of 6,000 | 5 % |
| Iron shovel, sword, spear among those | 271, 61, 75 | 4, 1 and 1 of 6 |
| Any armor in a new world, Easy and Normal | 0 of 20,000 | none |
| Zombies and skeletons with a helmet in a new world, Hard | 185 of 10,000 | 1.9 % |
| The same on Normal, day 104 | 153 of 4,000 | 3.75 % |
| Chestplate after a helmet, leggings, boots, Hard | 160, 146, 131 | 9 of 10 go on |
| The same on Normal | 121, 94, 71 of 153 | 3 of 4 go on |
| Leather, copper, gold, chainmail, iron on Hard | 44, 66, 55, 19, 1 | see below |
| Drowned with a trident | 404 of 6,000 | not given |
| Drowned with a fishing rod | 228 of 6,000 | 3.75 % |
| Drowned with a nautilus shell in the other hand | 207 of 6,000 | 3 % |

- The chance of armor is 15 % times a share that grows from 0 to 1 while the regional difficulty grows
  from 2 to 4. RustMC takes the regional difficulty of a place where no player has been for long, so
  places where players stay do not get more dangerous.
- All pieces are of one material. It is leather, copper or gold with the same chance, and then three
  times with a chance of 0.095 the next better one: chainmail, iron, diamond. These numbers fit the
  measured ones.
- Skeletons, strays and the others with a bow always have one. Drowned wear no armor.
- 130 of 2,000 on Hard can pick items up. RustMC's never do.
- The chances for the rod and the shell are those of minecraft.wiki `Drowned`. Tridents are left out,
  since drowned of RustMC do not throw them.

## What it does

A zombie has 2 armor points without wearing any. Health it lost:

| Wears | Armor | Blow of 4 | Blow of 10 | Fire, 3 | Fall, 3 |
| --- | --- | --- | --- | --- | --- |
| Nothing | 2 | 3.936 | 9.84 | 3 | 3 |
| Golden helmet | 4 | 3.68 | 9.68 | 3 | 3 |
| Iron chestplate | 8 | 3.04 | 8.8 | 3 | 3 |
| All of leather | 9 | 2.88 | 8.4 | 3 | 3 |
| All of iron | 17 | 1.6 | 5.2 | 3 | 3 |
| All of diamond | 22 | 0.8 | 2.2 | 3 | 3 |

- These follow the rule for players. Blows do not wear the armor of monsters.
- A zombie hits with 3, with an iron sword with 8, an iron shovel 6.5 and an iron axe 11, changed by the
  difficulty as before.

## Sunlight

Whenever the sun would set a zombie or skeleton on fire and it has something on its head, it does not
burn. If that can wear out, it loses a point in one of two times. All who see it are told each time. When
it breaks they get `Entity Event` 49, and the mob burns from the next time on. A carved pumpkin does not
wear.

The same saved world was opened on both servers at noon, with eight of each. Seconds after which it
happened:

| | Official | RustMC |
| --- | --- | --- |
| Bare head: dies | 17.5 to 23.5 | 17.6 to 23.8 |
| Iron chestplate, bare head: dies | 18.2 to 24.6 | 18.3 to 23.6 |
| Leather helmet with 10 uses left breaks, zombie | 12.1 to 35.9 | 10.9 to 39.4 |
| The same, skeleton | 16.6 to 34.5 | 15.6 to 33.8 |
| Carved pumpkin, iron helmet | unharmed after 40 | unharmed after 40 |

What viewers are told of all six groups when they come into view is the same to the byte.

## What is left behind

600 zombies in iron armor with an iron sword were killed by a player: 52 helmets, 54 chestplates, 48
leggings, 63 boots and 47 swords fell, 8.8 % of all. RustMC lets 8.5 % fall, as minecraft.wiki `Drops` says.
What falls is worn: most swords had less than 80 of 250 uses left. The way in which chance does that is the one that was
measured with bows ([animals and monsters](animals-and-monsters.md)).

- 150 that nobody killed left nothing.
- `drop_chances` in a saved world count: with a chance of 2 the helmet always fell, unworn and whoever
  killed the mob, with 1 when a player did, and with 0 never.

## Not done yet

Monsters that pick items up, enchanted gear, the tridents of new drowned, and the way in which zombies
use a spear.
