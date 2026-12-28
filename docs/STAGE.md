# Where RustMC is now

**Stage: early, but playable.** You can join, build, mine and talk with friends
in a world that looks like vanilla. It is not a full survival game yet.

Version 0.3.0 for Minecraft Java 26.3. Last updated 23 December 2026.

| Step | | State |
| ---: | --- | --- |
| 1 | Join, build and play together | Done |
| 2 | Vanilla-style terrain | Done, without structures |
| 3 | Inventory, health and saving | Done |
| 4 | Doors, chests, stairs, water and lava | **In progress**: water, lava, falling blocks, connected fences and walls, and blocks that fall without support done; redstone is missing |
| 5 | Crafting, furnaces, tools and hunger | **In progress**: crafting, furnaces, tools, hunger and experience done; enchanting and brewing are missing |
| 6 | Animals, then monsters and fighting | Started: four animals and eleven monsters, and fighting them |
| 7 | Villages and other structures | Planned |
| 8 | The Nether, then the End | Planned |

## Joining

- [x] Shows up in the server list
- [x] Join with the normal client, in offline mode
- [ ] Join with a checked Minecraft account: built, but not tried with a real one
- [x] Whitelist, and bans of players and IP addresses
- [ ] Bedrock Edition

## World

- [x] Biomes, caves, ores, trees, plants and light
- [x] Day and night
- [x] About 98% of blocks match worlds made by the official server ([how it is measured](PARITY.md))
- [ ] Villages, mineshafts, strongholds and other structures
- [x] Rain, thunderstorms, snow and ice
- [x] Fire that spreads, burns blocks and goes out, lit by lava or by hand
- [x] Lightning, lightning rods and charged creepers
- [ ] The Nether and the End

## Building

- [x] Break and place blocks, also after a restart
- [x] Creative inventory
- [x] Stairs, logs, slabs, doors and beds placed the way you face and click
- [x] Doors, trapdoors, gates, levers and buttons
- [x] Fences, walls, panes and stair corners that connect
- [x] Torches, rails, signs, doors, carpets, flowers, cactus, sugar cane and bamboo that fall when what holds them is gone (plain vines still stay)
- [x] Chests that join to double chests
- [x] Chests, barrels, the crafting table and furnaces, saved in official chunks
- [x] Water and lava flowing, sand and gravel falling
- [x] Writing on signs, with dyes, glow ink and wax
- [ ] Redstone

## Survival

- [x] A start on land in new worlds, players spread around it, and compasses that point at it
- [x] Health, fall damage, death and respawning
- [x] Lava, fire, drowning, suffocation, powder snow, magma blocks, cactus, campfires, berry bushes and wither roses
- [x] The same dangers for animals and monsters, which keep clear of them
- [x] Mobs that find their way around walls, over bridges and up steps
- [x] Mobs that sink, swim and drift in water
- [x] Mobs that walk, look, hunt, push and sound as on the official server, and young animals that stay near the grown
- [x] Water, hay, slime, beds, ladders and webs that soften or end a fall
- [x] Mined blocks drop items, and you pick them up
- [x] The whole inventory, armor slots, off hand and throwing items
- [x] Faster and slower tools that wear out
- [x] Crafting in the 2x2 grid of the inventory and at a 3x3 crafting table, with the recipe book
- [x] Furnaces, smokers and blast furnaces that keep smelting while nobody looks
- [x] Hunger, eating and experience
- [x] Cows, pigs, sheep and chickens; zombies, skeletons, spiders and creepers, and fighting them
- [x] Monsters that appear by themselves, by biome and light
- [x] Herds that come with new land, by biome
- [x] Husks, zombie villagers, drowned, strays, bogged, parched, cave spiders and young zombies
- [x] Slimes in three sizes, in swamps and in slime chunks
- [x] Endermen that mind a gaze, teleport and carry blocks
- [x] Witches that throw and drink potions
- [x] Silverfish that hide in blocks and call others, and endermites
- [x] Phantoms that dive at players who have not slept for three days
- [x] Wolves: packs, taming, fights for the owner, armor, and monsters that bite back
- [x] Rabbits: hops, coats by biome, flight, and carrots they steal
- [x] Foxes: coats, items in the mouth, sleep by day, trust, the pounce, and berries
- [x] Goats: rams, long jumps, horns, screamers and milk
- [x] Armadillos: rolling up, scutes, brushing, and spiders that fear them
- [x] Cats and ocelots: taming, trust, naps, gifts, and creepers and phantoms that fear them
- [x] Crops, farmland, saplings and other plants that grow, with bone meal and hoes
- [x] Blows that need their time, critical hits, sweeps, and hits that others see and hear
- [x] Sounds of blocks that others place, walk on, fall on and mine
- [x] Bows with arrows you can collect again, and shields that stop blows, arrows and explosions
- [x] Status effects of players, from food and commands
- [x] Beds: sleeping, skipping the night and coming back there after death
- [ ] Enchanting and brewing; effects of mobs other than poison
- [ ] Villagers and every other animal and monster

## Playing together

- [x] Chat with signed messages, and a line when somebody joins or leaves
- [x] [Commands](COMMANDS.md), suggested while you type
- [x] Game rules, saved with the world; 28 of 58 take effect
- [x] See other players move
- [x] See them sneak, swing an arm, hold items and wear armor, with their skin layers
- [ ] See them sprint, swim and glide

## Running a server

- [x] Worlds and players saved in Minecraft's own formats
- [x] Operators and permission levels
- [x] One command to start, with `server.properties`
- [x] Room for hundreds of players in one world, measured with [test players](BENCHMARKS.md#hundreds-of-players-23-december-2026)
- [x] Checks how players move: not through walls, not too far, no hovering
- [x] Pterodactyl: the egg installs and runs in the panel's own containers (not clicked through in a whole panel yet)
- [ ] Plugins

Known problems are in the [issues](https://github.com/RustMC/RustMC/issues).
Talk about what comes next on [Discord](https://discord.gg/8h6gsAFHTP).
