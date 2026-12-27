//! What the texts of commands say in English, for the console and the log.
//!
//! Why: the log is read without a client, and the server has no language files.
//! Done: every key that `commands` uses.

/// What stands where a gap of the sentence is.
const GAP: &str = "{}";

/// Every key with its sentence.
pub(super) const SENTENCES: [(&str, &str); 125] = [
    (
        "argument.anchor.invalid",
        "Unknown anchor {}; use feet or eyes",
    ),
    ("argument.entity.invalid", "This is no player name"),
    ("argument.entity.notfound.entity", "No entity was found"),
    ("argument.entity.notfound.player", "No player was found"),
    (
        "argument.entity.selector.missing",
        "The kind of selector is missing",
    ),
    ("argument.entity.selector.unknown", "Unknown selector {}"),
    ("argument.entity.toomany", "Only one entity is allowed here"),
    ("argument.gamemode.invalid", "Unknown game mode: {}"),
    ("argument.id.invalid", "Invalid ID"),
    (
        "argument.integer.big",
        "The number must be {} at most, not {}",
    ),
    (
        "argument.integer.low",
        "The number must be {} at least, not {}",
    ),
    ("argument.item.id.invalid", "Unknown item '{}'"),
    ("argument.player.entities", "Only players are allowed here"),
    ("argument.player.toomany", "Only one player is allowed here"),
    ("argument.player.unknown", "That player does not exist"),
    ("argument.pos.missing.double", "A coordinate is missing"),
    (
        "argument.pos.mixed",
        "Use ^ for all coordinates or for none",
    ),
    ("argument.pos3d.incomplete", "Three coordinates are needed"),
    ("argument.resource.not_found", "Can't find {} in {}"),
    ("argument.rotation.incomplete", "Two angles are needed"),
    ("argument.time.invalid_unit", "Unknown unit of time"),
    (
        "argument.time.tick_count_too_low",
        "The time must be {} ticks at least, not {}",
    ),
    ("chat.square_brackets", "[{}]"),
    ("chat.type.admin", "[{}: {}]"),
    ("command.context.here", "<-- here"),
    (
        "command.expected.separator",
        "A space is missing after an argument",
    ),
    (
        "command.unknown.argument",
        "Wrong argument for this command",
    ),
    ("command.unknown.command", "Unknown or unfinished command"),
    (
        "commands.attribute.base_value.get.success",
        "The base of {} of {} is {}",
    ),
    (
        "commands.attribute.base_value.reset.success",
        "The base of {} of {} is {} again",
    ),
    (
        "commands.attribute.base_value.set.success",
        "The base of {} of {} is now {}",
    ),
    (
        "commands.attribute.failed.modifier_already_present",
        "Modifier {} is on {} of {} already",
    ),
    (
        "commands.attribute.failed.no_modifier",
        "{} of {} has no modifier {}",
    ),
    (
        "commands.attribute.modifier.add.success",
        "Added modifier {} to {} of {}",
    ),
    (
        "commands.attribute.modifier.remove.success",
        "Removed modifier {} from {} of {}",
    ),
    (
        "commands.attribute.modifier.value.get.success",
        "Modifier {} on {} of {} is {}",
    ),
    ("commands.attribute.value.get.success", "{} of {} is {}"),
    (
        "commands.ban.failed",
        "Nothing changed. The player is already banned",
    ),
    ("commands.ban.success", "Banned {}: {}"),
    (
        "commands.banip.failed",
        "Nothing changed. That IP is already banned",
    ),
    ("commands.banip.info", "This ban affects {} player(s): {}"),
    (
        "commands.banip.invalid",
        "Invalid IP address or unknown player",
    ),
    ("commands.banip.success", "Banned IP {}: {}"),
    ("commands.banlist.entry", "{} was banned by {}: {}"),
    ("commands.banlist.list", "There are {} ban(s):"),
    ("commands.banlist.none", "There are no bans"),
    (
        "commands.deop.failed",
        "Nothing changed. The player is not an operator",
    ),
    (
        "commands.deop.success",
        "Made {} no longer a server operator",
    ),
    (
        "commands.difficulty.failure",
        "Nothing changed. The difficulty is {} already",
    ),
    ("commands.difficulty.query", "The difficulty is {}"),
    ("commands.difficulty.success", "The difficulty is now {}"),
    (
        "commands.effect.clear.everything.failed",
        "The target has no effects",
    ),
    (
        "commands.effect.clear.everything.success.multiple",
        "Removed every effect from {} targets",
    ),
    (
        "commands.effect.clear.everything.success.single",
        "Removed every effect from {}",
    ),
    (
        "commands.effect.clear.specific.failed",
        "The target does not have this effect",
    ),
    (
        "commands.effect.clear.specific.success.multiple",
        "Removed {} from {} targets",
    ),
    (
        "commands.effect.clear.specific.success.single",
        "Removed {} from {}",
    ),
    (
        "commands.effect.give.failed",
        "The target is immune or has something stronger",
    ),
    (
        "commands.effect.give.success.multiple",
        "Gave {} to {} targets for {} seconds",
    ),
    (
        "commands.effect.give.success.single",
        "Gave {} to {} for {} seconds",
    ),
    (
        "commands.gamemode.success.other",
        "Set the game mode of {} to {}",
    ),
    ("commands.gamemode.success.self", "Set own game mode to {}"),
    ("commands.gamerule.not_set", "Game rule {} is {} already"),
    ("commands.gamerule.query", "Game rule {} is {}"),
    ("commands.gamerule.set", "Game rule {} is now {}"),
    (
        "commands.give.failed.toomanyitems",
        "Can't give more than {} of {}",
    ),
    ("commands.give.success.multiple", "Gave {} {} to {} players"),
    ("commands.give.success.single", "Gave {} {} to {}"),
    (
        "commands.help.failed",
        "Unknown command or not enough permissions",
    ),
    ("commands.kick.success", "Kicked {}: {}"),
    ("commands.list.nameAndId", "{} ({})"),
    (
        "commands.list.players",
        "There are {} of a max of {} players online: {}",
    ),
    (
        "commands.op.failed",
        "Nothing changed. The player already is an operator",
    ),
    ("commands.op.success", "Made {} a server operator"),
    (
        "commands.pardon.failed",
        "Nothing changed. The player isn't banned",
    ),
    ("commands.pardon.success", "Unbanned {}"),
    (
        "commands.pardonip.failed",
        "Nothing changed. That IP isn't banned",
    ),
    ("commands.pardonip.invalid", "Invalid IP address"),
    ("commands.pardonip.success", "Unbanned IP {}"),
    ("commands.stop.stopping", "Stopping the server"),
    (
        "commands.summon.failed.peaceful",
        "Monsters can't be summoned while it is peaceful",
    ),
    (
        "commands.summon.invalidPosition",
        "Cannot summon outside the world",
    ),
    ("commands.summon.success", "Summoned new {}"),
    (
        "commands.teleport.invalidPosition",
        "Cannot teleport outside the world",
    ),
    (
        "commands.teleport.success.entity.multiple",
        "Teleported {} entities to {}",
    ),
    (
        "commands.teleport.success.entity.single",
        "Teleported {} to {}",
    ),
    (
        "commands.teleport.success.location.multiple",
        "Teleported {} entities to {}, {}, {}",
    ),
    (
        "commands.teleport.success.location.single",
        "Teleported {} to {}, {}, {}",
    ),
    (
        "commands.time.no_time_marker_found",
        "Clock {1} has no time called {0}",
    ),
    ("commands.time.query.absolute", "The time of {} is {} ticks"),
    ("commands.time.query.gametime", "The world is {} ticks old"),
    ("commands.time.query.timeline", "{} is at {} ticks"),
    (
        "commands.time.set.absolute",
        "Set the time of {} to {} ticks",
    ),
    (
        "commands.time.set.already_at_time",
        "The time of {} is {} ticks already",
    ),
    (
        "commands.time.set.already_at_time_marker",
        "It is {1} in {0} already",
    ),
    ("commands.time.set.time_marker", "Set the time of {} to {}"),
    ("commands.weather.set.clear", "Set the weather to clear"),
    ("commands.weather.set.rain", "Set the weather to rain"),
    (
        "commands.weather.set.thunder",
        "Set the weather to rain and thunder",
    ),
    (
        "commands.whitelist.add.failed",
        "The player is on the whitelist already",
    ),
    (
        "commands.whitelist.add.success",
        "Added {} to the whitelist",
    ),
    (
        "commands.whitelist.alreadyOff",
        "Whitelist is already turned off",
    ),
    (
        "commands.whitelist.alreadyOn",
        "Whitelist is already turned on",
    ),
    ("commands.whitelist.disabled", "Whitelist is now turned off"),
    ("commands.whitelist.enabled", "Whitelist is now turned on"),
    (
        "commands.whitelist.list",
        "There are {} whitelisted player(s): {}",
    ),
    (
        "commands.whitelist.none",
        "There are no whitelisted players",
    ),
    ("commands.whitelist.reloaded", "Reloaded the whitelist"),
    (
        "commands.whitelist.remove.failed",
        "The player is not on the whitelist",
    ),
    (
        "commands.whitelist.remove.success",
        "Removed {} from the whitelist",
    ),
    ("entity.not_summonable", "{} can't be summoned"),
    ("gameMode.changed", "Your game mode is now {}"),
    (
        "multiplayer.disconnect.banned.reason.default",
        "Banned by an operator.",
    ),
    ("multiplayer.disconnect.kicked", "Kicked by an operator"),
    ("parsing.bool.expected", "true or false is missing"),
    (
        "parsing.bool.invalid",
        "Only true or false fits here, not '{}'",
    ),
    ("parsing.double.expected", "A number is missing"),
    ("parsing.double.invalid", "'{}' is no number"),
    ("parsing.float.expected", "A number is missing"),
    ("parsing.float.invalid", "'{}' is no number"),
    ("parsing.int.expected", "A whole number is missing"),
    ("parsing.int.invalid", "'{}' is no whole number"),
    ("parsing.quote.escape", "'{}' needs no \\ here"),
    ("parsing.quote.expected.end", "The closing quote is missing"),
    (
        "permissions.requires.player",
        "Only a player can run this here",
    ),
];

/// The sentence of `key` with `gaps` in it.
pub(super) fn sentence(key: &str, gaps: &[String]) -> String {
    let found = SENTENCES.binary_search_by_key(&key, |(key, _)| key);
    let Ok(found) = found else {
        // Names such as `block.minecraft.stone`.
        let name = key.rsplit('.').next().unwrap_or(key);
        return name.replace('_', " ");
    };
    let mut words = SENTENCES[found].1.to_owned();
    for (number, gap) in gaps.iter().enumerate() {
        let numbered = format!("{{{number}}}");
        if words.contains(&numbered) {
            words = words.replacen(&numbered, gap, 1);
        } else {
            words = words.replacen(GAP, gap, 1);
        }
    }
    words
}
