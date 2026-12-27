//! Reading what stands in the brackets of a selector: `@a[distance=..5,limit=1]`.
//!
//! Why: each argument has mistakes of its own, told with their place as the official server
//! does; what the arguments mean is in `commands/choice.rs`.
//! Done: every argument, though those for what RustMC does not have say so.
//! TODO: scores, advancements and NBT.
//!
//! Sources: 200 lines typed on the official 26.3 server (docs/provenance/commands.md).

use super::{Known, Reader};
use crate::commands::{Choice, Order, Span};
use crate::server::game::texts::{Mistake, text};
use crate::server::join::GameMode;

const PLAYER: &str = "minecraft:player";
/// The arguments that may stand any number of times.
const REPEATED: [&str; 3] = ["tag", "nbt", "predicate"];
/// Those that may stand again after a `!`.
const NEGATED: [&str; 4] = ["name", "gamemode", "type", "team"];
/// The others.
const ONCE: [&str; 13] = [
    "distance",
    "level",
    "x",
    "y",
    "z",
    "dx",
    "dy",
    "dz",
    "x_rotation",
    "y_rotation",
    "limit",
    "sort",
    "scores",
];
const ADVANCEMENTS: &str = "advancements";

/// What a selector chooses, and whether it is sure to be a player.
pub(super) struct Chosen {
    pub choice: Choice,
    pub only_players: bool,
}

/// The arguments read so far that rule out others.
#[derive(Default)]
struct Given {
    /// These may not stand again.
    closed: Vec<String>,
    /// Of these only more with a `!` may follow.
    negated: Vec<String>,
}

fn option(name: &str) -> String {
    format!("argument.entity.options.{name}")
}

impl Reader<'_> {
    fn skip_spaces(&mut self) {
        self.take(char::is_whitespace);
    }

    /// Reads from the `[` after `@` and this `letter` on.
    pub(super) fn choice(&mut self, letter: char, known: Known<'_>) -> Result<Chosen, Mistake> {
        let mut chosen = Chosen {
            choice: Choice::of(letter),
            only_players: !matches!(letter, 'e' | 'n'),
        };
        let mut given = Given::default();
        if letter == 's' {
            given.closed.extend(["limit", "sort"].map(String::from));
        }
        self.at += 1;
        self.skip_spaces();
        while self.next().is_some_and(|c| c != ']') {
            let start = *self;
            let key = self.string()?;
            let is_key = |keys: &[&str]| keys.contains(&key.as_str());
            if !(is_key(&REPEATED) || is_key(&NEGATED) || is_key(&ONCE) || key == ADVANCEMENTS) {
                return Err(start.mistake(&option("unknown"), vec![text(&key)]));
            }
            if given.closed.contains(&key) {
                return Err(start.mistake(&option("inapplicable"), vec![text(&key)]));
            }
            self.skip_spaces();
            if self.next() != Some('=') {
                return Err(start.mistake(&option("valueless"), vec![text(&key)]));
            }
            self.at += 1;
            self.skip_spaces();
            let is_wanted = if is_key(&REPEATED) || is_key(&NEGATED) {
                self.is_wanted(&key, &mut given)?
            } else {
                given.closed.push(key.clone());
                true
            };
            self.argument(&key, is_wanted, &mut chosen, known)?;
            self.skip_spaces();
            if self.next() == Some(',') {
                self.at += 1;
                self.skip_spaces();
            } else if self.next() != Some(']') {
                break;
            }
        }
        if self.next() != Some(']') {
            return Err(self.mistake(&option("unterminated"), vec![]));
        }
        self.at += 1;
        Ok(chosen)
    }

    /// Goes over a `!`, which means that the value is not wanted.
    fn is_wanted(&mut self, key: &str, given: &mut Given) -> Result<bool, Mistake> {
        let is_wanted = self.next() != Some('!');
        if !is_wanted {
            self.at += 1;
            self.skip_spaces();
        }
        if REPEATED.contains(&key) {
            return Ok(is_wanted);
        }
        if !is_wanted {
            given.negated.push(key.to_owned());
        } else if given.negated.iter().any(|negated| negated == key) {
            return Err(self.mistake(&option("inapplicable"), vec![text(key)]));
        } else {
            given.closed.push(key.to_owned());
        }
        Ok(is_wanted)
    }

    fn argument(
        &mut self,
        key: &str,
        is_wanted: bool,
        chosen: &mut Chosen,
        known: Known<'_>,
    ) -> Result<(), Mistake> {
        let start = *self;
        let choice = &mut chosen.choice;
        let axis = |name: &str| ["x", "y", "z"].iter().position(|axis| name.ends_with(axis));
        match key {
            "x" | "y" | "z" => choice.from[axis(key).unwrap_or(0)] = Some(self.number("double")?),
            "dx" | "dy" | "dz" => {
                choice.size[axis(key).unwrap_or(0)] = Some(self.number("double")?);
            }
            "distance" => choice.distance = Some(self.span::<f64>("double", Some(key))?),
            "level" => choice.level = Some(self.span::<i32>("int", Some(key))?),
            "x_rotation" => choice.pitch = Some(self.span::<f32>("float", None)?),
            "y_rotation" => choice.yaw = Some(self.span::<f32>("float", None)?),
            "limit" => {
                let limit: i32 = self.number("int")?;
                let limit = usize::try_from(limit).ok().filter(|&limit| limit > 0);
                let too_small = || start.mistake(&option("limit.toosmall"), vec![]);
                choice.limit = limit.ok_or_else(too_small)?;
            }
            "sort" => {
                let name = self.word();
                choice.order = match name.as_str() {
                    "arbitrary" => Order::Arbitrary,
                    "nearest" => Order::Nearest,
                    "furthest" => Order::Furthest,
                    "random" => Order::Random,
                    _ => return Err(start.mistake(&option("sort.irreversible"), vec![text(&name)])),
                };
            }
            "name" => choice.names.push((self.string()?, is_wanted)),
            "gamemode" => {
                let name = self.word();
                let mode = GameMode::from_name(&name)
                    .ok_or_else(|| start.mistake(&option("mode.invalid"), vec![text(&name)]))?;
                choice.modes.push((mode, is_wanted));
            }
            "type" => {
                // No player belongs to a group of kinds.
                let is_group = self.next() == Some('#');
                self.at += usize::from(is_group);
                let id = self.id()?;
                if !is_group && !known("minecraft:entity_type", &id) {
                    return Err(start.mistake(&option("type.invalid"), vec![text(&id)]));
                }
                let is_player = !is_group && id == PLAYER;
                chosen.only_players |= is_player && is_wanted;
                choice.is_nobody |= is_player != is_wanted;
            }
            // Nobody has tags, is in a team or fulfils a predicate. The empty name means that.
            "tag" | "team" => choice.is_nobody |= self.string()?.is_empty() != is_wanted,
            "predicate" => {
                self.id()?;
                choice.is_nobody |= is_wanted;
            }
            _ => self.nothing(key)?,
        }
        Ok(())
    }

    /// Two brackets with nothing in them, which everybody fulfils.
    fn nothing(&mut self, key: &str) -> Result<(), Mistake> {
        let start = *self;
        if self.next() == Some('{') {
            self.at += 1;
            self.skip_spaces();
            if self.next() == Some('}') {
                self.at += 1;
                return Ok(());
            }
        }
        let missing = format!("RustMC does not know what stands in {key} yet");
        Err(Mistake::from(missing.as_str()).at(start.at))
    }

    /// Numbers from one to another: `5`, `5..`, `..5` or `1..5`. Those of the argument
    /// `positive` must not be below 0 and have to go upwards.
    fn span<T: std::str::FromStr + Into<f64>>(
        &mut self,
        kind: &str,
        positive: Option<&str>,
    ) -> Result<Span, Mistake> {
        let start = *self;
        let low = self.end_of_span::<T>(kind, start)?;
        let goes_on = self.line[self.at..].starts_with(&['.', '.']);
        let high = if goes_on {
            self.at += 2;
            self.end_of_span::<T>(kind, start)?
        } else {
            low
        };
        if low.is_none() && high.is_none() {
            return Err(start.mistake("argument.range.empty", vec![]));
        }
        if let Some(name) = positive {
            if low.zip(high).is_some_and(|(low, high)| low > high) {
                return Err(start.mistake("argument.range.swapped", vec![]));
            }
            if low.or(high).is_some_and(|least| least < 0.0) {
                return Err(start.mistake(&option(&format!("{name}.negative")), vec![]));
            }
        }
        Ok(Span { low, high })
    }

    fn end_of_span<T: std::str::FromStr + Into<f64>>(
        &mut self,
        kind: &str,
        start: Self,
    ) -> Result<Option<f64>, Mistake> {
        let from = self.at;
        while let Some(c) = self.next() {
            let is_dots = c == '.' && self.line.get(self.at + 1) == Some(&'.');
            if is_dots || !(c.is_ascii_digit() || matches!(c, '.' | '-')) {
                break;
            }
            self.at += 1;
        }
        let digits: String = self.line[from..self.at].iter().collect();
        if digits.is_empty() {
            return Ok(None);
        }
        let number = digits.parse::<T>();
        let invalid = |_| start.mistake(&format!("parsing.{kind}.invalid"), vec![text(&digits)]);
        Ok(Some(number.map_err(invalid)?.into()))
    }
}
