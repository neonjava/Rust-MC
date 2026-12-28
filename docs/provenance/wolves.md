# Wolves

Measured on the official Java 26.3 server on 24 and 28 December 2026, and how RustMC compares.
They were summoned on a plateau of stone and followed by their packets, with `/data get`,
`/attribute`, `/damage` and a player who clicked, struck, held food and went away.

## Body

- Health 8, and 40 when tame, attack damage 4, speed 0.3, no armor. They are 0.6 wide and
  0.85 high, and half of that when young. The eyes are at 0.68, those of the young at 0.344.
- They leave nothing (`loot_table/entities/wolf.json`).
- Entity data: 18 flags (1 sits, 4 tame), 19 owner, 20 begs, 21 collar, 22 the time at which
  the anger ends (-1 if calm), 23 coat, 24 voice.
- The biome gives the coat (`wolf_variant/*.json`): all of 60 in an old growth spruce taiga
  were `chestnut`. The seven voices are equally frequent.

## Anger

- A wolf that was struck, and wild ones 8 and 15 blocks away from it, go for the attacker.
  One 19 blocks away does not.
- The anger lasts 400 to 780 ticks and begins anew in every tick in which the wolf has a foe,
  a player as well as prey (within 379 ticks of each other in up to 78 ticks of a hunt). So viewers
  hear of its anger, and with that of its place, in every tick.
- A wolf forgets a foe who is hidden, but stays angry. One that was struck does so after 300
  ticks (302 to 303 for six), the others of its pack after 60 (61 to 62 for six), and one that
  hunts a sheep at once. One that went for a skeleton kept it for the 500 ticks it was watched. A foe
  40 blocks away is forgotten at once. When the player was in sight again they went for them after
  3 to 42 ticks, half of them within 5. When the player changed to Creative they were calm at once.
- A bite every 20 ticks takes 3, 4 or 6 health from a player on Easy, Normal and Hard.
- They leap from 2 to 4 blocks away, with 0.4 blocks a tick up and ahead, like spiders. How they
  keep up with a foe is in [mob-behaviour.md](mob-behaviour.md#hunts).
- They hunt sheep, rabbits, foxes and skeletons that they see, but no cows and chickens. A new
  wolf notices them as soon as any other mob, with a chance of one in ten per tick: of 96 a quarter
  were angry in tick 2, half by tick 8.
- It sets off to the beat of a second from its first ticks on, whether it hunts, was struck or
  was called: 77 of 96 in tick 22 or 23, 6 in 42 or 43. Until then it strolls and looks around
  like any other, but may leap. It looks ready to attack from the tick in which it sets off until it leaps.
- After a leap it sets off again 2 ticks after the landing, in 178 of 204 cases, or leaps again in
  that tick, in 11. One that set off less than 20 ticks before waits for the rest of them.

| | Official | RustMC |
| --- | --- | --- |
| Ticks between the bites of three wolves in a player | 20 (11 to 20) | 20 |
| Pace after a foe, blocks a tick | 0.2 | 0.2 |

## Tame wolves

- One bone in three tames a wolf (14 wolves took 38 bones), with entity event 7, otherwise 6.
  It sits at once and has all its health.
- Food (`wolf_food`) heals twice the hunger it would fill. In full health the wolf falls in
  love.
- An empty hand makes it sit and get up, dye colors its collar.
- It follows from 10 blocks on until it is within 2, and teleports from 12 on.
- It tilts its head at a player within 8 blocks who holds a bone or its food, after up to 40
  ticks.
- It shakes itself on dry ground after it was in water: entity event 8.
- The young of tame wolves are tame, with 40 health and the coat and collar of a parent.

## Fights for the owner

- It goes for whomever its owner strikes, and for whoever strikes its owner. In both cases
  not for creepers, and not for other pets of the owner.
- One that sits stays out of it. One that is struck itself gets up, also when its owner did
  it, but does not bite the owner.
- Tame wolves leave sheep alone and still hunt skeletons.

## Armor

- It takes the whole blow as wear, 1 for each health, except what is in
  `bypasses_wolf_armor`, such as magic and drowning.
- It cracks with a sound when less than 95, 69 and 32 percent are left, and breaks at 64 with
  entity event 65. The blow that breaks it does no harm.
- Shears take it off. An armadillo scute mends 8, only while the wolf sits.

## Who fears them, and who bites back

- Skeletons and strays run from a wolf 5 blocks away and not from one at 7.

| Two skeletons 5 blocks from a wolf | Official | RustMC |
| --- | --- | --- |
| Distance after 19 and 40 ticks | 7.2, 9.3 | 7.6, 9.9 |

- Zombies, husks, drowned, endermen, creepers, silverfish and endermites go for a wolf that
  bit them. Spiders, witches and slimes do not.

## World files

A tame wolf in dyed armor, a young one and a stray went from the official server to RustMC
and back: coat, voice, collar, owner, sitting, health, armor with its wear and color, and age
were kept, as was one more from RustMC.

## Not done

- Packs do not appear by themselves.
- Young turtles, which wolves hunt.
- An angry wolf in a world file is calm when it is loaded.
- Who else may shear or mend the armor of a wolf was not measured.
- Monsters that a tame wolf kills leave no experience and none of what only players get.
- When exactly wolves pant and whine; the names of the sounds are official.
