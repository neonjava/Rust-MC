# Items on the ground

Measured on 27 December 2026 on the official Java 26.3 server: items were summoned and
thrown in small yards, and a second player noted every packet about them. The cases are
repeated in `server/game/drops/moving/tests.rs`.

## Moving

- In the air an item falls 0.04 faster in each tick and keeps 98 % of its speed. On the
  ground it also keeps only 60 % to the sides, on ice 98 % (blue ice 98.9 %, from the
  `Slipperiness` page of minecraft.wiki).
- On soul sand and honey 40 % of the speed to the sides is left in each tick.
- Items lie on the real shape of a block: on a slab, a chest or a carpet, not in the air
  above it.
- An item that lies still tries to move in one of four ticks, so it falls up to three
  ticks after its ground is gone.
- Slime and beds throw an item up with 0.8 of the speed that a mob gets from them. Dropped
  from 6 and 14 blocks by a player who looked straight down, the first speeds upwards were
  0.565 and 0.741 on slime, 0.422 and 0.563 on a bed, and 0 on stone and honey (28 December
  2026). RustMC: 0.568, 0.750 and 0.424; the last was out of sight.
- Gravity goes on while such an item waits for its turn. So one on a bed never comes to
  rest: it hops with a speed of 0.059 every four ticks, on both servers.

## Water and lava

- An item more than 0.1 deep in water keeps 99 % of its speed to the sides and rises
  0.0005 faster in each tick, up to 0.06. In lava it keeps 95 %.
- A stream adds 0.014 to its speed in each tick, twice, however deep the item is. Lava in
  the Overworld adds a sixth of that.
- Where water falls beside a wall, the stream presses down.
- An item that comes into water splashes: its volume is 0.2 × the root of
  0.2 × (x² + z²) + y² of its speed.

## Burning

Items and experience orbs were summoned in, above and beside fire, soul fire, lava, a cactus
and water, and stepped tick by tick with `/tick step`; `/data get entity` told their health
and `Fire` after each (28 December 2026). Both burn in the same way:

| In | Health it takes, of 5 | Burns on for |
| --- | --- | --- |
| fire | 1 each tick | 160 ticks |
| soul fire | 2 each tick | 160 ticks |
| lava | 4 each tick | 300 ticks |
| a cactus | 1 each tick | |

- What burns loses 1 more in each tick in which the time left is a multiple of 20. So fire
  destroys it in the third tick, soul fire and lava in the second. What flew through a fire
  in two ticks is gone in the 23rd.
- It counts what it touched on its way through a tick, not only where that ends.
- Water puts it out in the first tick, with `entity.generic.extinguish_fire` at volume 0.7.
  Rain does so without a sound, and what falls into a fire in the rain lasts five ticks.
- Viewers see flames, entity flag `0x01`, from the tick after it caught fire until the tick
  after it was put out.
- In lava others hear `entity.generic.burn` at volume 0.4 and a pitch from 2.0 to 2.4: at the
  end of an item, and in every tick in which lava hurts an orb.
- Netherite and ancient debris do not burn, but a cactus destroys them.

## Becoming one

- Items of one kind merge if their boxes are at most half a block apart to the sides. One
  that lies still looks for others every 40 ticks, one that came into another block every 2.
- The larger stack takes the smaller one. It keeps the younger age and the longer wait
  before it can be picked up.

## What viewers are told

- Where an item is every 20 ticks, or at once after a jolt; its speed with it.
- While it floats, its place and speed in every tick in which they change.

## Comparison

RustMC and the official server then ran the same throws: down a slope of ice, through a
pit, into a stream, beside a waterfall and into lava. The paths, the times at which viewers
were told and the sounds agree; the direction of a throw is random on both.

## Not the same

- Slime does not throw items up, and bubble columns do not move them.
- Hoppers do not pick them up.
