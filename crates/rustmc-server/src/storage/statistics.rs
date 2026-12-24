//! The statistics of a player: what they did in a world, counted.
//!
//! Why: phantoms come to players who have not slept for days, and the official
//! server keeps that time among the statistics. A world that moves between the
//! two must not lose it, nor anything else that was counted.
//! Done: the time without sleep. All others stay in the file as they are.
//! TODO: counting the other statistics, and the statistics screen.
//!
//! Sources: `players/stats/<uuid>.json` written by the official 26.3 server
//! (docs/provenance/phantoms.md).

use std::fs::File;
use std::io::{self, Read};
use std::path::PathBuf;

use serde_json::{Map, Value};

use super::chunk::DATA_VERSION;
use super::region_file::replace_atomically;
use super::world_files::{MAX_SMALL_FILE, StorageError, WorldFiles};
use crate::net::identity::uuid_text;

const DATA_VERSION_KEY: &str = "DataVersion";
/// The object of all groups of statistics, and the group without items or mobs.
const GROUPS: &str = "stats";
const CUSTOM: &str = "minecraft:custom";
const TIME_SINCE_REST: &str = "minecraft:time_since_rest";

/// What a player's file holds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Statistics {
    /// Ticks since the player last lay in a bed or died.
    pub time_since_rest: u32,
    /// The whole file, with the counts that RustMC does not keep.
    file: Map<String, Value>,
}

impl Statistics {
    fn read(file: Map<String, Value>) -> Self {
        let ticks = file
            .get(GROUPS)
            .and_then(|groups| groups.get(CUSTOM)?.get(TIME_SINCE_REST)?.as_u64());
        // The official server counts no further than this.
        let ticks = ticks.unwrap_or(0).min(i32::MAX as u64);
        Self {
            time_since_rest: ticks as u32,
            file,
        }
    }

    /// The file with the newest counts.
    fn written(&self) -> Value {
        let mut file = self.file.clone();
        file.insert(DATA_VERSION_KEY.to_owned(), DATA_VERSION.into());
        let mut groups = object(file.remove(GROUPS));
        let mut custom = object(groups.remove(CUSTOM));
        // What was never counted is not in the file.
        custom.remove(TIME_SINCE_REST);
        if self.time_since_rest > 0 {
            custom.insert(TIME_SINCE_REST.to_owned(), self.time_since_rest.into());
        }
        groups.insert(CUSTOM.to_owned(), custom.into());
        file.insert(GROUPS.to_owned(), groups.into());
        Value::Object(file)
    }

    /// One more tick without sleep.
    pub fn stay_awake(&mut self) {
        self.time_since_rest = (self.time_since_rest + 1).min(i32::MAX as u32);
    }
}

/// The object that `value` is, or an empty one.
fn object(value: Option<Value>) -> Map<String, Value> {
    match value {
        Some(Value::Object(object)) => object,
        _ => Map::new(),
    }
}

impl WorldFiles {
    fn statistics_path(&self, uuid: &[u8; 16]) -> PathBuf {
        self.folder()
            .join("players/stats")
            .join(format!("{}.json", uuid_text(uuid)))
    }

    /// The statistics of a player; none counted if there is no file.
    pub fn load_statistics(&self, uuid: &[u8; 16]) -> Result<Statistics, StorageError> {
        let path = self.statistics_path(uuid);
        let failed = |error| StorageError::Io(path.clone(), error);
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Statistics::default());
            }
            Err(error) => return Err(failed(error)),
        };
        let mut bytes = Vec::new();
        file.take(MAX_SMALL_FILE)
            .read_to_end(&mut bytes)
            .map_err(failed)?;
        serde_json::from_slice(&bytes)
            .map(Statistics::read)
            .map_err(|_| StorageError::Malformed(path, "statistics"))
    }

    pub fn save_statistics(
        &self,
        uuid: &[u8; 16],
        statistics: &Statistics,
    ) -> Result<(), StorageError> {
        let text = statistics.written().to_string();
        let path = self.statistics_path(uuid);
        replace_atomically(&path, &[text.as_bytes()]).map_err(|error| StorageError::Io(path, error))
    }
}

#[cfg(test)]
mod tests;
