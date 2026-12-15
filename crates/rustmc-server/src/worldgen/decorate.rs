//! Decoration: everything placed on finished terrain, from ores to snow.
//!
//! Why: the official data describes ores, plants, lakes and caves as placed
//! features. They are compiled once into enums over block state ids and then
//! run per chunk against a [`Region`](super::Region) of 3x3 chunks.
//! Done and not done: see the submodules.
//!
//! Sources: the official 26.3 data files; minecraft.wiki `Feature`, `Placed
//! feature`, `Configured feature`.

pub mod plants;
pub mod predicate;
pub mod provider;
pub mod simplex;
pub mod tree;

#[cfg(test)]
mod tests;
