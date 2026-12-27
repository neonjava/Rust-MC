//! Maps, fireworks and signed books in the save format.
//!
//! Why: these come out of the crafting grid with data of their own, and a rocket without its
//! stars or a book without its pages is lost for its owner.
//! Done: explosions of stars and rockets, the flight of rockets, and books with their title,
//! author, generation and pages. What has its usual value is left out, as the official server
//! does.
//! TODO: pages with colors or clicks, which [`TextComponent`] cannot hold; such a book is kept
//! unread. Books that are still being written.
//!
//! Sources: what the official 26.3 server stores for items that were given with these
//! components, and for a book that a player signed (docs/provenance/saved-files.md).

use super::{Unread, natural, read_text, string, text_tag};
use crate::item::{
    FireworkExplosion, FireworkShape, Fireworks, MAX_BOOK_GENERATION, WrittenBookContent,
    WrittenBookPage,
};
use crate::storage::nbt::{Tag, compound};

/// A compound of the values that are not the usual ones.
fn set_only<const N: usize>(values: [(&str, Option<Tag>); N]) -> Tag {
    let values = values.into_iter();
    let set = values.filter_map(|(name, tag)| tag.map(|tag| (name.to_owned(), tag)));
    Tag::Compound(set.collect())
}

fn flag(is_set: bool) -> Option<Tag> {
    is_set.then_some(Tag::Byte(1))
}

fn list(tags: Vec<Tag>) -> Option<Tag> {
    (!tags.is_empty()).then_some(Tag::List(tags))
}

/// Checks that a compound has no values besides `names`, since others would be lost.
fn holds_only(tag: &Tag, names: &[&str]) -> Result<(), Unread> {
    match tag {
        Tag::Compound(tags) if tags.keys().all(|name| names.contains(&name.as_str())) => Ok(()),
        _ => Err(Unread),
    }
}

fn read_flag(tag: Option<&Tag>) -> Result<bool, Unread> {
    match tag.map(Tag::as_i32) {
        None => Ok(false),
        Some(Some(value)) => Ok(value != 0),
        Some(None) => Err(Unread),
    }
}

fn colors_tag(colors: &[i32]) -> Option<Tag> {
    list(colors.iter().copied().map(Tag::Int).collect())
}

fn read_colors(tag: Option<&Tag>) -> Result<Vec<i32>, Unread> {
    match tag {
        None => Ok(Vec::new()),
        Some(Tag::IntArray(colors)) => Ok(colors.clone()),
        Some(Tag::List(colors)) => colors
            .iter()
            .map(|color| color.as_i32().ok_or(Unread))
            .collect(),
        Some(_) => Err(Unread),
    }
}

pub(super) fn explosion_tag(explosion: &FireworkExplosion) -> Tag {
    set_only([
        ("shape", Some(string(explosion.shape.name()))),
        ("colors", colors_tag(&explosion.colors)),
        ("fade_colors", colors_tag(&explosion.fade_colors)),
        ("has_trail", flag(explosion.has_trail)),
        ("has_twinkle", flag(explosion.has_twinkle)),
    ])
}

pub(super) fn read_explosion(tag: &Tag) -> Result<FireworkExplosion, Unread> {
    holds_only(
        tag,
        &["shape", "colors", "fade_colors", "has_trail", "has_twinkle"],
    )?;
    let shape = tag.get("shape").and_then(Tag::as_str).ok_or(Unread)?;
    Ok(FireworkExplosion {
        shape: FireworkShape::from_name(shape).ok_or(Unread)?,
        colors: read_colors(tag.get("colors"))?,
        fade_colors: read_colors(tag.get("fade_colors"))?,
        has_trail: read_flag(tag.get("has_trail"))?,
        has_twinkle: read_flag(tag.get("has_twinkle"))?,
    })
}

pub(super) fn fireworks_tag(fireworks: &Fireworks) -> Tag {
    // A byte with a sign holds the whole range up to 255.
    let flight = fireworks.flight_duration;
    let flight = (flight != 0).then(|| Tag::Byte(flight.cast_signed()));
    let explosions = fireworks.explosions.iter().map(explosion_tag).collect();
    set_only([
        ("flight_duration", flight),
        ("explosions", list(explosions)),
    ])
}

pub(super) fn read_fireworks(tag: &Tag) -> Result<Fireworks, Unread> {
    holds_only(tag, &["flight_duration", "explosions"])?;
    let flight_duration = match tag.get("flight_duration") {
        None => 0,
        Some(Tag::Byte(flight)) => flight.cast_unsigned(),
        Some(flight) => u8::try_from(natural(flight)?).map_err(|_| Unread)?,
    };
    let explosions = match tag.get("explosions") {
        None => Vec::new(),
        Some(explosions) => {
            let explosions = explosions.as_list().ok_or(Unread)?.iter();
            explosions.map(read_explosion).collect::<Result<_, _>>()?
        }
    };
    Ok(Fireworks {
        flight_duration,
        explosions,
    })
}

pub(super) fn book_tag(book: &WrittenBookContent) -> Tag {
    let title = set_only([
        ("raw", Some(string(&book.raw_title))),
        ("filtered", book.filtered_title.as_deref().map(string)),
    ]);
    let pages = book.pages.iter().map(|page| {
        set_only([
            ("raw", Some(text_tag(&page.raw))),
            ("filtered", page.filtered.as_ref().map(text_tag)),
        ])
    });
    let generation = i32::try_from(book.generation).unwrap_or_default();
    set_only([
        ("title", Some(title)),
        ("author", Some(string(&book.author))),
        (
            "generation",
            (generation != 0).then_some(Tag::Int(generation)),
        ),
        ("pages", list(pages.collect())),
        ("resolved", flag(book.resolved)),
    ])
}

pub(super) fn read_book(tag: &Tag) -> Result<WrittenBookContent, Unread> {
    holds_only(tag, &["title", "author", "generation", "pages", "resolved"])?;
    let title = tag.get("title").ok_or(Unread)?;
    // A plain text stands for one that no filter changed.
    let plain = title.as_str().map(|raw| compound(&[("raw", string(raw))]));
    let title = plain.as_ref().unwrap_or(title);
    holds_only(title, &["raw", "filtered"])?;
    let text = |tag: &Tag| tag.as_str().map(str::to_owned).ok_or(Unread);
    let generation = tag.get("generation").map_or(Ok(0), natural)?;
    if generation > MAX_BOOK_GENERATION {
        return Err(Unread);
    }
    let pages = match tag.get("pages") {
        None => Vec::new(),
        Some(pages) => {
            let pages = pages.as_list().ok_or(Unread)?.iter();
            pages.map(read_page).collect::<Result<_, _>>()?
        }
    };
    Ok(WrittenBookContent {
        raw_title: text(title.get("raw").ok_or(Unread)?)?,
        filtered_title: title.get("filtered").map(text).transpose()?,
        author: text(tag.get("author").ok_or(Unread)?)?,
        generation,
        pages,
        resolved: read_flag(tag.get("resolved"))?,
    })
}

fn read_page(tag: &Tag) -> Result<WrittenBookPage, Unread> {
    holds_only(tag, &["raw", "filtered"])?;
    Ok(WrittenBookPage {
        raw: read_text(tag.get("raw").ok_or(Unread)?)?,
        filtered: tag.get("filtered").map(read_text).transpose()?,
    })
}
