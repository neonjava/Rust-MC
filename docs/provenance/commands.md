# Commands

Where the rules of single commands come from. The overview of all sources is
[PROVENANCE.md](../PROVENANCE.md).

## Teleporting with a direction (23 December 2026)

33 `/tp` commands from the console and from a player with operator rights were run on
the official Java 26.3 server, and the packets to the moved player were read.

- A whole number for x or z means the middle of the block: `10 -50 10` arrives at
  `10.5 -50 10.5`. y is taken as it is.
- A rotation or `facing` is accepted only when the moved players are named before the
  place. `tp 1 2 3 4 5` is an error.
- Without a rotation, Player Position has yaw and pitch marked as relative (flags `8`
  and `16`) with the value 0, so the client keeps its view.
- An absolute angle is sent as it is, with yaw brought into -180 to 180 (`270` becomes
  `-90`) and pitch unchanged (`95` stays `95`; the client limits it). An angle with `~`
  is sent as relative, as the difference to the view of the moved player. `~200` is
  sent as `-160`.
- `facing` sends Player Position as without a rotation, then Player Look At from the
  feet of the player to the place, or to the entity. For an entity, the feet are
  the default and `eyes` is 1.62 blocks higher.
- `~` in the place to face counts from where the sender was before the teleport.
- `^` is no rotation, and `NaN` is refused.

RustMC sends the same packets, except that it always sends x, y and z as absolute.
Only players can be teleported and faced so far.

## Answers and mistakes (28 December 2026)

How commands answer was read from the official Java 26.3 server on 28 December 2026. Two operators
and a player without permission were online, on a flat world. 433 lines were typed by one of the
operators, by the other player and into the console, and every System Chat Message was recorded.

### Who is told

- The sender gets a text with a translation key, such as `commands.time.set.absolute`, so that
  each player reads it in their own language.
- Other operators get the same text in `chat.type.admin`, gray and italic, with the name of the
  sender; for the console it is `Server`. They are not told of questions (`time query`,
  `difficulty`, `list`, all of `attribute`) and of mistakes.
- With `send_command_feedback` off, nobody is told what worked; mistakes are still told. With
  `log_admin_commands` off, only the log changes.
- Who is kicked or banned leaves after the answer. A player whose game mode changes gets
  `gameMode.changed`, unless they changed it themselves.
- What changes nothing is a mistake (`commands.difficulty.failure`), except for `gamemode`, which
  then says nothing.

### Mistakes

Mistakes are red. One in how a line is written has a second message with its place: in gray up to
10 characters before it, `...` if there were more, then in red and underlined what follows, and
`command.context.here`. A click puts the line back into the chat box.

- A word that fits goes before all arguments. If nothing fits and only one argument was tried, its
  mistake is told. If several were, it is `command.unknown.argument` behind the last good part.
- A line that ends too early, or whose first word is unknown, gives `command.unknown.command`.
  Commands that need a higher level are unknown in the same way.
- An argument must end with a space or the line, else it is `command.expected.separator`.

### Time

- `time set` with a name goes on to the next such time: `day` 1,000, `noon` 6,000, `night` 13,000,
  `midnight` 18,000 and `wake_up_from_sleep` 0 ticks after a day began. At 200,000 ticks,
  `time set day` gives 217,000.
- Times may have fractions and units (`1.5d`). `time add` takes numbers below 0 and stops at 0.
- `time query` takes `time`, `gametime` or a timeline. Those of the day and of villagers start
  again after 24,000 ticks, that of the moon after 192,000.

### Comparison

- Of the first 157 lines, 133 have the same messages for all three players; before, 8 did. The
  others are commands that RustMC does not have, the `help` of a longer list, and notes that a
  setting is not saved.
- `ban-ip` and `pardon-ip` take IPv6 addresses. The official server stops at their first colon.
- Missing: mobs as targets, selectors in the text of `say`, components of items, data of summoned
  mobs.

The keys are in the client's language files. The English sentences for the log are RustMC's own.

### What clients are sent

57 commands were run from the console, and what the player concerned and a player beside them were
sent was read.

- `give` shows one item for each stack that fits: it starts like a thrown one, cannot be picked up
  and is gone after a tick. `entity.item.pickup` sounds with volume 0.2 and a pitch of 0.6 to 3.4.
  What does not fit is thrown, but in Creative it is gone.
- `gamemode` sends Player Abilities, Player Info Update, the Game Event and Player Abilities again.
  A spectator is invisible (entity flag `0x20`) and has no effect particles.
- Accept Teleportation says where the client looks; the player looks there from then on.
- Not done: recipes that `give` unlocks, waypoints of the locator bar, and the attribute `scale`.

### Selectors

224 more lines were typed on both servers, nearly all with arguments of selectors. What they say
about players is the same in all of them; mobs as targets are missing.

- `@a` and `@e` choose everybody in the order in which they joined, `@p` and `@n` the nearest one,
  `@r` a random one; `limit` and `sort` change that. `@s` takes neither.
- A command for one target takes `@a[limit=1]`, but not `@a[name=Alex]`.
- `name`, `gamemode`, `type` and `team` may stand again only with `!`, `tag` always, the others once.
- `dx`, `dy` and `dz` make a box that is one block larger than they say, a missing one counts as 0.
  Who reaches into it with any part of the body is in it.
- A range for angles may go on over 180 degrees (`170..-170`), others must go upwards.
- The console stands on the lower corner of the block of the world spawn and looks to the south.
