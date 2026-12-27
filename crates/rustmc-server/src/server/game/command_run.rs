//! Carrying out parsed commands against the world and the players.
//!
//! Why: every command's effect goes through the same game-loop paths as
//! play (teleports, inventory, the clock), so clients stay in step.
//! Done: the commands listed in `commands`, with the answers of the official
//! server; selectors `@a`, `@s`, `@p`, `@r` with their arguments, and player names.
//! TODO: pausing the clock, its rate, and the items of `/give` flying to the player.
//!
//! Sources: docs/provenance/commands.md; minecraft.wiki `Commands/<name>`;
//! `Java Edition protocol/Packets` (Game Event 3 "Change game mode",
//! Set Container Slot, Synchronize Player Position, Set Time).

use std::sync::Arc;

use super::Game;
use super::attributes::Attribute;
use super::chat::Sender;
use super::commands::{
    BanKind, COMMANDS, Command, Destination, TimeAction, TimeQuery, WhitelistAction,
};
use super::dying::player_name;
use super::effects::EffectKind;
use super::game_rules::GameRule;
use super::hunger::Difficulty;
use super::movement::in_world;
use super::texts::{Mistake, item_name, listed, text, translated};
use crate::commands::TICKS_PER_DAY;
use crate::commands::TargetSelector::{self, Named};
use crate::commands::{Candidate, Choice, Order, distance};
use crate::item::ItemStack;
use crate::java_packets::play::clientbound;
use crate::net::crypto::random_bytes;
use crate::net::framing::Packet;
use crate::net::identity::{offline_uuid, uuid_text};
use crate::server::access::Terms;
use crate::server::access::ip_bans::{ip_text, parse_ip};
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::join::{DayClock, GameMode, abilities, ability, set_time};
use crate::server::launch::properties;
use crate::server::log;
use crate::server::world::view::chunk_of;
use crate::storage::nbt::Tag;

/// Game Event 3: the player's game mode changed.
pub const GAME_EVENT_CHANGE_GAME_MODE: u8 = 3;
/// The clock that `/time` changes.
const CLOCK: &str = "minecraft:overworld";
/// The times that have a name, in ticks from the start of a day.
const MARKERS: [(&str, u64); 6] = [
    ("minecraft:wake_up_from_sleep", 0),
    ("minecraft:day", 1_000),
    ("minecraft:noon", 6_000),
    ("minecraft:night", 13_000),
    ("minecraft:midnight", 18_000),
    ("minecraft:roll_village_siege", 18_000),
];
/// What repeats along the clock, and after how many ticks.
const TIMELINES: [(&str, u64); 4] = [
    ("minecraft:day", TICKS_PER_DAY),
    ("minecraft:villager_schedule", TICKS_PER_DAY),
    ("minecraft:moon", 8 * TICKS_PER_DAY),
    ("minecraft:early_game", u64::MAX),
];
/// Stacks that `/give` gives at once.
const MOST_STACKS: u32 = 100;

/// Whoever sent the command has been told what it did, or is told what is wrong.
type Outcome = Result<(), Mistake>;

mod effects;
mod teleport;
#[cfg(test)]
mod tests;

/// The one kind that nobody can summon.
const PLAYER: &str = "minecraft:player";
/// Where mobs from `/summon` look: south, unless told otherwise.
const SUMMONED_YAW: f32 = 0.0;

impl Game {
    /// Runs one parsed command, which answers by itself unless something is wrong.
    pub(super) fn execute(&mut self, sender: Sender, command: Command) -> Outcome {
        match command {
            Command::Help(name) => return self.help(sender, name.as_deref()),
            Command::Version => self.show_version(sender),
            Command::List { uuids } => self.list(sender, uuids),
            Command::Say(text) => self.say(sender, &text),
            Command::GameMode { mode, target } => {
                let target = target.unwrap_or(TargetSelector::Self_);
                for id in self.resolve_targets(sender, &target)? {
                    self.change_game_mode(sender, id, mode);
                }
            }
            Command::Teleport {
                targets,
                destination,
            } => return self.teleport_command(sender, targets, &destination),
            Command::Give {
                targets,
                item,
                count,
            } => return self.give(sender, &targets, &item, count),
            Command::Time(action) => return self.time(sender, action),
            Command::Weather(kind, ticks) => {
                self.set_weather(kind, ticks);
                let key = format!("commands.weather.set.{}", kind.name());
                self.done(sender, translated(&key, vec![]));
            }
            Command::GameRule(rule, value) => return self.game_rule(sender, rule, value),
            Command::Difficulty(None) => {
                let name = difficulty_name(self.difficulty);
                self.answer(sender, &translated("commands.difficulty.query", vec![name]));
            }
            Command::Difficulty(Some(difficulty)) => {
                let name = vec![difficulty_name(difficulty)];
                if self.difficulty == difficulty {
                    return Err(Mistake::new("commands.difficulty.failure", name));
                }
                self.set_difficulty(difficulty);
                self.done(sender, translated("commands.difficulty.success", name));
            }
            Command::Summon { entity, position } => {
                self.summon(sender, &entity, position.as_ref())?;
                let name = translated(&format!("entity.{}", entity.replace(':', ".")), vec![]);
                self.done(sender, translated("commands.summon.success", vec![name]));
            }
            Command::Effect(action) => return self.effect_command(sender, action),
            Command::Attribute {
                target,
                attribute,
                action,
            } => return self.attribute_command(sender, &target, attribute, action),
            Command::Kick { target, reason } => {
                for id in self.resolve_targets(sender, &target)? {
                    self.kick(sender, id, reason.as_deref());
                }
            }
            Command::Ban { player, reason } => {
                return self.each(sender, &player, "commands.ban.failed", |game, name| {
                    game.ban(sender, name, reason.clone())
                });
            }
            Command::Pardon(player) => {
                return self.each(sender, &player, "commands.pardon.failed", |game, name| {
                    game.pardon(sender, name)
                });
            }
            Command::BanIp { target, reason } => return self.ban_ip(sender, &target, reason),
            Command::PardonIp(address) => return self.pardon_ip(sender, &address),
            Command::BanList(kind) => self.banlist(sender, kind),
            Command::Whitelist(action) => return self.whitelist(sender, action),
            Command::Op(player) => {
                return self.each(sender, &player, "commands.op.failed", |game, name| {
                    game.op(sender, name, true)
                });
            }
            Command::Deop(player) => {
                return self.each(sender, &player, "commands.deop.failed", |game, name| {
                    game.op(sender, name, false)
                });
            }
            Command::Stop => {
                self.done(sender, translated("commands.stop.stopping", vec![]));
                self.stop_requested = true;
            }
        }
        Ok(())
    }

    /// Runs `change` for each player that `who` names, and fails with `nothing` if none of them
    /// had to be changed.
    fn each(
        &mut self,
        sender: Sender,
        who: &TargetSelector,
        nothing: &str,
        mut change: impl FnMut(&mut Self, &str) -> Result<bool, Mistake>,
    ) -> Outcome {
        let names = match who {
            TargetSelector::Named(name) => vec![name.clone()],
            _ => {
                let found = self.resolve_targets(sender, who)?;
                let found = found.into_iter();
                found.map(|id| self.name_of(Sender::Player(id))).collect()
            }
        };
        let mut changed = false;
        for name in names {
            changed |= change(self, &name)?;
        }
        if changed {
            Ok(())
        } else {
            Err(Mistake::new(nothing, vec![]))
        }
    }

    fn help(&self, sender: Sender, name: Option<&str>) -> Outcome {
        let level = self.level_of(sender);
        let wanted = name.map(|name| name.split(' ').next().unwrap_or(name));
        let usages: Vec<&str> = COMMANDS
            .iter()
            .filter(|(name, needed, _)| {
                level >= *needed && wanted.is_none_or(|wanted| wanted == *name)
            })
            .map(|(_, _, usage)| *usage)
            .collect();
        if usages.is_empty() {
            return Err(Mistake::new("commands.help.failed", vec![]));
        }
        for usage in usages {
            self.answer(sender, &text(usage));
        }
        Ok(())
    }

    fn list(&self, sender: Sender, uuids: bool) {
        let mut players: Vec<_> = self.players.values().map(|p| &p.profile).collect();
        players.sort_unstable_by_key(|profile| &profile.name);
        let count = players.len() as i32;
        let names = players.into_iter().map(|profile| {
            if uuids {
                let id = text(&uuid_text(&profile.uuid));
                translated("commands.list.nameAndId", vec![text(&profile.name), id])
            } else {
                player_name(&profile.name, &profile.uuid)
            }
        });
        let most = self.config.max_players as i32;
        let with = vec![Tag::Int(count), Tag::Int(most), listed(names)];
        self.answer(sender, &translated("commands.list.players", with));
    }

    /// The name of a player for an answer.
    fn shown(&self, id: ConnectionId) -> Tag {
        self.players.get(&id).map_or_else(
            || text(""),
            |player| player_name(&player.profile.name, &player.profile.uuid),
        )
    }

    /// The sender as a player, for commands without an explicit target.
    fn sender_player(&self, sender: Sender) -> Result<ConnectionId, Mistake> {
        match sender {
            Sender::Player(id) if self.players.contains_key(&id) => Ok(id),
            _ => Err(Mistake::new("permissions.requires.player", vec![])),
        }
    }

    /// The online player called `name`. Offline mode allows names that differ
    /// only in case, so the exact spelling wins and a guess is refused.
    fn named(&self, name: &str) -> Result<Option<ConnectionId>, Mistake> {
        let mut similar = Vec::new();
        for (id, player) in &self.players {
            if player.profile.name == name {
                return Ok(Some(*id));
            }
            if player.profile.name.eq_ignore_ascii_case(name) {
                similar.push(*id);
            }
        }
        match similar.as_slice() {
            [] => Ok(None),
            [only] => Ok(Some(*only)),
            _ => Err(format!("Several players are called {name}; use the exact spelling").into()),
        }
    }

    /// The players a selector names where mobs could stand as well.
    fn resolve_entities(
        &self,
        sender: Sender,
        selector: &TargetSelector,
    ) -> Result<Vec<ConnectionId>, Mistake> {
        if sender == Sender::Console && *selector == TargetSelector::Self_ {
            return Err(Mistake::new("argument.entity.notfound.entity", vec![]));
        }
        if let TargetSelector::Chosen(choice) = selector {
            let found = self.chosen(sender, choice)?;
            let nobody = || Mistake::new("argument.entity.notfound.entity", vec![]);
            return (!found.is_empty()).then_some(found).ok_or_else(nobody);
        }
        self.resolve_targets(sender, selector)
            .map_err(|mistake| match selector {
                Named(name) if matches!(self.named(name), Ok(None)) => {
                    Mistake::new("argument.entity.notfound.entity", vec![])
                }
                _ => mistake,
            })
    }

    /// The players that a selector with arguments chooses.
    fn chosen(&self, sender: Sender, choice: &Choice) -> Result<Vec<ConnectionId>, Mistake> {
        let only = choice
            .is_self
            .then(|| self.sender_player(sender))
            .transpose()?;
        let origin = choice.origin(self.stand_of(sender).0);
        let mut found = Vec::new();
        for (&id, player) in &self.players {
            let candidate = Candidate {
                name: &player.profile.name,
                position: player.position,
                yaw: player.yaw,
                pitch: player.pitch,
                level: player.xp.level,
                mode: player.game_mode,
            };
            if only.is_none_or(|only| only == id) && choice.fits(&candidate, origin) {
                found.push((distance(origin, player.position), id));
            }
        }
        found.sort_unstable_by_key(|(_, id)| *id);
        match choice.order {
            Order::Arbitrary => {}
            Order::Nearest => found.sort_by(|a, b| a.0.total_cmp(&b.0)),
            Order::Furthest => found.sort_by(|a, b| b.0.total_cmp(&a.0)),
            Order::Random => {
                for (drawn, _) in &mut found {
                    let mut bytes = [0; 4];
                    random_bytes(&mut bytes).map_err(|_| "No random source")?;
                    *drawn = f64::from(u32::from_be_bytes(bytes));
                }
                found.sort_by(|a, b| a.0.total_cmp(&b.0));
            }
        }
        found.truncate(choice.limit);
        Ok(found.into_iter().map(|(_, id)| id).collect())
    }

    /// The players a selector names.
    fn resolve_targets(
        &self,
        sender: Sender,
        selector: &TargetSelector,
    ) -> Result<Vec<ConnectionId>, Mistake> {
        let mut by_name: Vec<(&str, ConnectionId)> = self
            .players
            .iter()
            .map(|(id, player)| (player.profile.name.as_str(), *id))
            .collect();
        by_name.sort_unstable();
        let found = match selector {
            TargetSelector::AllPlayers => by_name.iter().map(|(_, id)| *id).collect(),
            TargetSelector::Chosen(choice) => self.chosen(sender, choice)?,
            TargetSelector::Self_ => vec![self.sender_player(sender)?],
            TargetSelector::Named(name) => self.named(name)?.into_iter().collect(),
            TargetSelector::NearestPlayer => {
                let (origin, _) = self.stand_of(sender);
                let away = |player: &super::Player| distance_sq(origin, player.position);
                let nearest = self
                    .players
                    .iter()
                    .min_by(|a, b| away(a.1).total_cmp(&away(b.1)).then(a.0.cmp(b.0)));
                nearest.map(|(id, _)| *id).into_iter().collect()
            }
            TargetSelector::RandomPlayer => {
                let mut bytes = [0u8; 8];
                random_bytes(&mut bytes).map_err(|_| "No random source")?;
                let index = (u64::from_be_bytes(bytes) % by_name.len().max(1) as u64) as usize;
                by_name.get(index).map(|(_, id)| *id).into_iter().collect()
            }
        };
        if found.is_empty() {
            Err(Mistake::new("argument.entity.notfound.player", vec![]))
        } else {
            Ok(found)
        }
    }

    /// Changes the mode of one player and tells them, the sender and the operators.
    fn change_game_mode(&mut self, sender: Sender, id: ConnectionId, mode: GameMode) {
        let Some(player) = self.players.get(&id).filter(|p| p.game_mode != mode) else {
            return;
        };
        let name = player_name(&player.profile.name, &player.profile.uuid);
        self.set_game_mode(id, mode);
        let mode = translated(mode_key(mode), vec![]);
        if sender == Sender::Player(id) {
            self.done(
                sender,
                translated("commands.gamemode.success.self", vec![mode]),
            );
            return;
        }
        if self.game_rules.is_on(GameRule::SendCommandFeedback) {
            self.tell_text(id, &translated("gameMode.changed", vec![mode.clone()]));
        }
        self.done(
            sender,
            translated("commands.gamemode.success.other", vec![name, mode]),
        );
    }

    fn kick(&mut self, sender: Sender, id: ConnectionId, reason: Option<&str>) {
        const NO_REASON: &str = "multiplayer.disconnect.kicked";
        let shown = reason.map_or_else(|| translated(NO_REASON, vec![]), text);
        let with = vec![self.shown(id), shown];
        self.done(sender, translated("commands.kick.success", with));
        match reason {
            Some(reason) => self.remove_player(id, reason),
            None => self.remove_player_translated(id, NO_REASON),
        }
    }

    fn set_game_mode(&mut self, id: ConnectionId, mode: GameMode) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        if player.game_mode != mode {
            player.leave_mode();
        }
        player.game_mode = mode;
        let allowed = mode.ability_flags() & ability::ALLOW_FLYING != 0;
        player.flying = mode == GameMode::Spectator || (allowed && player.flying);
        // The official server sends them before the mode and after it.
        let abilities = Arc::new(abilities(mode, player.flying));
        player.handle.send(Outgoing::Shared(Arc::clone(&abilities)));
        self.announce_game_mode(id);
        let mut event = vec![GAME_EVENT_CHANGE_GAME_MODE];
        event.extend(f32::from(mode as u8).to_be_bytes());
        let event = Packet {
            id: clientbound::GAME_EVENT,
            body: event,
        };
        if let Some(player) = self.players.get(&id) {
            player.handle.send(Outgoing::Packet(event));
            player.handle.send(Outgoing::Shared(abilities));
        }
    }

    fn give(
        &mut self,
        sender: Sender,
        targets: &TargetSelector,
        item: &str,
        count: u32,
    ) -> Outcome {
        let max_stack = self
            .items
            .max_stack(item)
            .ok_or_else(|| Mistake::new("argument.item.id.invalid", vec![text(item)]))?;
        let targets = self.resolve_targets(sender, targets)?;
        let shown = item_name(item, self.items.title(item), self.items.color(item));
        let most = u32::from(max_stack) * MOST_STACKS;
        if count > most {
            let with = vec![Tag::Int(most as i32), shown];
            return Err(Mistake::new("commands.give.failed.toomanyitems", with));
        }
        for &id in &targets {
            self.give_to(id, item, count, max_stack);
        }
        let count = Tag::Int(count as i32);
        self.done(
            sender,
            match targets[..] {
                [one] => {
                    let with = vec![count, shown, self.shown(one)];
                    translated("commands.give.success.single", with)
                }
                _ => {
                    let with = vec![count, shown, Tag::Int(targets.len() as i32)];
                    translated("commands.give.success.multiple", with)
                }
            },
        );
        Ok(())
    }

    /// Puts items into the slots of a player; what does not fit falls to the ground.
    fn give_to(&mut self, id: ConnectionId, item: &str, count: u32, max_stack: u16) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let before = player.slots();
        let mut remaining = count;
        let (mut shown, mut too_many) = (Vec::new(), Vec::new());
        while remaining > 0 {
            let size = remaining.min(u32::from(max_stack)) as u16;
            remaining -= u32::from(size);
            let Ok(stack) = ItemStack::try_new(item, size, max_stack) else {
                break;
            };
            let left = player.inventory.grant_item(stack.clone()).unwrap_or(size);
            // In Creative, what does not fit is gone, as with items from the ground.
            if left > 0 && player.game_mode != GameMode::Creative {
                too_many.extend(ItemStack::try_new(item, left, max_stack));
            } else {
                shown.extend(ItemStack::try_new(item, 1, max_stack));
            }
        }
        player.sync_changed_slots(&before, &self.ids, &self.dynamic_ids);
        for stack in shown {
            self.show_given(id, stack);
        }
        for stack in too_many {
            self.throw(id, stack);
        }
    }

    fn time(&mut self, sender: Sender, action: TimeAction) -> Outcome {
        let clock = || text(CLOCK);
        let as_int = |time: u64| Tag::Int(i32::try_from(time).unwrap_or(i32::MAX));
        let answer = match action {
            TimeAction::Set(time) => {
                if time == self.day_time {
                    let with = vec![clock(), as_int(time)];
                    return Err(Mistake::new("commands.time.set.already_at_time", with));
                }
                self.day_time = time;
                translated("commands.time.set.absolute", vec![clock(), as_int(time)])
            }
            TimeAction::Marker(name) => {
                let found = MARKERS.iter().find(|(marker, _)| *marker == name);
                let Some((_, time)) = found else {
                    let with = vec![text(&name), clock()];
                    return Err(Mistake::new("commands.time.no_time_marker_found", with));
                };
                let with = vec![clock(), text(&name)];
                // The clock never goes back for it.
                let ahead = (time + TICKS_PER_DAY - self.day_time % TICKS_PER_DAY) % TICKS_PER_DAY;
                if ahead == 0 {
                    return Err(Mistake::new(
                        "commands.time.set.already_at_time_marker",
                        with,
                    ));
                }
                self.day_time = self.day_time.saturating_add(ahead);
                translated("commands.time.set.time_marker", with)
            }
            TimeAction::Add(time) => {
                self.day_time = self.day_time.saturating_add_signed(time);
                let with = vec![clock(), as_int(self.day_time)];
                translated("commands.time.set.absolute", with)
            }
            TimeAction::Query(what) => {
                let answer = match what {
                    TimeQuery::Time => {
                        let with = vec![clock(), as_int(self.day_time)];
                        translated("commands.time.query.absolute", with)
                    }
                    TimeQuery::GameTime => {
                        translated("commands.time.query.gametime", vec![as_int(self.tick)])
                    }
                    TimeQuery::Timeline(name) => {
                        let found = TIMELINES.iter().find(|(line, _)| *line == name);
                        let length = found.map_or(u64::MAX, |(_, length)| *length);
                        let with = vec![text(&name), as_int(self.day_time % length)];
                        translated("commands.time.query.timeline", with)
                    }
                };
                self.answer(sender, &answer);
                return Ok(());
            }
        };
        self.tell_time();
        self.done(sender, answer);
        Ok(())
    }

    pub(super) fn day_clock(&self) -> DayClock {
        DayClock {
            time: self.day_time,
            runs: self.game_rules.is_on(GameRule::AdvanceTime),
        }
    }

    /// Tells everybody what the clock says now and whether it runs.
    pub(super) fn tell_time(&self) {
        if let Ok(packet) = set_time(self.tick, self.day_clock(), &self.manifest) {
            self.broadcast(packet);
        }
    }

    fn summon(
        &mut self,
        sender: Sender,
        entity: &str,
        coords: Option<&crate::commands::Coordinates3>,
    ) -> Outcome {
        let pos = match (coords, sender) {
            (Some(place), _) => self.place(sender, place)?,
            (None, Sender::Player(id)) => self.players.get(&id).map_or(self.spawn, |p| p.position),
            (None, Sender::Console) => self.spawn,
        };
        if !in_world(pos) {
            return Err(Mistake::new("commands.summon.invalidPosition", vec![]));
        }
        if let Some(kind) = super::animals::AnimalKind::parse(entity) {
            let id = self
                .spawn_animal(kind, pos, false, None)
                .ok_or_else(|| format!("{} entity type is not registered", kind.display_name()))?;
            if let Some(animal) = self.animals.get_mut(&id) {
                animal.yaw = SUMMONED_YAW;
                animal.mind.look = super::mobs::Look::along(SUMMONED_YAW);
            }
            self.has_summoned(id);
            return Ok(());
        }
        if let Some(kind) = super::monsters::MonsterKind::parse(entity) {
            if self.difficulty == super::combat::Difficulty::Peaceful {
                return Err(Mistake::new("commands.summon.failed.peaceful", vec![]));
            }
            self.spawn_monster_facing(kind, pos, SUMMONED_YAW)
                .ok_or_else(|| format!("{} entity type is not registered", kind.display_name()))?;
            return Ok(());
        }
        let bolt = super::lightning::LIGHTNING_BOLT;
        if entity == bolt || bolt.strip_prefix("minecraft:") == Some(entity) {
            return if self.add_bolt(pos) {
                Ok(())
            } else {
                Err("Lightning Bolt entity type is not registered".into())
            };
        }
        if entity == PLAYER {
            return Err(Mistake::new("entity.not_summonable", vec![text(entity)]));
        }
        Err(format!("RustMC does not have {entity} yet").into())
    }

    /// Whether this changed anything.
    fn op(&mut self, sender: Sender, name: &str, grant: bool) -> Result<bool, Mistake> {
        let stored = (!grant).then(|| self.ops.uuid_of(name)).flatten();
        let (id, uuid, name) = self.resolve_profile(name, stored)?;
        let changed = if grant {
            self.ops.grant(uuid, &name)
        } else {
            self.ops.revoke(&uuid)
        }
        .map_err(|error| format!("Could not save the operator list: {error}"))?;
        if !changed {
            return Ok(false);
        }
        self.access.write(|access| access.sync_op(uuid, grant));
        if let Some(id) = id {
            self.send_permission_level(id);
        }
        let key = if grant {
            "commands.op.success"
        } else {
            "commands.deop.success"
        };
        self.done(sender, translated(key, vec![text(&name)]));
        Ok(true)
    }

    /// The UUID already stored for the player a command takes off a list.
    /// It finds players by the name the list knows, also after a rename.
    fn stored_uuid(&self, command: &Command) -> Option<[u8; 16]> {
        match command {
            Command::Pardon(Named(name)) => self.access.read(|access| access.banned_uuid(name)),
            Command::Whitelist(WhitelistAction::Remove(Named(name))) => {
                self.access.read(|access| access.whitelisted_uuid(name))
            }
            Command::Deop(Named(name)) => self.ops.uuid_of(name),
            _ => None,
        }
    }

    /// The player name in `command` that has to be looked up at Mojang before
    /// it can run. In offline mode the name alone gives the UUID.
    pub(super) fn profile_to_look_up(&self, command: &Command) -> Option<String> {
        let name = match command {
            Command::Ban {
                player: Named(name),
                ..
            }
            | Command::Pardon(Named(name))
            | Command::Whitelist(
                WhitelistAction::Add(Named(name)) | WhitelistAction::Remove(Named(name)),
            )
            | Command::Op(Named(name))
            | Command::Deop(Named(name)) => name,
            _ => return None,
        };
        let known = !self.config.online_mode
            || !matches!(self.named(name), Ok(None))
            || self.stored_uuid(command).is_some()
            || self.profiles.get(name).is_some();
        (!known).then(|| name.clone())
    }

    /// The player `name` refers to: someone online, the `stored` UUID of the
    /// list being changed, in offline mode the offline UUID of the name, or an
    /// account seen or looked up before.
    fn resolve_profile(
        &self,
        name: &str,
        stored: Option<[u8; 16]>,
    ) -> Result<(Option<ConnectionId>, [u8; 16], String), Mistake> {
        let online = self
            .named(name)?
            .and_then(|id| Some((id, self.players.get(&id)?)));
        if let Some((id, player)) = online {
            return Ok((Some(id), player.profile.uuid, player.profile.name.clone()));
        }
        if let Some(uuid) = stored {
            return Ok((None, uuid, name.to_owned()));
        }
        if !self.config.online_mode {
            return Ok((None, offline_uuid(name), name.to_owned()));
        }
        self.profiles
            .get(name)
            .map(|account| (None, account.uuid, account.name.clone()))
            .ok_or_else(|| Mistake::new("argument.player.unknown", vec![]))
    }

    /// The reason of a ban as answers show it.
    fn ban_reason(reason: Option<&str>) -> Tag {
        reason.map_or_else(
            || translated("multiplayer.disconnect.banned.reason.default", vec![]),
            text,
        )
    }

    /// Whether the player was not banned yet.
    fn ban(&mut self, sender: Sender, name: &str, reason: Option<String>) -> Result<bool, Mistake> {
        let (online_id, uuid, resolved_name) = self.resolve_profile(name, None)?;
        let source = self.name_of(sender);
        let shown = Self::ban_reason(reason.as_deref());
        let added = self
            .access
            .ban_add(uuid, &resolved_name, &source, reason)
            .map_err(|error| format!("Could not save the ban list: {error}"))?;
        if !added {
            return Ok(false);
        }
        let with = vec![text(&resolved_name), shown];
        self.done(sender, translated("commands.ban.success", with));
        if let Some(id) = online_id {
            // Vanilla kicks with this key only; the reason shows at the next login.
            self.remove_player_translated(id, "multiplayer.disconnect.banned");
        }
        Ok(true)
    }

    /// Whether the player was banned.
    fn pardon(&mut self, sender: Sender, name: &str) -> Result<bool, Mistake> {
        let stored = self.access.read(|access| access.banned_uuid(name));
        let (_, uuid, _) = self.resolve_profile(name, stored)?;
        let removed = self
            .access
            .ban_remove(uuid)
            .map_err(|error| format!("Could not save the ban list: {error}"))?;
        let Some(name) = removed else {
            return Ok(false);
        };
        self.done(
            sender,
            translated("commands.pardon.success", vec![text(&name)]),
        );
        Ok(true)
    }

    /// Bans an address, or that of a player who is on, and disconnects
    /// everybody who plays from it.
    fn ban_ip(&mut self, sender: Sender, target: &str, reason: Option<String>) -> Outcome {
        let ip = match parse_ip(target) {
            Some(ip) => ip,
            None => self
                .named(target)?
                .and_then(|id| self.players.get(&id))
                .map(|player| player.handle.peer.ip().to_canonical())
                .ok_or_else(|| Mistake::new("commands.banip.invalid", vec![]))?,
        };
        let source = self.name_of(sender);
        let shown = Self::ban_reason(reason.as_deref());
        let added = self
            .access
            .ban_ip(ip, &source, reason)
            .map_err(|error| format!("Could not save the ban list: {error}"))?;
        if !added {
            return Err(Mistake::new("commands.banip.failed", vec![]));
        }
        let with = vec![text(&ip_text(ip)), shown];
        self.done(sender, translated("commands.banip.success", with));
        let affected: Vec<ConnectionId> = self
            .players
            .iter()
            .filter(|(_, player)| player.handle.peer.ip().to_canonical() == ip)
            .map(|(id, _)| *id)
            .collect();
        if !affected.is_empty() {
            let names = affected.iter().map(|id| self.shown(*id));
            let with = vec![Tag::Int(affected.len() as i32), listed(names)];
            self.done(sender, translated("commands.banip.info", with));
        }
        for id in affected {
            self.remove_player_translated(id, "multiplayer.disconnect.ip_banned");
        }
        Ok(())
    }

    fn pardon_ip(&mut self, sender: Sender, address: &str) -> Outcome {
        let ip =
            parse_ip(address).ok_or_else(|| Mistake::new("commands.pardonip.invalid", vec![]))?;
        let lifted = self
            .access
            .pardon_ip(ip)
            .map_err(|error| format!("Could not save the ban list: {error}"))?;
        if !lifted {
            return Err(Mistake::new("commands.pardonip.failed", vec![]));
        }
        let with = vec![text(&ip_text(ip))];
        self.done(sender, translated("commands.pardonip.success", with));
        Ok(())
    }

    fn banlist(&self, sender: Sender, kind: BanKind) {
        let (players, addresses) = self
            .access
            .read(|access| (access.active_bans(), access.active_ip_bans()));
        let players = players.into_iter().map(|ban| (ban.name, ban.terms));
        let addresses = addresses
            .into_iter()
            .map(|ban| (ip_text(ban.ip), ban.terms));
        let bans: Vec<(String, Terms)> = match kind {
            BanKind::All => players.chain(addresses).collect(),
            BanKind::Players => players.collect(),
            BanKind::Addresses => addresses.collect(),
        };
        if bans.is_empty() {
            self.answer(sender, &translated("commands.banlist.none", vec![]));
            return;
        }
        let count = vec![Tag::Int(bans.len() as i32)];
        self.answer(sender, &translated("commands.banlist.list", count));
        for (who, terms) in bans {
            let reason = terms.display_reason();
            let with = vec![text(&who), text(&terms.source), text(reason)];
            self.answer(sender, &translated("commands.banlist.entry", with));
        }
    }

    /// Turns the whitelist on or off and writes `white-list` to
    /// `server.properties`, as the official server does. `None` if it already
    /// was that way; else a warning if the change will not outlast a restart.
    fn set_whitelist(&mut self, enabled: bool) -> Option<String> {
        if !self
            .access
            .write(|access| access.set_whitelist_enabled(enabled))
        {
            return None;
        }
        let Some(path) = &self.config.properties_file else {
            log::event("whitelist_setting_not_saved", &[("whitelist", &enabled)]);
            return Some(format!(
                "This lasts until the server stops. Set `whitelist = {enabled}` in its configuration file to keep it"
            ));
        };
        match properties::set_value(path, "white-list", &enabled.to_string()) {
            Ok(()) => Some(String::new()),
            Err(error) => {
                log::event("properties_save_failed", &[("error", &error)]);
                Some(
                    "This lasts until the server stops: server.properties could not be saved"
                        .to_owned(),
                )
            }
        }
    }

    /// Turns the whitelist on or off for a command.
    fn turn_whitelist(&mut self, sender: Sender, enabled: bool) -> Outcome {
        let (done, already) = if enabled {
            ("commands.whitelist.enabled", "commands.whitelist.alreadyOn")
        } else {
            (
                "commands.whitelist.disabled",
                "commands.whitelist.alreadyOff",
            )
        };
        let warning = self
            .set_whitelist(enabled)
            .ok_or_else(|| Mistake::new(already, vec![]))?;
        self.done(sender, translated(done, vec![]));
        if !warning.is_empty() {
            self.answer(sender, &text(&warning));
        }
        if enabled {
            self.kick_unlisted_if_enforced();
        }
        Ok(())
    }

    fn whitelist(&mut self, sender: Sender, action: WhitelistAction) -> Outcome {
        match action {
            WhitelistAction::On => self.turn_whitelist(sender, true),
            WhitelistAction::Off => self.turn_whitelist(sender, false),
            WhitelistAction::List => {
                let names = self.access.read(|access| access.whitelist_names());
                let answer = if names.is_empty() {
                    translated("commands.whitelist.none", vec![])
                } else {
                    let with = vec![Tag::Int(names.len() as i32), text(&names.join(", "))];
                    translated("commands.whitelist.list", with)
                };
                self.answer(sender, &answer);
                Ok(())
            }
            WhitelistAction::Reload => {
                self.access.whitelist_reload();
                self.done(sender, translated("commands.whitelist.reloaded", vec![]));
                self.kick_unlisted_if_enforced();
                Ok(())
            }
            WhitelistAction::Add(who) => self.each(
                sender,
                &who,
                "commands.whitelist.add.failed",
                |game, name| {
                    let (_, uuid, name) = game.resolve_profile(name, None)?;
                    let added = game
                        .access
                        .whitelist_add(uuid, &name)
                        .map_err(|error| format!("Could not save the whitelist: {error}"))?;
                    if added {
                        let key = "commands.whitelist.add.success";
                        game.done(sender, translated(key, vec![text(&name)]));
                    }
                    Ok(added)
                },
            ),
            WhitelistAction::Remove(who) => {
                let nothing = "commands.whitelist.remove.failed";
                self.each(sender, &who, nothing, |game, name| {
                    let stored = game.access.read(|access| access.whitelisted_uuid(name));
                    let (_, uuid, _) = game.resolve_profile(name, stored)?;
                    let removed = game
                        .access
                        .whitelist_remove(uuid)
                        .map_err(|error| format!("Could not save the whitelist: {error}"))?;
                    let Some(name) = removed else {
                        return Ok(false);
                    };
                    let key = "commands.whitelist.remove.success";
                    game.done(sender, translated(key, vec![text(&name)]));
                    Ok(true)
                })?;
                self.kick_unlisted_if_enforced();
                Ok(())
            }
        }
    }

    fn kick_unlisted_if_enforced(&mut self) {
        let should_kick = self
            .access
            .read(|access| access.whitelist_enabled() && access.enforce_whitelist());
        if !should_kick {
            return;
        }
        let to_kick: Vec<ConnectionId> = self
            .players
            .iter()
            .filter(|(_, p)| {
                !self
                    .access
                    .read(|a| a.is_whitelisted_or_op(&p.profile.uuid))
            })
            .map(|(id, _)| *id)
            .collect();
        for id in to_kick {
            self.remove_player_translated(id, "multiplayer.disconnect.not_whitelisted");
        }
    }
}

/// Whether `/summon` has something to do for this kind.
pub(super) fn is_summonable(id: &str) -> bool {
    super::animals::AnimalKind::parse(id).is_some()
        || super::monsters::MonsterKind::parse(id).is_some()
        || id == super::lightning::LIGHTNING_BOLT
}

/// Whether an entry stands in a registry that commands ask for, besides items and entities.
pub(super) fn is_known(registry: &str, id: &str) -> bool {
    match registry {
        "minecraft:mob_effect" => EffectKind::named(id).is_some(),
        "minecraft:attribute" => Attribute::named(id).is_some(),
        "minecraft:timeline" => TIMELINES.iter().any(|(name, _)| *name == id),
        _ => false,
    }
}

fn distance_sq(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum()
}

fn mode_key(mode: GameMode) -> &'static str {
    match mode {
        GameMode::Survival => "gameMode.survival",
        GameMode::Creative => "gameMode.creative",
        GameMode::Adventure => "gameMode.adventure",
        GameMode::Spectator => "gameMode.spectator",
    }
}

fn difficulty_name(difficulty: Difficulty) -> Tag {
    let name = difficulty.title().to_ascii_lowercase();
    translated(&format!("options.difficulty.{name}"), vec![])
}
