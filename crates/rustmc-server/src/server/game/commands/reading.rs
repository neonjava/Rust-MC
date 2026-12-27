//! Reading a line of a command along the tree that clients have.
//!
//! Why: a line that the client accepts has to be accepted here, and a mistake is told with its
//! place, as the official server does.
//! Done: every argument that `command_tree` has.
//! TODO: mobs that `@e` and `@n` choose, and components of items.
//!
//! How a mistake is chosen: words go before arguments. If all that could stand somewhere fail,
//! the reason is told if only one was tried; else the line is wrong from there on.
//!
//! Sources: 565 lines typed on the official 26.3 server (docs/provenance/commands.md).

use super::super::command_tree::{Node, Parser};
use super::super::texts::{Mistake, text};
use crate::commands::{Choice, Coordinate, Coordinates3, TICKS_PER_DAY, TargetSelector};
use crate::server::join::GameMode;
use crate::storage::nbt::Tag;

mod choosing;

const LONGEST_NAME: usize = 16;
const TICKS_PER_SECOND: f32 = 20.0;
/// What an ID without a namespace belongs to.
const NAMESPACE: &str = "minecraft:";

/// Whether an entry stands in a registry: its registry and its ID.
pub type Known<'a> = &'a dyn Fn(&str, &str) -> bool;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Part {
    /// One of the words that the tree has.
    Word(&'static str),
    Number(i32),
    Real(f64),
    Switch(bool),
    Who(TargetSelector),
    Place(Coordinates3),
    Angles(Coordinate, Coordinate),
    /// Text up to the end or, for addresses, up to a space.
    Words(String),
    /// With its namespace.
    Id(String),
    Ticks(i32),
    Mode(GameMode),
    Eyes(bool),
}

/// A line and how far it is read, in characters.
#[derive(Debug, Clone, Copy)]
struct Reader<'a> {
    line: &'a [char],
    at: usize,
}

impl Reader<'_> {
    fn next(&self) -> Option<char> {
        self.line.get(self.at).copied()
    }

    fn left(&self) -> usize {
        self.line.len() - self.at
    }

    /// Reads on while `fits`.
    fn take(&mut self, fits: impl Fn(char) -> bool) -> String {
        let rest = &self.line[self.at..];
        let taken: String = rest.iter().take_while(|&&c| fits(c)).collect();
        self.at += taken.chars().count();
        taken
    }

    fn mistake(&self, key: &str, with: Vec<Tag>) -> Mistake {
        Mistake::new(key, with).at(self.at)
    }

    /// A word of plain characters.
    fn word(&mut self) -> String {
        self.take(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'))
    }

    /// Text in quotes, or a word.
    fn string(&mut self) -> Result<String, Mistake> {
        let Some(quote @ ('"' | '\'')) = self.next() else {
            return Ok(self.word());
        };
        self.at += 1;
        let mut found = String::new();
        while let Some(c) = self.next() {
            self.at += 1;
            match c {
                '\\' => {
                    let Some(escaped) = self.next().filter(|&c| c == quote || c == '\\') else {
                        let shown = self.next().map(String::from).unwrap_or_default();
                        return Err(self.mistake("parsing.quote.escape", vec![text(&shown)]));
                    };
                    found.push(escaped);
                    self.at += 1;
                }
                c if c == quote => return Ok(found),
                c => found.push(c),
            }
        }
        Err(self.mistake("parsing.quote.expected.end", vec![]))
    }

    /// A number of the kind that the keys call `kind`.
    fn number<T: std::str::FromStr>(&mut self, kind: &str) -> Result<T, Mistake> {
        let start = *self;
        let digits = self.take(|c| c.is_ascii_digit() || matches!(c, '.' | '-'));
        if digits.is_empty() {
            return Err(start.mistake(&format!("parsing.{kind}.expected"), vec![]));
        }
        digits
            .parse()
            .map_err(|_| start.mistake(&format!("parsing.{kind}.invalid"), vec![text(&digits)]))
    }

    /// An ID with its namespace.
    fn id(&mut self) -> Result<String, Mistake> {
        let start = *self;
        let id = self.take(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.' | '/' | ':')
        });
        match id.split_once(':') {
            None => Ok(format!("{NAMESPACE}{id}")),
            Some(("", path)) if !path.contains(':') => Ok(format!("{NAMESPACE}{path}")),
            Some((space, path)) if !path.contains(':') && !space.contains('/') => Ok(id),
            Some(_) => Err(start.mistake("argument.id.invalid", vec![])),
        }
    }

    /// `is_centered` puts whole numbers into the middle of the block.
    fn coordinate(&mut self, is_centered: bool) -> Result<Coordinate, Mistake> {
        let mark = match self.next() {
            None => return Err(self.mistake("argument.pos.missing.double", vec![])),
            Some(mark @ ('~' | '^')) => {
                self.at += 1;
                Some(mark)
            }
            Some(_) => None,
        };
        let start = self.at;
        let number: f64 = if mark.is_some() && self.next().is_none_or(|c| c == ' ') {
            0.0
        } else {
            self.number("double")?
        };
        let is_whole = !self.line[start..self.at].contains(&'.');
        Ok(match mark {
            Some('~') => Coordinate::Relative(number),
            Some(_) => Coordinate::Local(number),
            None if is_centered && is_whole => Coordinate::Absolute(number + 0.5),
            None => Coordinate::Absolute(number),
        })
    }

    /// Goes over the space between the numbers of one argument.
    fn space(&mut self, start: Self, key: &str) -> Result<(), Mistake> {
        if self.next() != Some(' ') {
            return Err(start.mistake(key, vec![]));
        }
        self.at += 1;
        Ok(())
    }

    fn place(&mut self) -> Result<Coordinates3, Mistake> {
        const UNFINISHED: &str = "argument.pos3d.incomplete";
        let start = *self;
        let x = self.coordinate(true)?;
        self.space(start, UNFINISHED)?;
        let mixed = |reader: &Self| {
            let is_local = reader.next() == Some('^');
            (is_local != x.is_local()).then(|| reader.mistake("argument.pos.mixed", vec![]))
        };
        if let Some(mistake) = mixed(self) {
            return Err(mistake);
        }
        let y = self.coordinate(false)?;
        self.space(start, UNFINISHED)?;
        if let Some(mistake) = mixed(self) {
            return Err(mistake);
        }
        let z = self.coordinate(true)?;
        Ok(Coordinates3 { x, y, z })
    }

    fn ticks(&mut self, least: i32) -> Result<i32, Mistake> {
        let number: f32 = self.number("float")?;
        let unit = match self.word().as_str() {
            "d" => TICKS_PER_DAY as f32,
            "s" => TICKS_PER_SECOND,
            "t" | "" => 1.0,
            _ => return Err(self.mistake("argument.time.invalid_unit", vec![])),
        };
        // Too much for 32 bits is as much as they hold.
        let ticks = (number * unit).round() as i32;
        if ticks < least {
            let with = vec![Tag::Int(least), Tag::Int(ticks)];
            return Err(self.mistake("argument.time.tick_count_too_low", with));
        }
        Ok(ticks)
    }

    /// Players and, for an `entity`, mobs: one of them or any number.
    fn who(
        &mut self,
        is_one: bool,
        entity: bool,
        known: Known<'_>,
    ) -> Result<TargetSelector, Mistake> {
        let start = *self;
        let everything = Self { at: 0, ..start };
        if self.next() != Some('@') {
            let name = self.string()?;
            if name.is_empty() || name.chars().count() > LONGEST_NAME {
                return Err(start.mistake("argument.entity.invalid", vec![]));
            }
            return Ok(TargetSelector::Named(name));
        }
        self.at += 1;
        let Some(kind) = self.next() else {
            return Err(self.mistake("argument.entity.selector.missing", vec![]));
        };
        let selector = match kind {
            'a' => TargetSelector::AllPlayers,
            'p' => TargetSelector::NearestPlayer,
            'r' => TargetSelector::RandomPlayer,
            's' => TargetSelector::Self_,
            'e' | 'n' => TargetSelector::Chosen(Box::new(Choice::of(kind))),
            other => {
                let shown = vec![text(&format!("@{other}"))];
                return Err(self.mistake("argument.entity.selector.unknown", shown));
            }
        };
        self.at += 1;
        let mut only_players = !matches!(kind, 'e' | 'n');
        let mut limit = Choice::of(kind).limit;
        let mut chosen = selector;
        if self.next() == Some('[') {
            let read = self.choice(kind, known)?;
            only_players = read.only_players;
            limit = read.choice.limit;
            chosen = TargetSelector::Chosen(Box::new(read.choice));
        }
        if is_one && limit > 1 {
            return Err(everything.mistake("argument.entity.toomany", vec![]));
        }
        if !only_players && !entity {
            return Err(everything.mistake("argument.player.entities", vec![]));
        }
        if !only_players {
            return Err(Mistake::from("RustMC cannot choose mobs with @e and @n yet").at(start.at));
        }
        Ok(chosen)
    }

    fn read(&mut self, parser: Parser, known: Known<'_>) -> Result<Part, Mistake> {
        let start = *self;
        Ok(match parser {
            Parser::Integer { min, max } => {
                let number: i32 = self.number("int")?;
                let limit = if number < min {
                    Some(("low", min))
                } else {
                    (number > max).then_some(("big", max))
                };
                if let Some((side, limit)) = limit {
                    let with = vec![Tag::Int(limit), Tag::Int(number)];
                    return Err(start.mistake(&format!("argument.integer.{side}"), with));
                }
                Part::Number(number)
            }
            Parser::Double => Part::Real(self.number("double")?),
            Parser::Bool => match self.string()?.as_str() {
                "true" => Part::Switch(true),
                "false" => Part::Switch(false),
                "" => return Err(start.mistake("parsing.bool.expected", vec![])),
                other => return Err(start.mistake("parsing.bool.invalid", vec![text(other)])),
            },
            // The official server takes no colons here, but then nobody could
            // ban an IPv6 address.
            Parser::Word => Part::Words(self.take(|c| c != ' ')),
            Parser::Message | Parser::Greedy => Part::Words(self.take(|_| true)),
            Parser::Players => Part::Who(self.who(false, false, known)?),
            Parser::Entities => Part::Who(self.who(false, true, known)?),
            Parser::OneEntity => Part::Who(self.who(true, true, known)?),
            Parser::Profile if self.next() == Some('@') => {
                Part::Who(self.who(false, false, known)?)
            }
            Parser::Profile => Part::Who(TargetSelector::Named(self.take(|c| c != ' '))),
            Parser::Location => Part::Place(self.place()?),
            Parser::Rotation => {
                let yaw = self.angle()?;
                self.space(start, "argument.rotation.incomplete")?;
                Part::Angles(yaw, self.angle()?)
            }
            Parser::Anchor => match self.word().as_str() {
                "eyes" => Part::Eyes(true),
                "feet" => Part::Eyes(false),
                other => return Err(start.mistake("argument.anchor.invalid", vec![text(other)])),
            },
            Parser::Item => {
                let id = self.id()?;
                if !known("minecraft:item", &id) {
                    return Err(start.mistake("argument.item.id.invalid", vec![text(&id)]));
                }
                if self.next() == Some('[') {
                    let missing = "RustMC does not know components of items here yet";
                    return Err(Mistake::from(missing).at(self.at));
                }
                Part::Id(id)
            }
            Parser::GameMode => {
                let name = self.word();
                let mode = match name.as_str() {
                    "survival" => GameMode::Survival,
                    "creative" => GameMode::Creative,
                    "adventure" => GameMode::Adventure,
                    "spectator" => GameMode::Spectator,
                    _ => return Err(self.mistake("argument.gamemode.invalid", vec![text(&name)])),
                };
                Part::Mode(mode)
            }
            Parser::Time(least) => Part::Ticks(self.ticks(least)?),
            Parser::Id => Part::Id(self.id()?),
            Parser::Entry(registry) => {
                let id = self.id()?;
                if !known(registry, &id) {
                    let with = vec![text(&id), text(registry)];
                    return Err(self.mistake("argument.resource.not_found", with));
                }
                Part::Id(id)
            }
        })
    }

    fn angle(&mut self) -> Result<Coordinate, Mistake> {
        let start = *self;
        match self.coordinate(false)? {
            Coordinate::Local(_) => Err(start.mistake("argument.pos.mixed", vec![])),
            // The client gets it with 32 bits.
            Coordinate::Absolute(degrees) | Coordinate::Relative(degrees)
                if !(degrees as f32).is_finite() =>
            {
                Err(start.mistake("argument.rotation.incomplete", vec![]))
            }
            angle => Ok(angle),
        }
    }
}

/// How far a line leads into the tree.
struct Way {
    parts: Vec<Part>,
    /// Where reading ended.
    at: usize,
    /// Whether the command may end after the last part.
    runs: bool,
    mistakes: Vec<Mistake>,
}

fn walk(next: &[&Node], here: Way, line: &[char], known: Known<'_>) -> Way {
    let from = Reader { line, at: here.at };
    let word: String = { from }.take(|c| c != ' ');
    let is_word = |node: &&&Node| node.parser.is_none() && node.name == word;
    let tried: Vec<&Node> = match next.iter().find(is_word) {
        Some(found) => vec![*found],
        None => next
            .iter()
            .copied()
            .filter(|n| n.parser.is_some())
            .collect(),
    };
    let mut mistakes = Vec::new();
    let mut ways: Vec<Way> = Vec::new();
    for node in tried {
        let mut reader = from;
        let part = match node.parser {
            None => {
                reader.at += word.chars().count();
                Ok(Part::Word(node.name))
            }
            Some(parser) => reader.read(parser, known),
        };
        let part = match (part, reader.next()) {
            (Ok(part), None | Some(' ')) => part,
            (Ok(_), Some(_)) => {
                mistakes.push(reader.mistake("command.expected.separator", vec![]));
                continue;
            }
            (Err(mistake), _) => {
                mistakes.push(mistake);
                continue;
            }
        };
        let mut way = Way {
            parts: here.parts.iter().cloned().chain([part]).collect(),
            at: reader.at,
            runs: node.runs,
            mistakes: Vec::new(),
        };
        // A space at the very end leads nowhere.
        if reader.left() > 1 {
            way.at += 1;
            let next: Vec<&Node> = node.next.iter().collect();
            way = walk(&next, way, line, known);
        }
        ways.push(way);
    }
    let best = |way: &Way| (way.at < line.len(), !way.mistakes.is_empty());
    ways.into_iter()
        .min_by_key(best)
        .unwrap_or(Way { mistakes, ..here })
}

/// The parts of `line` along `commands`.
pub(super) fn read(line: &str, commands: &[&Node], known: Known<'_>) -> Result<Vec<Part>, Mistake> {
    let line: Vec<char> = line.chars().collect();
    let start = Way {
        parts: Vec::new(),
        at: 0,
        runs: false,
        mistakes: Vec::new(),
    };
    let Way {
        parts,
        at,
        runs,
        mut mistakes,
    } = walk(commands, start, &line, known);
    if at == line.len() && runs {
        return Ok(parts);
    }
    if at < line.len() && mistakes.len() == 1 {
        return Err(mistakes.remove(0));
    }
    let what = if at == line.len() || parts.is_empty() {
        "command.unknown.command"
    } else {
        "command.unknown.argument"
    };
    Err(Mistake::new(what, vec![]).at(at))
}
