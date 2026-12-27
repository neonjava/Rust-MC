//! Text that the client puts into words: a key, what stands in it, and colors.
//!
//! Why: players read answers in their own language, and can click names in them.
//! Done: answers and mistakes of commands, names of players and items; in English for the log.
//!
//! Sources: packets of the official 26.3 server (docs/provenance/commands.md);
//! minecraft.wiki `Text component format`.

use crate::storage::nbt::{Tag, compound};

mod english;

/// How much of a line stands before the place of a mistake, in characters.
const SHOWN_BEFORE: usize = 10;
/// Texts in texts that are read for the log, so that no text can be endless.
const DEEPEST: usize = 8;

pub(super) fn text(text: &str) -> Tag {
    Tag::String(text.to_owned())
}

/// The text of `key` in the language of who reads it, with `with` in its gaps.
pub(super) fn translated(key: &str, with: Vec<Tag>) -> Tag {
    if with.is_empty() {
        return compound(&[("translate", text(key))]);
    }
    compound(&[("translate", text(key)), ("with", Tag::List(with))])
}

/// `tag` with one more setting, such as a color.
pub(super) fn with(tag: Tag, name: &str, value: Tag) -> Tag {
    let mut tags = match tag {
        Tag::Compound(tags) => tags,
        plain => [("text".to_owned(), plain)].into(),
    };
    tags.insert(name.to_owned(), value);
    Tag::Compound(tags)
}

/// Texts one after another.
pub(super) fn joined(parts: Vec<Tag>) -> Tag {
    compound(&[("text", text("")), ("extra", Tag::List(parts))])
}

/// Texts with gray commas between them.
pub(super) fn listed(parts: impl IntoIterator<Item = Tag>) -> Tag {
    let mut all = Vec::new();
    for part in parts {
        if !all.is_empty() {
            all.push(with(text(", "), "color", text("gray")));
        }
        all.push(part);
    }
    if all.is_empty() {
        return text("");
    }
    joined(all)
}

/// The one item that has nothing to show.
const AIR: &str = "minecraft:air";

/// `[Stone]` as answers show an item: with what it is under the mouse.
pub(super) fn item_name(id: &str, title: &str, color: &str) -> Tag {
    let hover = [("action", text("show_item")), ("id", text(id))];
    let name = joined(vec![translated(title, vec![])]);
    let name = translated("chat.square_brackets", vec![name]);
    if id == AIR {
        return name;
    }
    let name = with(name, "color", text(color));
    with(name, "hover_event", compound(&hover))
}

/// Why a command did not run.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Mistake {
    text: Tag,
    /// The character of the line that it is about.
    at: Option<usize>,
}

impl Mistake {
    pub(super) fn new(key: &str, with: Vec<Tag>) -> Self {
        Self {
            text: translated(key, with),
            at: None,
        }
    }

    /// A mistake in how the line is written, `at` a character of it.
    pub(super) fn at(self, at: usize) -> Self {
        Self {
            at: Some(at),
            ..self
        }
    }

    /// The messages that tell of it: what is wrong, and where in `line`.
    pub(super) fn told(self, line: &str) -> Vec<Tag> {
        let red = |tag| with(joined(vec![tag]), "color", text("red"));
        let mut told = vec![red(self.text)];
        let Some(at) = self.at else {
            return told;
        };
        let skipped = at.saturating_sub(SHOWN_BEFORE);
        let before: String = line.chars().take(at).skip(skipped).collect();
        let wrong: String = line.chars().skip(at).collect();
        let mut parts = Vec::new();
        if skipped > 0 {
            parts.push(text("..."));
        }
        if !before.is_empty() {
            parts.push(text(&before));
        }
        if !wrong.is_empty() {
            let wrong = with(text(&wrong), "color", text("red"));
            parts.push(with(wrong, "underlined", Tag::Byte(1)));
        }
        let here = translated("command.context.here", vec![]);
        let here = with(here, "color", text("red"));
        parts.push(with(here, "italic", Tag::Byte(1)));
        let click = [
            ("action", text("suggest_command")),
            ("command", text(&format!("/{line}"))),
        ];
        let place = with(joined(parts), "color", text("gray"));
        told.push(red(with(place, "click_event", compound(&click))));
        told
    }
}

/// What only RustMC says has no key, as clients would not know it.
impl From<String> for Mistake {
    fn from(words: String) -> Self {
        Self {
            text: Tag::String(words),
            at: None,
        }
    }
}

impl From<&str> for Mistake {
    fn from(words: &str) -> Self {
        words.to_owned().into()
    }
}

/// The text in English and without colors, for the log.
pub(in crate::server) fn plain(tag: &Tag) -> String {
    let mut out = String::new();
    write_plain(tag, 0, &mut out);
    out
}

fn write_plain(tag: &Tag, depth: usize, out: &mut String) {
    if depth > DEEPEST {
        return;
    }
    match tag {
        Tag::String(words) => out.push_str(words),
        Tag::Int(number) => out.push_str(&number.to_string()),
        Tag::Double(number) => out.push_str(&format!("{number:?}")),
        Tag::List(parts) => parts
            .iter()
            .for_each(|part| write_plain(part, depth + 1, out)),
        Tag::Compound(tags) => {
            if let Some(words) = tags.get("text") {
                write_plain(words, depth + 1, out);
            }
            if let Some(key) = tags.get("translate").and_then(Tag::as_str) {
                let gaps = tags.get("with").and_then(Tag::as_list).unwrap_or_default();
                let gaps = gaps.iter().map(|gap| {
                    let mut words = String::new();
                    write_plain(gap, depth + 1, &mut words);
                    words
                });
                out.push_str(&english::sentence(key, &gaps.collect::<Vec<_>>()));
            }
            if let Some(more) = tags.get("extra") {
                write_plain(more, depth + 1, out);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
