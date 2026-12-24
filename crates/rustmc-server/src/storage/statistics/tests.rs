//! Unit tests for `storage::statistics`.
//!
//! Why: a file from the official server must keep what RustMC does not count.

use super::*;

const UUID: [u8; 16] = [0xab; 16];
/// Written by the official server, shortened.
const OFFICIAL: &str = r#"{"stats":{"minecraft:mined":{"minecraft:stone":12},
    "minecraft:custom":{"minecraft:time_since_rest":72010,"minecraft:jump":3}},
    "DataVersion":5023}"#;

/// Files in a folder of their own for the test called `name`.
fn files(name: &str) -> (WorldFiles, PathBuf) {
    let folder = format!("rustmc-statistics-{name}-{}", std::process::id());
    let folder = std::env::temp_dir().join(folder);
    (WorldFiles::new(&folder), folder)
}

fn write(files: &WorldFiles, text: &str) {
    let path = files.statistics_path(&UUID);
    replace_atomically(&path, &[text.as_bytes()]).expect("written");
}

#[test]
fn other_counts_of_the_official_server_stay() {
    let (files, folder) = files("others");
    write(&files, OFFICIAL);
    let mut statistics = files.load_statistics(&UUID).expect("read");
    assert_eq!(statistics.time_since_rest, 72_010);
    statistics.stay_awake();
    files.save_statistics(&UUID, &statistics).expect("saved");
    let text = std::fs::read(files.statistics_path(&UUID)).expect("there");
    let file: Value = serde_json::from_slice(&text).expect("JSON");
    let custom = &file[GROUPS][CUSTOM];
    assert_eq!(custom[TIME_SINCE_REST], 72_011);
    assert_eq!(custom["minecraft:jump"], 3);
    assert_eq!(file[GROUPS]["minecraft:mined"]["minecraft:stone"], 12);
    assert_eq!(file[DATA_VERSION_KEY], DATA_VERSION);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_new_player_has_none_and_a_damaged_file_is_an_error() {
    let (files, folder) = files("damaged");
    assert_eq!(files.load_statistics(&UUID).unwrap(), Statistics::default());
    write(&files, "{\"stats\":");
    assert!(files.load_statistics(&UUID).is_err());
    // What is no number, or too large a one, does no harm.
    let odd = [("true", 0), ("-5", 0), ("99999999999", i32::MAX as u32)];
    for (value, ticks) in odd {
        let text = format!(r#"{{"stats":{{"{CUSTOM}":{{"{TIME_SINCE_REST}":{value}}}}}}}"#);
        write(&files, &text);
        assert_eq!(files.load_statistics(&UUID).unwrap().time_since_rest, ticks);
    }
    write(&files, r#"{"stats":[1]}"#);
    let mut statistics = files.load_statistics(&UUID).unwrap();
    statistics.stay_awake();
    statistics.stay_awake();
    files.save_statistics(&UUID, &statistics).expect("saved");
    assert_eq!(files.load_statistics(&UUID).unwrap().time_since_rest, 2);
    let _ = std::fs::remove_dir_all(folder);
}
