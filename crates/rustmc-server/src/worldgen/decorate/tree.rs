//! Trees and fallen trees.
//!
//! Why: both are configured features of their own, large enough to live
//! apart from the rest of the decoration.
//! Done: the interface the decoration calls. Not done: trunks, foliage,
//! roots and decorators; nothing is drawn yet.

use serde_json::Value;

use super::provider::Loader;
use crate::vanilla::random::DecorationRandom;
use crate::worldgen::Region;

/// A `minecraft:tree` configured feature.
#[derive(Debug)]
pub struct Tree;

impl Tree {
    pub fn parse(_value: &Value, _loader: &Loader<'_>) -> Result<Self, String> {
        Ok(Self)
    }

    /// Grows the tree from a position; false when nothing was placed.
    pub fn place(
        &self,
        _region: &mut Region<'_>,
        _random: &mut DecorationRandom,
        _x: i32,
        _y: i32,
        _z: i32,
    ) -> bool {
        false
    }
}

/// A `minecraft:fallen_tree` configured feature.
#[derive(Debug)]
pub struct FallenTree;

impl FallenTree {
    pub fn parse(_value: &Value, _loader: &Loader<'_>) -> Result<Self, String> {
        Ok(Self)
    }

    pub fn place(
        &self,
        _region: &mut Region<'_>,
        _random: &mut DecorationRandom,
        _x: i32,
        _y: i32,
        _z: i32,
    ) -> bool {
        false
    }
}
